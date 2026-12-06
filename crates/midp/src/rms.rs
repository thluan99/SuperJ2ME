use std::any::Any;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use superj2me_vm::Vm;
use superj2me_vm::error::{VmError, VmResult};
use superj2me_vm::heap::{ArrayData, NativePayload};
use superj2me_vm::value::Value;
use crate::state::MidpState;

pub struct RecordStorePayload {
    pub name: String,
    pub path: PathBuf,
    pub next_id: i32,
    pub records: BTreeMap<i32, Vec<u8>>,
}

impl RecordStorePayload {
    pub fn open(dir: &Path, name: &str, create_if_necessary: bool) -> VmResult<Self> {
        let safe_name: String = name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
            .collect();
        let path = dir.join(format!("{safe_name}.rms"));

        if path.exists() {
            let bytes = fs::read(&path)
                .map_err(|e| VmError::Internal(format!("RecordStore read error: {e}")))?;
            let (next_id, records) = deserialize_rms(&bytes);
            Ok(Self {
                name: name.to_string(),
                path,
                next_id,
                records,
            })
        } else if create_if_necessary {
            let _ = fs::create_dir_all(dir);
            let store = Self {
                name: name.to_string(),
                path,
                next_id: 1,
                records: BTreeMap::new(),
            };
            store.save();
            Ok(store)
        } else {
            Err(VmError::Internal(format!("RecordStoreNotFoundException: {name}")))
        }
    }

    pub fn save(&self) {
        if let Some(parent) = self.path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let bytes = serialize_rms(self.next_id, &self.records);
        let _ = fs::write(&self.path, bytes);
    }
}

impl NativePayload for RecordStorePayload {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

pub struct RecordEnumPayload {
    pub ids: Vec<i32>,
    pub pos: usize,
}

impl NativePayload for RecordEnumPayload {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

fn serialize_rms(next_id: i32, records: &BTreeMap<i32, Vec<u8>>) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&next_id.to_le_bytes());
    out.extend_from_slice(&(records.len() as u32).to_le_bytes());
    for (&id, data) in records {
        out.extend_from_slice(&id.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(data);
    }
    out
}

fn deserialize_rms(bytes: &[u8]) -> (i32, BTreeMap<i32, Vec<u8>>) {
    let mut records = BTreeMap::new();
    if bytes.len() < 8 {
        return (1, records);
    }
    let next_id = i32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    let count = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    let mut pos = 8;
    for _ in 0..count {
        if pos + 8 > bytes.len() {
            break;
        }
        let id = i32::from_le_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]]);
        let len = u32::from_le_bytes([
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
        ]) as usize;
        pos += 8;
        if pos + len > bytes.len() {
            break;
        }
        records.insert(id, bytes[pos..pos + len].to_vec());
        pos += len;
    }
    (next_id.max(1), records)
}

