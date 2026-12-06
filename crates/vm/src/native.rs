use std::collections::HashMap;
use crate::error::VmResult;
use crate::value::Value;
use crate::Vm;

pub type NativeFn = fn(&mut Vm, &[Value]) -> VmResult<Option<Value>>;

#[derive(Default)]
pub struct NativeRegistry {
    methods: HashMap<(String, String, String), NativeFn>,
}

impl NativeRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(
        &mut self,
        class: impl Into<String>,
        name: impl Into<String>,
        descriptor: impl Into<String>,
        func: NativeFn,
    ) {
        self.methods
            .insert((class.into(), name.into(), descriptor.into()), func);
    }

    pub fn get(&self, class: &str, name: &str, descriptor: &str) -> Option<NativeFn> {
        self.methods
            .get(&(class.to_string(), name.to_string(), descriptor.to_string()))
            .copied()
    }
}
