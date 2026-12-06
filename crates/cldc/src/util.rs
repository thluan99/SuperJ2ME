use std::any::Any;
use std::time::{SystemTime, UNIX_EPOCH};
use superj2me_vm::Vm;
use superj2me_vm::error::VmError;
use superj2me_vm::heap::{ArrayData, HeapObject, NativePayload};
use superj2me_vm::value::{ObjectId, Value};

pub struct VectorPayload {
    pub items: Vec<Option<ObjectId>>,
}

impl NativePayload for VectorPayload {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
    fn trace(&self, out: &mut Vec<ObjectId>) {
        for item in &self.items {
            if let Some(id) = *item {
                out.push(id);
            }
        }
    }
}

pub struct HashtablePayload {
    pub entries: Vec<(ObjectId, ObjectId)>,
}

impl NativePayload for HashtablePayload {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
    fn trace(&self, out: &mut Vec<ObjectId>) {
        for &(k, v) in &self.entries {
            out.push(k);
            out.push(v);
        }
    }
}

pub struct EnumerationPayload {
    pub items: Vec<Option<ObjectId>>,
    pub index: usize,
}

impl NativePayload for EnumerationPayload {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
    fn trace(&self, out: &mut Vec<ObjectId>) {
        for item in &self.items {
            if let Some(id) = *item {
                out.push(id);
            }
        }
    }
}

pub struct RandomPayload {
    pub seed: u64,
}

impl RandomPayload {
    pub fn new(seed: u64) -> Self {
        Self {
            seed: (seed ^ 0x5DEECE66D) & ((1u64 << 48) - 1),
        }
    }

    pub fn next_bits(&mut self, bits: u32) -> i32 {
        self.seed = (self.seed.wrapping_mul(0x5DEECE66D).wrapping_add(0xB)) & ((1u64 << 48) - 1);
        (self.seed >> (48 - bits)) as i32
    }

    pub fn next_int_bound(&mut self, bound: i32) -> i32 {
        if (bound & -bound) == bound {
            return (((bound as i64) * (self.next_bits(31) as i64)) >> 31) as i32;
        }
        loop {
            let bits = self.next_bits(31);
            let val = bits % bound;
            if bits - val + (bound - 1) >= 0 {
                return val;
            }
        }
    }
}