pub fn register_rms(vm: &mut Vm) {
    let n = &mut vm.natives;

    n.register(
        "javax/microedition/rms/RecordStore",
        "openRecordStore",
        "(Ljava/lang/String;Z)Ljavax/microedition/rms/RecordStore;",
        |vm, args| {
            let name = vm.heap.get_string(args[0].as_non_null_ref()?)?.to_string();
            let create = args[1].as_int()? != 0;
            let dir = vm
                .host_data::<MidpState>()
                .map(|s| s.rms_dir.clone())
                .unwrap_or_else(|| PathBuf::from("rms"));
            let payload = RecordStorePayload::open(&dir, &name, create)?;
            let id = vm
                .heap
                .alloc_native("javax/microedition/rms/RecordStore", payload);
            Ok(Some(Value::Ref(Some(id))))
        },
    );

    n.register(
        "javax/microedition/rms/RecordStore",
        "deleteRecordStore",
        "(Ljava/lang/String;)V",
        |vm, args| {
            let name = vm.heap.get_string(args[0].as_non_null_ref()?)?.to_string();
            let dir = vm
                .host_data::<MidpState>()
                .map(|s| s.rms_dir.clone())
                .unwrap_or_else(|| PathBuf::from("rms"));
            let safe_name: String = name
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
                .collect();
            let _ = fs::remove_file(dir.join(format!("{safe_name}.rms")));
            Ok(None)
        },
    );

    n.register(
        "javax/microedition/rms/RecordStore",
        "listRecordStores",
        "()[Ljava/lang/String;",
        |vm, _| {
            let dir = vm
                .host_data::<MidpState>()
                .map(|s| s.rms_dir.clone())
                .unwrap_or_else(|| PathBuf::from("rms"));
            let mut names = Vec::new();
            if let Ok(entries) = fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    if let Some(stem) = entry.path().file_stem().and_then(|s| s.to_str()) {
                        if entry.path().extension().and_then(|s| s.to_str()) == Some("rms") {
                            names.push(stem.to_string());
                        }
                    }
                }
            }
            if names.is_empty() {
                return Ok(Some(Value::NULL));
            }
            let refs = names
                .into_iter()
                .map(|s| Some(vm.heap.alloc_string(s)))
                .collect();
            let arr = vm.heap.alloc_array(ArrayData::Ref {
                elem_type: "java/lang/String".into(),
                data: refs,
            });
            Ok(Some(Value::Ref(Some(arr))))
        },
    );

    n.register(
        "javax/microedition/rms/RecordStore",
        "addRecord",
        "([BII)I",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let data = extract_byte_slice(vm, args[1], args[2].as_int()?, args[3].as_int()?)?;
            let store = vm
                .heap
                .get_native_mut::<RecordStorePayload>(this)
                .ok_or_else(|| VmError::Internal("invalid RecordStore".into()))?;
            let id = store.next_id;
            store.next_id += 1;
            store.records.insert(id, data);
            store.save();
            Ok(Some(Value::Int(id)))
        },
    );

    n.register(
        "javax/microedition/rms/RecordStore",
        "setRecord",
        "(I[BII)V",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let rec_id = args[1].as_int()?;
            let data = extract_byte_slice(vm, args[2], args[3].as_int()?, args[4].as_int()?)?;
            let store = vm
                .heap
                .get_native_mut::<RecordStorePayload>(this)
                .ok_or_else(|| VmError::Internal("invalid RecordStore".into()))?;
            store.records.insert(rec_id, data);
            if rec_id >= store.next_id {
                store.next_id = rec_id + 1;
            }
            store.save();
            Ok(None)
        },
    );

    n.register(
        "javax/microedition/rms/RecordStore",
        "getRecord",
        "(I)[B",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let rec_id = args[1].as_int()?;
            let bytes = vm
                .heap
                .get_native::<RecordStorePayload>(this)
                .and_then(|s| s.records.get(&rec_id))
                .cloned()
                .ok_or_else(|| VmError::Internal(format!("InvalidRecordIDException: {rec_id}")))?;
            let signed: Vec<i8> = bytes.into_iter().map(|b| b as i8).collect();
            let arr = vm.heap.alloc_array(ArrayData::Byte(signed));
            Ok(Some(Value::Ref(Some(arr))))
        },
    );

    n.register(
        "javax/microedition/rms/RecordStore",
        "deleteRecord",
        "(I)V",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let rec_id = args[1].as_int()?;
            if let Some(store) = vm.heap.get_native_mut::<RecordStorePayload>(this) {
                store.records.remove(&rec_id);
                store.save();
            }
            Ok(None)
        },
    );

    n.register(
        "javax/microedition/rms/RecordStore",
        "getNumRecords",
        "()I",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let count = vm
                .heap
                .get_native::<RecordStorePayload>(this)
                .map(|s| s.records.len() as i32)
                .unwrap_or(0);
            Ok(Some(Value::Int(count)))
        },
    );

    n.register(
        "javax/microedition/rms/RecordStore",
        "getNextRecordID",
        "()I",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let id = vm
                .heap
                .get_native::<RecordStorePayload>(this)
                .map(|s| s.next_id)
                .unwrap_or(1);
            Ok(Some(Value::Int(id)))
        },
    );

    n.register(
        "javax/microedition/rms/RecordStore",
        "closeRecordStore",
        "()V",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            if let Some(store) = vm.heap.get_native::<RecordStorePayload>(this) {
                store.save();
            }
            Ok(None)
        },
    );

    n.register(
        "javax/microedition/rms/RecordStore",
        "enumerateRecords",
        "(Ljavax/microedition/rms/RecordFilter;Ljavax/microedition/rms/RecordComparator;Z)Ljavax/microedition/rms/RecordEnumeration;",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let ids: Vec<i32> = vm
                .heap
                .get_native::<RecordStorePayload>(this)
                .map(|s| s.records.keys().copied().collect())
                .unwrap_or_default();
            let id = vm.heap.alloc_native(
                "javax/microedition/rms/RecordEnumeration",
                RecordEnumPayload { ids, pos: 0 },
            );
            Ok(Some(Value::Ref(Some(id))))
        },
    );

    n.register(
        "javax/microedition/rms/RecordEnumeration",
        "hasNextElement",
        "()Z",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let has = vm
                .heap
                .get_native::<RecordEnumPayload>(this)
                .map(|e| e.pos < e.ids.len())
                .unwrap_or(false);
            Ok(Some(Value::Int(i32::from(has))))
        },
    );

    n.register(
        "javax/microedition/rms/RecordEnumeration",
        "nextRecordId",
        "()I",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let e = vm
                .heap
                .get_native_mut::<RecordEnumPayload>(this)
                .ok_or_else(|| VmError::Internal("invalid RecordEnumeration".into()))?;
            if e.pos >= e.ids.len() {
                return Err(VmError::Internal("InvalidRecordIDException".into()));
            }
            let id = e.ids[e.pos];
            e.pos += 1;
            Ok(Some(Value::Int(id)))
        },
    );

    n.register(
        "javax/microedition/rms/RecordEnumeration",
        "destroy",
        "()V",
        |_vm, _| Ok(None),
    );
}

fn extract_byte_slice(vm: &Vm, arr_val: Value, off: i32, len: i32) -> VmResult<Vec<u8>> {
    let Some(arr_id) = arr_val.as_ref()? else {
        return Ok(Vec::new());
    };
    let o = off.max(0) as usize;
    let l = len.max(0) as usize;
    match vm.heap.get_array(arr_id)? {
        ArrayData::Byte(v) => {
            let start = o.min(v.len());
            let end = (start + l).min(v.len());
            Ok(v[start..end].iter().map(|&b| b as u8).collect())
        }
        _ => Err(VmError::TypeMismatch("expected byte[]")),
    }
}
