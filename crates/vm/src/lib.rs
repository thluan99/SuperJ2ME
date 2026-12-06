pub mod class_loader;
pub mod error;
pub mod frame;
pub mod heap;
pub mod interpreter;
pub mod native;
pub mod scheduler;
pub mod value;

use std::any::{Any, TypeId};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use superj2me_classfile::jar::JarArchive;
use superj2me_classfile::manifest::Manifest;

use class_loader::ClassLoader;
use error::{VmError, VmResult};
use frame::Frame;
use heap::Heap;
use interpreter::StepOutcome;
use native::NativeRegistry;
use scheduler::{MonitorState, ThreadId, ThreadState, VmThread};
use value::{ObjectId, Value};

pub struct Vm {
    pub heap: Heap,
    pub class_loader: ClassLoader,
    pub natives: NativeRegistry,
    pub threads: Vec<VmThread>,
    pub current_thread_idx: usize,
    next_thread_id: u32,
    pub monitors: HashMap<ObjectId, MonitorState>,
    pub native_statics: HashMap<(String, String), Value>,
    pub pinned_roots: Vec<ObjectId>,
    pub resources: HashMap<String, Vec<u8>>,
    pub manifest: Manifest,
    pub stdout: Vec<String>,
    pub debug_exceptions: bool,
    logged_exceptions: HashSet<String>,
    host_data: HashMap<TypeId, Box<dyn Any>>,
}

impl Default for Vm {
    fn default() -> Self {
        Self::new()
    }
}

impl Vm {
    pub fn new() -> Self {
        let main_thread = VmThread::new(ThreadId(1), "main", None);
        Self {
            heap: Heap::new(),
            class_loader: ClassLoader::new(),
            natives: NativeRegistry::new(),
            threads: vec![main_thread],
            current_thread_idx: 0,
            next_thread_id: 2,
            monitors: HashMap::new(),
            native_statics: HashMap::new(),
            pinned_roots: Vec::new(),
            resources: HashMap::new(),
            manifest: Manifest::default(),
            stdout: Vec::new(),
            debug_exceptions: true,
            logged_exceptions: HashSet::new(),
            host_data: HashMap::new(),
        }
    }