impl NativePayload for RandomPayload {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

fn java_key_equals(vm: &Vm, a: ObjectId, b: ObjectId) -> bool {
    if a == b {
        return true;
    }
    match (vm.heap.get(a), vm.heap.get(b)) {
        (Ok(HeapObject::StringObj(sa)), Ok(HeapObject::StringObj(sb))) => sa == sb,
        (Ok(HeapObject::Instance(ia)), Ok(HeapObject::Instance(ib)))
            if ia.class_name == ib.class_name
                && matches!(
                    ia.class_name.as_str(),
                    "java/lang/Integer"
                        | "java/lang/Short"
                        | "java/lang/Byte"
                        | "java/lang/Long"
                        | "java/lang/Character"
                        | "java/lang/Boolean"
                ) =>
        {
            ia.fields.get("value") == ib.fields.get("value")
        }
        _ => false,
    }
}

pub fn register_util(vm: &mut Vm) {
    let n = &mut vm.natives;

    // --- Vector ---
    for desc in ["()V", "(I)V", "(II)V"] {
        n.register("java/util/Vector", "<init>", desc, |vm, args| {
            let this = args[0].as_non_null_ref()?;
            vm.heap.set_native(this, VectorPayload { items: Vec::new() });
            Ok(None)
        });
    }
    n.register(
        "java/util/Vector",
        "addElement",
        "(Ljava/lang/Object;)V",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let elem = args[1].as_ref()?;
            if let Some(v) = vm.heap.get_native_mut::<VectorPayload>(this) {
                v.items.push(elem);
            }
            Ok(None)
        },
    );
    n.register(
        "java/util/Vector",
        "insertElementAt",
        "(Ljava/lang/Object;I)V",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let elem = args[1].as_ref()?;
            let idx = args[2].as_int()? as usize;
            if let Some(v) = vm.heap.get_native_mut::<VectorPayload>(this) {
                let pos = idx.min(v.items.len());
                v.items.insert(pos, elem);
            }
            Ok(None)
        },
    );
    n.register(
        "java/util/Vector",
        "setElementAt",
        "(Ljava/lang/Object;I)V",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let elem = args[1].as_ref()?;
            let idx = args[2].as_int()? as usize;
            if let Some(v) = vm.heap.get_native_mut::<VectorPayload>(this) {
                if idx < v.items.len() {
                    v.items[idx] = elem;
                }
            }
            Ok(None)
        },
    );
    n.register(
        "java/util/Vector",
        "elementAt",
        "(I)Ljava/lang/Object;",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let idx = args[1].as_int()?;
            let v = vm
                .heap
                .get_native::<VectorPayload>(this)
                .ok_or_else(|| VmError::Internal("invalid Vector".into()))?;
            if idx < 0 || (idx as usize) >= v.items.len() {
                return Err(VmError::ArrayIndexOutOfBounds {
                    index: idx,
                    length: v.items.len(),
                });
            }
            Ok(Some(Value::Ref(v.items[idx as usize])))
        },
    );
    n.register("java/util/Vector", "size", "()I", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let len = vm
            .heap
            .get_native::<VectorPayload>(this)
            .map(|v| v.items.len() as i32)
            .unwrap_or(0);
        Ok(Some(Value::Int(len)))
    });
    n.register("java/util/Vector", "isEmpty", "()Z", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let empty = vm
            .heap
            .get_native::<VectorPayload>(this)
            .map(|v| v.items.is_empty())
            .unwrap_or(true);
        Ok(Some(Value::Int(i32::from(empty))))
    });
    n.register("java/util/Vector", "removeElementAt", "(I)V", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let idx = args[1].as_int()? as usize;
        if let Some(v) = vm.heap.get_native_mut::<VectorPayload>(this) {
            if idx < v.items.len() {
                v.items.remove(idx);
            }
        }
        Ok(None)
    });
    n.register(
        "java/util/Vector",
        "removeElement",
        "(Ljava/lang/Object;)Z",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let target = args[1].as_ref()?;
            let idx = {
                let items = &vm
                    .heap
                    .get_native::<VectorPayload>(this)
                    .ok_or_else(|| VmError::Internal("invalid Vector".into()))?
                    .items;
                items.iter().position(|&item| match (item, target) {
                    (None, None) => true,
                    (Some(a), Some(b)) => java_key_equals(vm, a, b),
                    _ => false,
                })
            };
            if let Some(i) = idx {
                vm.heap.get_native_mut::<VectorPayload>(this).unwrap().items.remove(i);
                Ok(Some(Value::Int(1)))
            } else {
                Ok(Some(Value::Int(0)))
            }
        },
    );
    n.register("java/util/Vector", "removeAllElements", "()V", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        if let Some(v) = vm.heap.get_native_mut::<VectorPayload>(this) {
            v.items.clear();
        }
        Ok(None)
    });
    n.register(
        "java/util/Vector",
        "firstElement",
        "()Ljava/lang/Object;",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let v = vm
                .heap
                .get_native::<VectorPayload>(this)
                .ok_or_else(|| VmError::Internal("invalid Vector".into()))?;
            Ok(Some(Value::Ref(v.items.first().copied().flatten())))
        },
    );
    n.register(
        "java/util/Vector",
        "lastElement",
        "()Ljava/lang/Object;",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let v = vm
                .heap
                .get_native::<VectorPayload>(this)
                .ok_or_else(|| VmError::Internal("invalid Vector".into()))?;
            Ok(Some(Value::Ref(v.items.last().copied().flatten())))
        },
    );
    n.register(
        "java/util/Vector",
        "indexOf",
        "(Ljava/lang/Object;)I",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let target = args[1].as_ref()?;
            let idx = vm
                .heap
                .get_native::<VectorPayload>(this)
                .and_then(|v| {
                    v.items.iter().position(|&item| match (item, target) {
                        (None, None) => true,
                        (Some(a), Some(b)) => java_key_equals(vm, a, b),
                        _ => false,
                    })
                })
                .map(|i| i as i32)
                .unwrap_or(-1);
            Ok(Some(Value::Int(idx)))
        },
    );
    n.register(
        "java/util/Vector",
        "contains",
        "(Ljava/lang/Object;)Z",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let target = args[1].as_ref()?;
            let found = vm
                .heap
                .get_native::<VectorPayload>(this)
                .map(|v| {
                    v.items.iter().any(|&item| match (item, target) {
                        (None, None) => true,
                        (Some(a), Some(b)) => java_key_equals(vm, a, b),
                        _ => false,
                    })
                })
                .unwrap_or(false);
            Ok(Some(Value::Int(i32::from(found))))
        },
    );
    n.register(
        "java/util/Vector",
        "elements",
        "()Ljava/util/Enumeration;",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let items = vm
                .heap
                .get_native::<VectorPayload>(this)
                .map(|v| v.items.clone())
                .unwrap_or_default();
            let id = vm.heap.alloc_native(
                "java/util/Enumeration",
                EnumerationPayload { items, index: 0 },
            );
            Ok(Some(Value::Ref(Some(id))))
        },
    );
    n.register(
        "java/util/Vector",
        "copyInto",
        "([Ljava/lang/Object;)V",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let arr_id = args[1].as_non_null_ref()?;
            let items = vm
                .heap
                .get_native::<VectorPayload>(this)
                .map(|v| v.items.clone())
                .unwrap_or_default();
            if let ArrayData::Ref { data, .. } = vm.heap.get_array_mut(arr_id)? {
                for (i, item) in items.into_iter().enumerate() {
                    if i < data.len() {
                        data[i] = item;
                    }
                }
            }
            Ok(None)
        },
    );

    // --- Hashtable ---
    for desc in ["()V", "(I)V"] {
        n.register("java/util/Hashtable", "<init>", desc, |vm, args| {
            let this = args[0].as_non_null_ref()?;
            vm.heap.set_native(
                this,
                HashtablePayload {
                    entries: Vec::new(),
                },
            );
            Ok(None)
        });
    }
    n.register(
        "java/util/Hashtable",
        "put",
        "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let key = args[1].as_non_null_ref()?;
            let val = args[2].as_non_null_ref()?;
            let existing_idx = {
                let ht = vm
                    .heap
                    .get_native::<HashtablePayload>(this)
                    .ok_or_else(|| VmError::Internal("invalid Hashtable".into()))?;
                ht.entries.iter().position(|&(k, _)| java_key_equals(vm, k, key))
            };
            let ht = vm.heap.get_native_mut::<HashtablePayload>(this).unwrap();
            if let Some(i) = existing_idx {
                let old = ht.entries[i].1;
                ht.entries[i].1 = val;
                Ok(Some(Value::Ref(Some(old))))
            } else {
                ht.entries.push((key, val));
                Ok(Some(Value::NULL))
            }
        },
    );
    n.register(
        "java/util/Hashtable",
        "get",
        "(Ljava/lang/Object;)Ljava/lang/Object;",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let Some(key) = args[1].as_ref()? else {
                return Ok(Some(Value::NULL));
            };
            let found = vm
                .heap
                .get_native::<HashtablePayload>(this)
                .and_then(|ht| {
                    ht.entries
                        .iter()
                        .find(|&&(k, _)| java_key_equals(vm, k, key))
                        .map(|&(_, v)| v)
                });
            Ok(Some(Value::Ref(found)))
        },
    );
    n.register(
        "java/util/Hashtable",
        "remove",
        "(Ljava/lang/Object;)Ljava/lang/Object;",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let Some(key) = args[1].as_ref()? else {
                return Ok(Some(Value::NULL));
            };
            let idx = vm
                .heap
                .get_native::<HashtablePayload>(this)
                .and_then(|ht| ht.entries.iter().position(|&(k, _)| java_key_equals(vm, k, key)));
            if let Some(i) = idx {
                let (_, old) = vm
                    .heap
                    .get_native_mut::<HashtablePayload>(this)
                    .unwrap()
                    .entries
                    .remove(i);
                Ok(Some(Value::Ref(Some(old))))
            } else {
                Ok(Some(Value::NULL))
            }
        },
    );
    n.register(
        "java/util/Hashtable",
        "containsKey",
        "(Ljava/lang/Object;)Z",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let Some(key) = args[1].as_ref()? else {
                return Ok(Some(Value::Int(0)));
            };
            let found = vm
                .heap
                .get_native::<HashtablePayload>(this)
                .map(|ht| ht.entries.iter().any(|&(k, _)| java_key_equals(vm, k, key)))
                .unwrap_or(false);
            Ok(Some(Value::Int(i32::from(found))))
        },
    );
    n.register("java/util/Hashtable", "size", "()I", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let sz = vm
            .heap
            .get_native::<HashtablePayload>(this)
            .map(|ht| ht.entries.len() as i32)
            .unwrap_or(0);
        Ok(Some(Value::Int(sz)))
    });
    n.register("java/util/Hashtable", "clear", "()V", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        if let Some(ht) = vm.heap.get_native_mut::<HashtablePayload>(this) {
            ht.entries.clear();
        }
        Ok(None)
    });
    n.register(
        "java/util/Hashtable",
        "keys",
        "()Ljava/util/Enumeration;",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let items = vm
                .heap
                .get_native::<HashtablePayload>(this)
                .map(|ht| ht.entries.iter().map(|&(k, _)| Some(k)).collect())
                .unwrap_or_default();
            let id = vm.heap.alloc_native(
                "java/util/Enumeration",
                EnumerationPayload { items, index: 0 },
            );
            Ok(Some(Value::Ref(Some(id))))
        },
    );
    n.register(
        "java/util/Hashtable",
        "elements",
        "()Ljava/util/Enumeration;",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let items = vm
                .heap
                .get_native::<HashtablePayload>(this)
                .map(|ht| ht.entries.iter().map(|&(_, v)| Some(v)).collect())
                .unwrap_or_default();
            let id = vm.heap.alloc_native(
                "java/util/Enumeration",
                EnumerationPayload { items, index: 0 },
            );
            Ok(Some(Value::Ref(Some(id))))
        },
    );

    // --- Enumeration ---
    n.register(
        "java/util/Enumeration",
        "hasMoreElements",
        "()Z",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let has = vm
                .heap
                .get_native::<EnumerationPayload>(this)
                .map(|e| e.index < e.items.len())
                .unwrap_or(false);
            Ok(Some(Value::Int(i32::from(has))))
        },
    );
    n.register(
        "java/util/Enumeration",
        "nextElement",
        "()Ljava/lang/Object;",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let e = vm
                .heap
                .get_native_mut::<EnumerationPayload>(this)
                .ok_or_else(|| VmError::Internal("invalid Enumeration".into()))?;
            if e.index >= e.items.len() {
                return Err(VmError::Internal("NoSuchElementException".into()));
            }
            let item = e.items[e.index];
            e.index += 1;
            Ok(Some(Value::Ref(item)))
        },
    );

    // --- Random ---
    n.register("java/util/Random", "<init>", "()V", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1234567);
        vm.heap.set_native(this, RandomPayload::new(now));
        Ok(None)
    });
    n.register("java/util/Random", "<init>", "(J)V", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let seed = args[1].as_long()? as u64;
        vm.heap.set_native(this, RandomPayload::new(seed));
        Ok(None)
    });
    n.register("java/util/Random", "setSeed", "(J)V", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let seed = args[1].as_long()? as u64;
        vm.heap.set_native(this, RandomPayload::new(seed));
        Ok(None)
    });
    n.register("java/util/Random", "nextInt", "()I", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let r = vm
            .heap
            .get_native_mut::<RandomPayload>(this)
            .ok_or_else(|| VmError::Internal("invalid Random".into()))?;
        Ok(Some(Value::Int(r.next_bits(32))))
    });
    n.register("java/util/Random", "nextInt", "(I)I", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let bound = args[1].as_int()?;
        if bound <= 0 {
            return Err(VmError::Internal("IllegalArgumentException: bound <= 0".into()));
        }
        let r = vm
            .heap
            .get_native_mut::<RandomPayload>(this)
            .ok_or_else(|| VmError::Internal("invalid Random".into()))?;
        Ok(Some(Value::Int(r.next_int_bound(bound))))
    });
    n.register("java/util/Random", "nextLong", "()J", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let r = vm
            .heap
            .get_native_mut::<RandomPayload>(this)
            .ok_or_else(|| VmError::Internal("invalid Random".into()))?;
        let hi = (r.next_bits(32) as i64) << 32;
        let lo = (r.next_bits(32) as u32) as i64;
        Ok(Some(Value::Long(hi | lo)))
    });

    // --- Date ---
    n.register("java/util/Date", "<init>", "()V", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        vm.heap
            .get_instance_mut(this)?
            .fields
            .insert("time".into(), Value::Long(ms));
        Ok(None)
    });
    n.register("java/util/Date", "<init>", "(J)V", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let ms = args[1].as_long()?;
        vm.heap
            .get_instance_mut(this)?
            .fields
            .insert("time".into(), Value::Long(ms));
        Ok(None)
    });
    n.register("java/util/Date", "getTime", "()J", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let ms = vm
            .heap
            .get_instance(this)?
            .fields
            .get("time")
            .copied()
            .unwrap_or(Value::Long(0));
        Ok(Some(ms))
    });

    // --- Calendar & TimeZone ---
    n.register(
        "java/util/TimeZone",
        "getTimeZone",
        "(Ljava/lang/String;)Ljava/util/TimeZone;",
        |vm, _| {
            let id = vm.heap.alloc_instance("java/util/TimeZone");
            Ok(Some(Value::Ref(Some(id))))
        },
    );
    n.register(
        "java/util/Calendar",
        "getInstance",
        "()Ljava/util/Calendar;",
        |vm, _| {
            let id = vm.heap.alloc_instance("java/util/Calendar");
            let ms = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0);
            vm.heap
                .get_instance_mut(id)?
                .fields
                .insert("time".into(), Value::Long(ms));
            Ok(Some(Value::Ref(Some(id))))
        },
    );
    n.register(
        "java/util/Calendar",
        "setTime",
        "(Ljava/util/Date;)V",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let date_id = args[1].as_non_null_ref()?;
            let ms = vm
                .heap
                .get_instance(date_id)?
                .fields
                .get("time")
                .copied()
                .unwrap_or(Value::Long(0));
            vm.heap
                .get_instance_mut(this)?
                .fields
                .insert("time".into(), ms);
            Ok(None)
        },
    );
    n.register(
        "java/util/Calendar",
        "setTimeZone",
        "(Ljava/util/TimeZone;)V",
        |_vm, _| Ok(None),
    );
    n.register("java/util/Calendar", "get", "(I)I", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let field = args[1].as_int()?;
        let ms = vm
            .heap
            .get_instance(this)?
            .fields
            .get("time")
            .and_then(|v| v.as_long().ok())
            .unwrap_or(0);
        let secs = (ms / 1000).max(0) as u64;
        let val = match field {
            1 => 2026,                          // YEAR
            2 => 11,                            // MONTH (0-based)
            5 => ((secs / 86400) % 28 + 1) as i32, // DAY_OF_MONTH
            10 => ((secs / 3600) % 12) as i32,  // HOUR
            11 => ((secs / 3600) % 24) as i32,  // HOUR_OF_DAY
            12 => ((secs / 60) % 60) as i32,    // MINUTE
            13 => (secs % 60) as i32,           // SECOND
            _ => 0,
        };
        Ok(Some(Value::Int(val)))
    });
}
