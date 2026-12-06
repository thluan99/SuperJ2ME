use std::any::Any;
use std::collections::{HashMap, HashSet};
use crate::error::{VmError, VmResult};
use crate::value::{ObjectId, Value};

/// Trait for native Rust payloads attached to Java heap objects (e.g. Vector, Streams, Images, Sockets).
/// Implementations report any Java `ObjectId`s they hold so the Mark-and-Sweep GC keeps them alive.
pub trait NativePayload: Any {
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
    fn trace(&self, _out: &mut Vec<ObjectId>) {}
}

#[derive(Debug, Clone)]
pub enum ArrayData {
    Boolean(Vec<u8>),
    Byte(Vec<i8>),
    Char(Vec<u16>),
    Short(Vec<i16>),
    Int(Vec<i32>),
    Long(Vec<i64>),
    Float(Vec<f32>),
    Double(Vec<f64>),
    Ref {
        elem_type: String,
        data: Vec<Option<ObjectId>>,
    },
}

impl ArrayData {
    pub fn len(&self) -> usize {
        match self {
            Self::Boolean(v) => v.len(),
            Self::Byte(v) => v.len(),
            Self::Char(v) => v.len(),
            Self::Short(v) => v.len(),
            Self::Int(v) => v.len(),
            Self::Long(v) => v.len(),
            Self::Float(v) => v.len(),
            Self::Double(v) => v.len(),
            Self::Ref { data, .. } => data.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn descriptor(&self) -> String {
        match self {
            Self::Boolean(_) => "[Z".to_string(),
            Self::Byte(_) => "[B".to_string(),
            Self::Char(_) => "[C".to_string(),
            Self::Short(_) => "[S".to_string(),
            Self::Int(_) => "[I".to_string(),
            Self::Long(_) => "[J".to_string(),
            Self::Float(_) => "[F".to_string(),
            Self::Double(_) => "[D".to_string(),
            Self::Ref { elem_type, .. } => {
                if elem_type.starts_with('[') {
                    format!("[{elem_type}")
                } else {
                    format!("[L{elem_type};")
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct InstanceData {
    pub class_name: String,
    pub fields: HashMap<String, Value>,
}

#[derive(Debug, Clone)]
pub enum HeapObject {
    Instance(InstanceData),
    Array(ArrayData),
    StringObj(String),
}

impl HeapObject {
    pub fn class_name(&self) -> String {
        match self {
            Self::Instance(inst) => inst.class_name.clone(),
            Self::Array(arr) => arr.descriptor(),
            Self::StringObj(_) => "java/lang/String".to_string(),
        }
    }
}

#[derive(Default)]
pub struct Heap {
    next_id: u32,
    objects: HashMap<ObjectId, HeapObject>,
    natives: HashMap<ObjectId, Box<dyn NativePayload>>,
    string_pool: HashMap<String, ObjectId>,
    allocs_since_gc: usize,
}

impl Heap {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            objects: HashMap::new(),
            natives: HashMap::new(),
            string_pool: HashMap::new(),
            allocs_since_gc: 0,
        }
    }

    pub fn alloc(&mut self, obj: HeapObject) -> ObjectId {
        loop {
            let id = ObjectId(self.next_id);
            self.next_id = self.next_id.wrapping_add(1).max(1);
            if !self.objects.contains_key(&id) {
                self.objects.insert(id, obj);
                self.allocs_since_gc += 1;
                return id;
            }
        }
    }

    pub fn alloc_instance(&mut self, class_name: impl Into<String>) -> ObjectId {
        self.alloc(HeapObject::Instance(InstanceData {
            class_name: class_name.into(),
            fields: HashMap::new(),
        }))
    }

    pub fn alloc_native<T: NativePayload>(&mut self, class_name: impl Into<String>, payload: T) -> ObjectId {
        let id = self.alloc_instance(class_name);
        self.natives.insert(id, Box::new(payload));
        id
    }

    pub fn set_native<T: NativePayload>(&mut self, id: ObjectId, payload: T) {
        self.natives.insert(id, Box::new(payload));
    }

    pub fn get_native<T: NativePayload>(&self, id: ObjectId) -> Option<&T> {
        self.natives.get(&id)?.as_any().downcast_ref::<T>()
    }

    pub fn get_native_mut<T: NativePayload>(&mut self, id: ObjectId) -> Option<&mut T> {
        self.natives.get_mut(&id)?.as_any_mut().downcast_mut::<T>()
    }

    pub fn alloc_array(&mut self, array: ArrayData) -> ObjectId {
        self.alloc(HeapObject::Array(array))
    }

    pub fn alloc_string(&mut self, s: impl Into<String>) -> ObjectId {
        self.alloc(HeapObject::StringObj(s.into()))
    }

    pub fn intern_string(&mut self, s: &str) -> ObjectId {
        if let Some(&id) = self.string_pool.get(s) {
            if self.objects.contains_key(&id) {
                return id;
            }
        }
        let id = self.alloc_string(s.to_string());
        self.string_pool.insert(s.to_string(), id);
        id
    }

    pub fn get(&self, id: ObjectId) -> VmResult<&HeapObject> {
        self.objects
            .get(&id)
            .ok_or_else(|| VmError::Internal(format!("dangling object id {:?}", id)))
    }

    pub fn get_mut(&mut self, id: ObjectId) -> VmResult<&mut HeapObject> {
        self.objects
            .get_mut(&id)
            .ok_or_else(|| VmError::Internal(format!("dangling object id {:?}", id)))
    }

    pub fn get_string(&self, id: ObjectId) -> VmResult<&str> {
        match self.get(id)? {
            HeapObject::StringObj(s) => Ok(s.as_str()),
            _ => Err(VmError::TypeMismatch("expected java/lang/String")),
        }
    }

    pub fn get_instance(&self, id: ObjectId) -> VmResult<&InstanceData> {
        match self.get(id)? {
            HeapObject::Instance(inst) => Ok(inst),
            _ => Err(VmError::TypeMismatch("expected object instance")),
        }
    }

    pub fn get_instance_mut(&mut self, id: ObjectId) -> VmResult<&mut InstanceData> {
        match self.get_mut(id)? {
            HeapObject::Instance(inst) => Ok(inst),
            _ => Err(VmError::TypeMismatch("expected object instance")),
        }
    }

    pub fn get_array(&self, id: ObjectId) -> VmResult<&ArrayData> {
        match self.get(id)? {
            HeapObject::Array(arr) => Ok(arr),
            _ => Err(VmError::TypeMismatch("expected array")),
        }
    }

    pub fn get_array_mut(&mut self, id: ObjectId) -> VmResult<&mut ArrayData> {
        match self.get_mut(id)? {
            HeapObject::Array(arr) => Ok(arr),
            _ => Err(VmError::TypeMismatch("expected array")),
        }
    }

    pub fn object_count(&self) -> usize {
        self.objects.len()
    }

    pub fn allocs_since_gc(&self) -> usize {
        self.allocs_since_gc
    }

    /// Run a Mark-and-Sweep garbage collection pass starting from `roots`.
    /// Returns the number of collected (freed) objects.
    pub fn gc_collect(&mut self, roots: &[ObjectId]) -> usize {
        let mut marked: HashSet<ObjectId> = HashSet::new();
        let mut worklist: Vec<ObjectId> = Vec::with_capacity(roots.len() + self.string_pool.len());

        for &r in roots {
            if marked.insert(r) {
                worklist.push(r);
            }
        }
        for &interned in self.string_pool.values() {
            if marked.insert(interned) {
                worklist.push(interned);
            }
        }

        let mut trace_buf = Vec::new();
        while let Some(id) = worklist.pop() {
            if let Some(obj) = self.objects.get(&id) {
                match obj {
                    HeapObject::Instance(inst) => {
                        for val in inst.fields.values() {
                            if let Value::Ref(Some(child)) = *val {
                                if marked.insert(child) {
                                    worklist.push(child);
                                }
                            }
                        }
                    }
                    HeapObject::Array(ArrayData::Ref { data, .. }) => {
                        for item in data {
                            if let Some(child) = *item {
                                if marked.insert(child) {
                                    worklist.push(child);
                                }
                            }
                        }
                    }
                    HeapObject::Array(_) | HeapObject::StringObj(_) => {}
                }
            }
            if let Some(native) = self.natives.get(&id) {
                trace_buf.clear();
                native.trace(&mut trace_buf);
                for &child in &trace_buf {
                    if marked.insert(child) {
                        worklist.push(child);
                    }
                }
            }
        }

        let before = self.objects.len();
        self.objects.retain(|id, _| marked.contains(id));
        self.natives.retain(|id, _| marked.contains(id));
        self.allocs_since_gc = 0;
        before - self.objects.len()
    }
}
