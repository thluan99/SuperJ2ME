use std::collections::HashMap;
use std::sync::Arc;
use superj2me_classfile::{ClassFile, parse_class};
use superj2me_classfile::constant_pool::Constant;
use crate::error::{VmError, VmResult};
use crate::heap::Heap;
use crate::value::Value;

#[derive(Debug, Clone)]
pub struct LoadedClass {
    pub file: Arc<ClassFile>,
    pub static_fields: HashMap<String, Value>,
    pub initialized: bool,
}

#[derive(Default)]
pub struct ClassLoader {
    raw_classes: HashMap<String, Vec<u8>>,
    loaded: HashMap<String, LoadedClass>,
}

impl ClassLoader {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register raw `.class` bytes for a class (internal name like `com/example/Main`).
    pub fn add_class_bytes(&mut self, class_name: impl Into<String>, bytes: Vec<u8>) {
        self.raw_classes.insert(class_name.into(), bytes);
    }

    /// Register an already-parsed `ClassFile` directly.
    pub fn define_class(&mut self, cf: ClassFile, heap: &mut Heap) -> Arc<ClassFile> {
        let name = cf.this_class.clone();
        let file = Arc::new(cf);
        let static_fields = init_static_fields(&file, heap);
        self.loaded.insert(
            name,
            LoadedClass {
                file: Arc::clone(&file),
                static_fields,
                initialized: false,
            },
        );
        file
    }

    pub fn is_loaded(&self, class_name: &str) -> bool {
        self.loaded.contains_key(class_name)
    }

    pub fn get_loaded(&self, class_name: &str) -> Option<&LoadedClass> {
        self.loaded.get(class_name)
    }

    pub fn get_loaded_mut(&mut self, class_name: &str) -> Option<&mut LoadedClass> {
        self.loaded.get_mut(class_name)
    }

    pub fn loaded_classes(&self) -> impl Iterator<Item = &LoadedClass> {
        self.loaded.values()
    }

    /// Load a class if not already loaded, including its superclass chain if available.
    pub fn load_class(&mut self, class_name: &str, heap: &mut Heap) -> VmResult<Arc<ClassFile>> {
        if let Some(lc) = self.loaded.get(class_name) {
            return Ok(Arc::clone(&lc.file));
        }

        let bytes = self
            .raw_classes
            .get(class_name)
            .ok_or_else(|| VmError::ClassNotFound(class_name.to_string()))?
            .clone();

        let cf = parse_class(&bytes)?;
        let super_name = cf.super_class.clone();
        let file = self.define_class(cf, heap);

        if let Some(sup) = super_name {
            if self.raw_classes.contains_key(&sup) && !self.loaded.contains_key(&sup) {
                let _ = self.load_class(&sup, heap);
            }
        }

        Ok(file)
    }

    /// Resolve a method walking up the superclass hierarchy.
    pub fn resolve_method(
        &mut self,
        start_class: &str,
        name: &str,
        descriptor: &str,
        heap: &mut Heap,
    ) -> Option<(Arc<ClassFile>, usize)> {
        let mut current = Some(start_class.to_string());
        while let Some(cname) = current {
            let cf = match self.load_class(&cname, heap) {
                Ok(c) => c,
                Err(_) => break,
            };
            if let Some((idx, _)) = cf
                .methods
                .iter()
                .enumerate()
                .find(|(_, m)| m.name == name && m.descriptor == descriptor)
            {
                return Some((cf, idx));
            }
            current = cf.super_class.clone();
        }
        None
    }

    /// Check if `sub` is the same as or a subclass/implementor of `sup`.
    pub fn is_assignable_from(&self, sub: &str, sup: &str) -> bool {
        if sub == sup || sup == "java/lang/Object" {
            return true;
        }
        // Built-in CLDC/MIDP exception hierarchy
        if sup == "java/lang/Throwable"
            && (sub.ends_with("Exception") || sub.ends_with("Error") || sub == "java/lang/Throwable")
        {
            return true;
        }
        if sup == "java/lang/Exception" && sub.ends_with("Exception") {
            return true;
        }
        if sup == "java/lang/RuntimeException"
            && matches!(
                sub,
                "java/lang/NullPointerException"
                    | "java/lang/ArrayIndexOutOfBoundsException"
                    | "java/lang/ArithmeticException"
                    | "java/lang/IllegalArgumentException"
                    | "java/lang/NumberFormatException"
                    | "java/lang/ClassCastException"
            )
        {
            return true;
        }
        let mut current = Some(sub.to_string());
        while let Some(cname) = current {
            if cname == sup {
                return true;
            }
            if let Some(lc) = self.loaded.get(&cname) {
                if lc.file.interfaces.iter().any(|i| i == sup) {
                    return true;
                }
                current = lc.file.super_class.clone();
            } else {
                break;
            }
        }
        false
    }
}

fn init_static_fields(cf: &ClassFile, heap: &mut Heap) -> HashMap<String, Value> {
    let mut map = HashMap::new();
    for field in &cf.fields {
        if !field.is_static() {
            continue;
        }
        let mut val = Value::default_for_descriptor(&field.descriptor);
        if let Some(cv_idx) = field.constant_value_index() {
            if let Ok(c) = cf.constant_pool.get(cv_idx) {
                val = match c {
                    Constant::Integer(v) => Value::Int(*v),
                    Constant::Float(v) => Value::Float(*v),
                    Constant::Long(v) => Value::Long(*v),
                    Constant::Double(v) => Value::Double(*v),
                    Constant::String { string_index } => {
                        if let Ok(s) = cf.constant_pool.get_utf8(*string_index) {
                            Value::Ref(Some(heap.intern_string(s)))
                        } else {
                            Value::NULL
                        }
                    }
                    _ => val,
                };
            }
        }
        map.insert(format!("{}:{}", field.name, field.descriptor), val);
    }
    map
}
