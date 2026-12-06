pub mod io;
pub mod lang;
pub mod util;

use superj2me_vm::Vm;

/// Register all CLDC 1.1 standard library native classes and methods on `vm`.
pub fn register_cldc(vm: &mut Vm) {
    lang::register_lang(vm);
    util::register_util(vm);
    io::register_io(vm);
}

#[cfg(test)]
mod tests {
    use super::*;
    use superj2me_vm::value::Value;

    #[test]
    fn data_streams_roundtrip_int_and_utf() {
        let mut vm = Vm::new();
        register_cldc(&mut vm);

        // Create ByteArrayOutputStream + DataOutputStream
        let baos = vm.heap.alloc_instance("java/io/ByteArrayOutputStream");
        vm.natives.get("java/io/ByteArrayOutputStream", "<init>", "()V").unwrap()(
            &mut vm,
            &[Value::Ref(Some(baos))],
        )
        .unwrap();

        let dos = vm.heap.alloc_instance("java/io/DataOutputStream");
        vm.natives
            .get("java/io/DataOutputStream", "<init>", "(Ljava/io/OutputStream;)V")
            .unwrap()(&mut vm, &[Value::Ref(Some(dos)), Value::Ref(Some(baos))])
        .unwrap();

        // Write int 0x12345678 and UTF string "Xin chào J2ME"
        vm.natives.get("java/io/DataOutputStream", "writeInt", "(I)V").unwrap()(
            &mut vm,
            &[Value::Ref(Some(dos)), Value::Int(0x1234_5678)],
        )
        .unwrap();

        let hello = vm.heap.alloc_string("Xin chào J2ME");
        vm.natives
            .get("java/io/DataOutputStream", "writeUTF", "(Ljava/lang/String;)V")
            .unwrap()(&mut vm, &[Value::Ref(Some(dos)), Value::Ref(Some(hello))])
        .unwrap();

        let byte_arr = vm
            .natives
            .get("java/io/ByteArrayOutputStream", "toByteArray", "()[B")
            .unwrap()(&mut vm, &[Value::Ref(Some(baos))])
        .unwrap()
        .unwrap();

        // Read back with ByteArrayInputStream + DataInputStream
        let bais = vm.heap.alloc_instance("java/io/ByteArrayInputStream");
        vm.natives.get("java/io/ByteArrayInputStream", "<init>", "([B)V").unwrap()(
            &mut vm,
            &[Value::Ref(Some(bais)), byte_arr],
        )
        .unwrap();

        let dis = vm.heap.alloc_instance("java/io/DataInputStream");
        vm.natives
            .get("java/io/DataInputStream", "<init>", "(Ljava/io/InputStream;)V")
            .unwrap()(&mut vm, &[Value::Ref(Some(dis)), Value::Ref(Some(bais))])
        .unwrap();

        let read_int = vm.natives.get("java/io/DataInputStream", "readInt", "()I").unwrap()(
            &mut vm,
            &[Value::Ref(Some(dis))],
        )
        .unwrap();
        assert_eq!(read_int, Some(Value::Int(0x1234_5678)));

        let read_utf = vm
            .natives
            .get("java/io/DataInputStream", "readUTF", "()Ljava/lang/String;")
            .unwrap()(&mut vm, &[Value::Ref(Some(dis))])
        .unwrap()
        .unwrap()
        .as_non_null_ref()
        .unwrap();
        assert_eq!(vm.heap.get_string(read_utf).unwrap(), "Xin chào J2ME");
    }

    #[test]
    fn vector_and_hashtable_with_gc() {
        let mut vm = Vm::new();
        register_cldc(&mut vm);

        let vec_id = vm.heap.alloc_instance("java/util/Vector");
        vm.natives.get("java/util/Vector", "<init>", "()V").unwrap()(
            &mut vm,
            &[Value::Ref(Some(vec_id))],
        )
        .unwrap();

        let item = vm.heap.alloc_string("SuperJ2ME");
        vm.natives
            .get("java/util/Vector", "addElement", "(Ljava/lang/Object;)V")
            .unwrap()(&mut vm, &[Value::Ref(Some(vec_id)), Value::Ref(Some(item))])
        .unwrap();

        // Pin only the Vector; GC must trace into VectorPayload and keep `item` alive!
        vm.pinned_roots.push(vec_id);
        let _junk = vm.heap.alloc_string("unreachable");
        let freed = vm.gc_collect();
        assert!(freed >= 1);

        let got = vm
            .natives
            .get("java/util/Vector", "elementAt", "(I)Ljava/lang/Object;")
            .unwrap()(&mut vm, &[Value::Ref(Some(vec_id)), Value::Int(0)])
        .unwrap()
        .unwrap()
        .as_non_null_ref()
        .unwrap();
        assert_eq!(vm.heap.get_string(got).unwrap(), "SuperJ2ME");
    }

    #[test]
    fn hashtable_boxed_short_keys() {
        let mut vm = Vm::new();
        register_cldc(&mut vm);

        let ht = vm.heap.alloc_instance("java/util/Hashtable");
        vm.natives.get("java/util/Hashtable", "<init>", "()V").unwrap()(
            &mut vm,
            &[Value::Ref(Some(ht))],
        )
        .unwrap();

        let k1 = vm.heap.alloc_instance("java/lang/Short");
        vm.natives.get("java/lang/Short", "<init>", "(S)V").unwrap()(
            &mut vm,
            &[Value::Ref(Some(k1)), Value::Int(42)],
        )
        .unwrap();

        let val = vm.heap.alloc_string("Skill42");
        vm.natives
            .get(
                "java/util/Hashtable",
                "put",
                "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;",
            )
            .unwrap()(
            &mut vm,
            &[Value::Ref(Some(ht)), Value::Ref(Some(k1)), Value::Ref(Some(val))],
        )
        .unwrap();

        let k2 = vm.heap.alloc_instance("java/lang/Short");
        vm.natives.get("java/lang/Short", "<init>", "(S)V").unwrap()(
            &mut vm,
            &[Value::Ref(Some(k2)), Value::Int(42)],
        )
        .unwrap();

        let got = vm
            .natives
            .get(
                "java/util/Hashtable",
                "get",
                "(Ljava/lang/Object;)Ljava/lang/Object;",
            )
            .unwrap()(&mut vm, &[Value::Ref(Some(ht)), Value::Ref(Some(k2))])
        .unwrap()
        .unwrap()
        .as_non_null_ref()
        .unwrap();
        assert_eq!(vm.heap.get_string(got).unwrap(), "Skill42");
    }
}