    pub fn set_host_data<T: 'static>(&mut self, data: T) {
        self.host_data.insert(TypeId::of::<T>(), Box::new(data));
    }

    pub fn host_data<T: 'static>(&self) -> Option<&T> {
        self.host_data
            .get(&TypeId::of::<T>())
            .and_then(|b| b.downcast_ref::<T>())
    }

    pub fn host_data_mut<T: 'static>(&mut self) -> Option<&mut T> {
        self.host_data
            .get_mut(&TypeId::of::<T>())
            .and_then(|b| b.downcast_mut::<T>())
    }

    /// Invoke an instance method synchronously on the main thread (used by host callbacks like `startApp`, `paint`, `keyPressed`).
    pub fn invoke_instance(
        &mut self,
        obj_id: ObjectId,
        method_name: &str,
        descriptor: &str,
        extra_args: &[Value],
        max_steps: usize,
    ) -> VmResult<Option<Value>> {
        let class_name = self.heap.get(obj_id)?.class_name();
        let Some((cf, midx)) = self
            .class_loader
            .resolve_method(&class_name, method_name, descriptor, &mut self.heap)
        else {
            return Ok(None);
        };
        let mut args = Vec::with_capacity(1 + extra_args.len());
        args.push(Value::Ref(Some(obj_id)));
        args.extend_from_slice(extra_args);

        let saved_idx = self.current_thread_idx;
        self.current_thread_idx = 0;
        let saved_state = self.threads[0].state.clone();
        self.threads[0].state = ThreadState::Runnable;
        let base_depth = self.threads[0].frames.len();
        self.threads[0].frames.push(Frame::new(cf, midx, &args)?);

        let mut steps = 0usize;
        let mut result = None;
        while self.threads[0].frames.len() > base_depth && steps < max_steps {
            if self.threads[0].state != ThreadState::Runnable {
                // Advance other threads so they can release any monitor or I/O that thread 0 is waiting on
                self.poll_timers();
                let mut progressed = false;
                let n = self.threads.len();
                for i in 1..n {
                    if self.threads[i].state == ThreadState::Runnable && !self.threads[i].frames.is_empty() {
                        self.current_thread_idx = i;
                        for _ in 0..500 {
                            match self.step_one()? {
                                StepOutcome::Continue => {
                                    steps += 1;
                                    progressed = true;
                                }
                                StepOutcome::Yielded | StepOutcome::Finished(_) => {
                                    steps += 1;
                                    progressed = true;
                                    break;
                                }
                            }
                        }
                    }
                }
                self.current_thread_idx = 0;
                if self.threads[0].state != ThreadState::Runnable {
                    if !progressed {
                        std::thread::sleep(Duration::from_millis(1));
                        steps += 500;
                    }
                    continue;
                }
            }

            match self.step_one()? {
                StepOutcome::Continue => steps += 1,
                StepOutcome::Yielded => steps += 1,
                StepOutcome::Finished(v) => {
                    result = v;
                    break;
                }
            }
        }
        // Clean up any leftover frames if max_steps was exceeded
        if self.threads[0].frames.len() > base_depth {
            self.threads[0].frames.truncate(base_depth);
        }
        if self.threads[0].state == ThreadState::Finished || self.threads[0].frames.len() <= base_depth {
            self.threads[0].state = saved_state;
        }
        self.current_thread_idx = saved_idx;
        Ok(result)
    }

    /// Load all `.class` files, resources, and `MANIFEST.MF` from a `JarArchive`.
    pub fn load_jar(&mut self, jar: JarArchive) {
        self.manifest = jar.manifest;
        for (name, bytes) in jar.classes {
            self.class_loader.add_class_bytes(name, bytes);
        }
        for (path, bytes) in jar.resources {
            self.resources.insert(path, bytes);
        }
    }

    pub fn get_resource(&self, path: &str) -> Option<&[u8]> {
        let norm = path.trim_start_matches('/');
        self.resources.get(norm).map(Vec::as_slice)
    }

    pub fn set_native_static_field(&mut self, class: &str, field: &str, val: Value) {
        self.native_statics
            .insert((class.to_string(), field.to_string()), val);
    }

    pub fn get_native_static_field(&self, class: &str, field: &str) -> Option<Value> {
        self.native_statics
            .get(&(class.to_string(), field.to_string()))
            .copied()
    }

    pub fn current_thread(&self) -> &VmThread {
        &self.threads[self.current_thread_idx]
    }

    pub fn current_thread_mut(&mut self) -> &mut VmThread {
        &mut self.threads[self.current_thread_idx]
    }

    pub fn current_frames(&self) -> &[Frame] {
        &self.threads[self.current_thread_idx].frames
    }

    pub fn current_frames_mut(&mut self) -> &mut Vec<Frame> {
        &mut self.threads[self.current_thread_idx].frames
    }

    pub fn stack_trace(&self) -> String {
        let mut out = String::new();
        for f in self.current_frames().iter().rev() {
            let m = &f.class.methods[f.method_idx];
            out.push_str(&format!("  at {}.{}{} (pc={})\n", f.class.this_class, m.name, m.descriptor, f.pc));
        }
        out
    }

    /// Spawn a new green thread that invokes `class_name.method_name(descriptor)` with `args`.
    pub fn spawn_thread(
        &mut self,
        name: impl Into<String>,
        java_obj: Option<ObjectId>,
        class_name: &str,
        method_name: &str,
        descriptor: &str,
        args: &[Value],
    ) -> VmResult<ThreadId> {
        self.ensure_initialized(class_name)?;
        let (cf, midx) = self
            .class_loader
            .resolve_method(class_name, method_name, descriptor, &mut self.heap)
            .ok_or_else(|| VmError::MethodNotFound {
                class: class_name.to_string(),
                name: method_name.to_string(),
                descriptor: descriptor.to_string(),
            })?;
        let frame = Frame::new(cf, midx, args)?;
        let tid = ThreadId(self.next_thread_id);
        self.next_thread_id += 1;
        let mut t = VmThread::new(tid, name, java_obj);
        t.frames.push(frame);
        self.threads.push(t);
        Ok(tid)
    }

    pub fn sleep_current_thread(&mut self, millis: u64) {
        let until = Instant::now() + Duration::from_millis(millis);
        self.current_thread_mut().state = ThreadState::SleepingUntil(until);
    }

    pub fn monitor_enter(&mut self, obj: ObjectId) -> bool {
        let tid = self.current_thread().id;
        let mon = self.monitors.entry(obj).or_default();
        match mon.owner {
            None => {
                mon.owner = Some(tid);
                mon.reentry_count = 1;
                true
            }
            Some(owner) if owner == tid => {
                mon.reentry_count += 1;
                true
            }
            Some(_) => false,
        }
    }

    pub fn monitor_exit(&mut self, obj: ObjectId) {
        let tid = self.current_thread().id;
        let mut released = false;
        if let Some(mon) = self.monitors.get_mut(&obj) {
            if mon.owner == Some(tid) {
                mon.reentry_count = mon.reentry_count.saturating_sub(1);
                if mon.reentry_count == 0 {
                    mon.owner = None;
                    released = true;
                }
            }
        }
        if released {
            for t in &mut self.threads {
                if t.state == ThreadState::WaitingMonitor(obj) {
                    t.state = ThreadState::Runnable;
                }
            }
        }
    }

    pub fn monitor_wait(&mut self, obj: ObjectId, timeout_ms: Option<u64>) {
        let tid = self.current_thread().id;
        let deadline = timeout_ms.and_then(|ms| {
            if ms == 0 {
                None
            } else {
                Some(Instant::now() + Duration::from_millis(ms))
            }
        });
        let mon = self.monitors.entry(obj).or_default();
        if mon.owner == Some(tid) {
            mon.owner = None;
            mon.reentry_count = 0;
        }
        mon.waiters.push_back(tid);
        self.current_thread_mut().state = ThreadState::WaitingNotify {
            monitor: obj,
            deadline,
        };
        // Wake threads waiting to enter this monitor
        for t in &mut self.threads {
            if t.state == ThreadState::WaitingMonitor(obj) {
                t.state = ThreadState::Runnable;
            }
        }
    }

    pub fn monitor_notify(&mut self, obj: ObjectId, all: bool) {
        let woken: Vec<ThreadId> = if let Some(mon) = self.monitors.get_mut(&obj) {
            if all {
                mon.waiters.drain(..).collect()
            } else {
                mon.waiters.pop_front().into_iter().collect()
            }
        } else {
            Vec::new()
        };
        for tid in woken {
            if let Some(t) = self.threads.iter_mut().find(|t| t.id == tid) {
                if matches!(t.state, ThreadState::WaitingNotify { monitor, .. } if monitor == obj) {
                    t.state = ThreadState::Runnable;
                }
            }
        }
    }

    /// Wake any sleeping or timed-wait threads whose deadline has passed.
    pub fn poll_timers(&mut self) {
        let now = Instant::now();
        for t in &mut self.threads {
            match t.state {
                ThreadState::SleepingUntil(until) if now >= until => {
                    t.state = ThreadState::Runnable;
                }
                ThreadState::WaitingNotify {
                    deadline: Some(until),
                    ..
                } if now >= until => {
                    t.state = ThreadState::Runnable;
                }
                _ => {}
            }
        }
    }

    /// Run one cooperative scheduling round across all runnable threads.
    /// Returns the total number of bytecode instructions executed.
    pub fn step_scheduler(&mut self, quantum_per_thread: usize) -> VmResult<usize> {
        self.poll_timers();
        let mut total_steps = 0usize;
        let num_threads = self.threads.len();

        for i in 0..num_threads {
            if self.threads[i].state != ThreadState::Runnable || self.threads[i].frames.is_empty() {
                continue;
            }
            self.current_thread_idx = i;
            for _ in 0..quantum_per_thread {
                match self.step_one()? {
                    StepOutcome::Continue => total_steps += 1,
                    StepOutcome::Yielded => {
                        total_steps += 1;
                        break;
                    }
                    StepOutcome::Finished(_) => {
                        total_steps += 1;
                        break;
                    }
                }
            }
        }

        // Auto-GC periodically if many objects were allocated
        if self.heap.allocs_since_gc() > 4096 {
            self.gc_collect();
        }

        Ok(total_steps)
    }

    pub fn has_alive_threads(&self) -> bool {
        self.threads
            .iter()
            .any(|t| t.state != ThreadState::Finished && !t.frames.is_empty())
    }

    /// Collect all GC roots (thread frames, static fields, pinned roots) and run Mark-and-Sweep GC.
    pub fn gc_collect(&mut self) -> usize {
        let mut roots = Vec::new();
        roots.extend_from_slice(&self.pinned_roots);

        for t in &self.threads {
            if let Some(obj) = t.java_obj {
                roots.push(obj);
            }
            for f in &t.frames {
                for &v in &f.locals {
                    if let Value::Ref(Some(id)) = v {
                        roots.push(id);
                    }
                }
                for &v in &f.stack {
                    if let Value::Ref(Some(id)) = v {
                        roots.push(id);
                    }
                }
            }
        }

        for lc in self.class_loader.loaded_classes() {
            for &v in lc.static_fields.values() {
                if let Value::Ref(Some(id)) = v {
                    roots.push(id);
                }
            }
        }

        for &v in self.native_statics.values() {
            if let Value::Ref(Some(id)) = v {
                roots.push(id);
            }
        }

        self.heap.gc_collect(&roots)
    }

    /// Ensure a class's `<clinit>()V` static initializer has been executed.
    pub fn ensure_initialized(&mut self, class_name: &str) -> VmResult<()> {
        if !self.class_loader.is_loaded(class_name) {
            if self.class_loader.load_class(class_name, &mut self.heap).is_err() {
                return Ok(());
            }
        }
        let already = self
            .class_loader
            .get_loaded(class_name)
            .map(|lc| lc.initialized)
            .unwrap_or(true);
        if already {
            return Ok(());
        }
        if let Some(lc) = self.class_loader.get_loaded_mut(class_name) {
            lc.initialized = true;
        }

        let super_name = self
            .class_loader
            .get_loaded(class_name)
            .and_then(|lc| lc.file.super_class.clone());
        if let Some(sup) = super_name {
            let _ = self.ensure_initialized(&sup);
        }

        let clinit = self.class_loader.get_loaded(class_name).and_then(|lc| {
            lc.file
                .methods
                .iter()
                .enumerate()
                .find(|(_, m)| m.name == "<clinit>" && m.descriptor == "()V")
                .map(|(i, _)| (lc.file.clone(), i))
        });

        if let Some((cf, midx)) = clinit {
            let base_depth = self.current_frames().len();
            self.current_frames_mut().push(Frame::new(cf, midx, &[])?);
            while self.current_frames().len() > base_depth {
                if let StepOutcome::Finished(_) = self.step_one()? {
                    break;
                }
            }
        }

        Ok(())
    }

    /// Execute a static method synchronously on the main thread to completion.
    pub fn invoke_static(
        &mut self,
        class_name: &str,
        method_name: &str,
        descriptor: &str,
        args: &[Value],
    ) -> VmResult<Option<Value>> {
        self.current_thread_idx = 0;
        self.current_thread_mut().state = ThreadState::Runnable;
        self.ensure_initialized(class_name)?;
        let (cf, midx) = self
            .class_loader
            .resolve_method(class_name, method_name, descriptor, &mut self.heap)
            .ok_or_else(|| VmError::MethodNotFound {
                class: class_name.to_string(),
                name: method_name.to_string(),
                descriptor: descriptor.to_string(),
            })?;

        self.current_frames_mut().push(Frame::new(cf, midx, args)?);
        loop {
            if let StepOutcome::Finished(val) = self.step_one()? {
                return Ok(val);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use superj2me_classfile::attributes::{AttributeInfo, CodeAttribute, ExceptionTableEntry};
    use superj2me_classfile::constant_pool::{Constant, ConstantPool};
    use superj2me_classfile::{ClassFile, FieldInfo, MethodInfo, access_flags};

    fn make_simple_class(name: &str, methods: Vec<MethodInfo>, cp: Vec<Constant>) -> ClassFile {
        ClassFile {
            minor_version: 0,
            major_version: 45,
            constant_pool: ConstantPool::new(cp),
            access_flags: access_flags::ACC_PUBLIC,
            this_class: name.to_string(),
            super_class: Some("java/lang/Object".to_string()),
            interfaces: vec![],
            fields: vec![],
            methods,
            attributes: vec![],
        }
    }

    #[test]
    fn exec_loop_sum_1_to_10() {
        let code = vec![
            0x03, 0x3B, 0x04, 0x3C, 0x1B, 0x10, 10, 0xA3, 0x00, 0x0D, 0x1A, 0x1B, 0x60, 0x3B,
            0x84, 1, 1, 0xA7, 0xFF, 0xF3, 0x1A, 0xAC,
        ];
        let method = MethodInfo {
            access_flags: access_flags::ACC_PUBLIC | access_flags::ACC_STATIC,
            name: "sum10".into(),
            descriptor: "()I".into(),
            attributes: vec![AttributeInfo::Code(CodeAttribute {
                max_stack: 2,
                max_locals: 2,
                code,
                exception_table: vec![],
                attributes: vec![],
            })],
        };
        let mut vm = Vm::new();
        let cf = make_simple_class("TestMath", vec![method], vec![Constant::Placeholder]);
        vm.class_loader.define_class(cf, &mut vm.heap);
        let res = vm.invoke_static("TestMath", "sum10", "()I", &[]).unwrap();
        assert_eq!(res, Some(Value::Int(55)));
    }

    #[test]
    fn exec_recursive_fibonacci() {
        let cp = vec![
            Constant::Placeholder,
            Constant::Utf8("TestFib".into()),
            Constant::Class { name_index: 1 },
            Constant::Utf8("fib".into()),
            Constant::Utf8("(I)I".into()),
            Constant::NameAndType {
                name_index: 3,
                descriptor_index: 4,
            },
            Constant::Methodref {
                class_index: 2,
                name_and_type_index: 5,
            },
        ];
        let code = vec![
            0x1A, 0x04, 0xA3, 0x00, 0x05, 0x1A, 0xAC, 0x1A, 0x04, 0x64, 0xB8, 0x00, 0x06, 0x1A,
            0x05, 0x64, 0xB8, 0x00, 0x06, 0x60, 0xAC,
        ];
        let method = MethodInfo {
            access_flags: access_flags::ACC_PUBLIC | access_flags::ACC_STATIC,
            name: "fib".into(),
            descriptor: "(I)I".into(),
            attributes: vec![AttributeInfo::Code(CodeAttribute {
                max_stack: 4,
                max_locals: 1,
                code,
                exception_table: vec![],
                attributes: vec![],
            })],
        };
        let mut vm = Vm::new();
        let cf = make_simple_class("TestFib", vec![method], cp);
        vm.class_loader.define_class(cf, &mut vm.heap);
        let res = vm
            .invoke_static("TestFib", "fib", "(I)I", &[Value::Int(10)])
            .unwrap();
        assert_eq!(res, Some(Value::Int(55)));
    }

    #[test]
    fn exec_try_catch_exception() {
        let cp = vec![
            Constant::Placeholder,
            Constant::Utf8("java/lang/RuntimeException".into()),
            Constant::Class { name_index: 1 },
        ];
        let code = vec![0xBB, 0x00, 0x02, 0xBF, 0x57, 0x10, 42, 0xAC];
        let method = MethodInfo {
            access_flags: access_flags::ACC_PUBLIC | access_flags::ACC_STATIC,
            name: "testCatch".into(),
            descriptor: "()I".into(),
            attributes: vec![AttributeInfo::Code(CodeAttribute {
                max_stack: 2,
                max_locals: 0,
                code,
                exception_table: vec![ExceptionTableEntry {
                    start_pc: 0,
                    end_pc: 4,
                    handler_pc: 4,
                    catch_type: 2,
                }],
                attributes: vec![],
            })],
        };
        let mut vm = Vm::new();
        let cf = make_simple_class("TestExc", vec![method], cp);
        vm.class_loader.define_class(cf, &mut vm.heap);
        let res = vm.invoke_static("TestExc", "testCatch", "()I", &[]).unwrap();
        assert_eq!(res, Some(Value::Int(42)));
    }

    #[test]
    fn gc_collects_unreachable_objects() {
        let mut vm = Vm::new();
        let kept = vm.heap.alloc_instance("A");
        let child = vm.heap.alloc_instance("B");
        vm.heap
            .get_instance_mut(kept)
            .unwrap()
            .fields
            .insert("child".into(), Value::Ref(Some(child)));
        let _garbage1 = vm.heap.alloc_instance("C");
        let _garbage2 = vm.heap.alloc_string("temp");
        vm.pinned_roots.push(kept);

        assert_eq!(vm.heap.object_count(), 4);
        let freed = vm.gc_collect();
        assert_eq!(freed, 2);
        assert_eq!(vm.heap.object_count(), 2);
        assert!(vm.heap.get(kept).is_ok());
        assert!(vm.heap.get(child).is_ok());
    }

    #[test]
    fn cooperative_threads_increment_shared_static() {
        // Two green threads each increment `Shared.counter` 5 times using `monitorenter`/`monitorexit`.
        let cp = vec![
            Constant::Placeholder,
            Constant::Utf8("Shared".into()),
            Constant::Class { name_index: 1 },
            Constant::Utf8("counter".into()),
            Constant::Utf8("I".into()),
            Constant::NameAndType {
                name_index: 3,
                descriptor_index: 4,
            },
            Constant::Fieldref {
                class_index: 2,
                name_and_type_index: 5,
            },
            Constant::Utf8("lock".into()),
            Constant::Utf8("Ljava/lang/Object;".into()),
            Constant::NameAndType {
                name_index: 7,
                descriptor_index: 8,
            },
            Constant::Fieldref {
                class_index: 2,
                name_and_type_index: 9,
            },
        ];

        // for (int i = 0; i < 5; i++) { synchronized(lock) { counter = counter + 1; } }
        // 0: iconst_0
        // 1: istore_0
        // 2: iload_0
        // 3: iconst_5
        // 4: if_icmpge +26 -> 30
        // 7: getstatic #10 (lock)
        // 10: dup
        // 11: monitorenter
        // 12: getstatic #6 (counter)
        // 15: iconst_1
        // 16: iadd
        // 17: putstatic #6 (counter)
        // 20: monitorexit
        // 21: iinc 0, 1
        // 24: goto -22 -> 2 (0xFFEA)
        // 27: return (Wait: 4 + 23 = 27!)
        let code = vec![
            0x03, // 0
            0x3B, // 1
            0x1A, // 2
            0x08, // 3
            0xA2, 0x00, 0x17, // 4..7: 4 + 23 = 27
            0xB2, 0x00, 0x0A, // 7..10
            0x59, // 10: dup
            0xC2, // 11: monitorenter
            0xB2, 0x00, 0x06, // 12..15
            0x04, // 15
            0x60, // 16
            0xB3, 0x00, 0x06, // 17..20
            0xC3, // 20: monitorexit
            0x84, 0, 1, // 21..24
            0xA7, 0xFF, 0xEA, // 24..27: 24 - 22 = 2
            0xB1, // 27: return
        ];

        let mut cf = make_simple_class(
            "Shared",
            vec![MethodInfo {
                access_flags: access_flags::ACC_PUBLIC | access_flags::ACC_STATIC,
                name: "worker".into(),
                descriptor: "()V".into(),
                attributes: vec![AttributeInfo::Code(CodeAttribute {
                    max_stack: 4,
                    max_locals: 1,
                    code,
                    exception_table: vec![],
                    attributes: vec![],
                })],
            }],
            cp,
        );
        cf.fields.push(FieldInfo {
            access_flags: access_flags::ACC_PUBLIC | access_flags::ACC_STATIC,
            name: "counter".into(),
            descriptor: "I".into(),
            attributes: vec![],
        });
        cf.fields.push(FieldInfo {
            access_flags: access_flags::ACC_PUBLIC | access_flags::ACC_STATIC,
            name: "lock".into(),
            descriptor: "Ljava/lang/Object;".into(),
            attributes: vec![],
        });

        let mut vm = Vm::new();
        vm.class_loader.define_class(cf, &mut vm.heap);
        let lock_id = vm.heap.alloc_instance("java/lang/Object");
        vm.class_loader
            .get_loaded_mut("Shared")
            .unwrap()
            .static_fields
            .insert("lock:Ljava/lang/Object;".into(), Value::Ref(Some(lock_id)));

        vm.spawn_thread("t1", None, "Shared", "worker", "()V", &[]).unwrap();
        vm.spawn_thread("t2", None, "Shared", "worker", "()V", &[]).unwrap();

        // Small quantum (3 instructions) forces heavy interleaving & monitor contention!
        while vm.has_alive_threads() {
            vm.step_scheduler(3).unwrap();
        }

        let counter = vm
            .class_loader
            .get_loaded("Shared")
            .unwrap()
            .static_fields
            .get("counter:I")
            .copied();
        assert_eq!(counter, Some(Value::Int(10)));
    }
}
