pub mod audio;
pub mod font_bitmap;
pub mod graphics;
pub mod lcdui;
pub mod net;
pub mod rms;
pub mod runner;
pub mod state;

use superj2me_vm::Vm;

/// Register all MIDP 2.0, Nokia UI, RMS, Media, and Networking native classes/methods on `vm`.
pub fn register_midp(vm: &mut Vm) {
    lcdui::register_lcdui(vm);
    rms::register_rms(vm);
    net::register_net(vm);
    audio::register_media(vm);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphics::{GraphicsContext, GraphicsTarget, LEFT, Surface, TOP};
    use crate::state::MidpState;
    use superj2me_vm::heap::ArrayData;
    use superj2me_vm::value::Value;

    #[test]
    fn rasterizer_fill_rect_and_text() {
        let mut state = MidpState::new(64, 64, std::env::temp_dir());
        let mut g = GraphicsContext::new(GraphicsTarget::Screen, 64, 64);
        g.color = 0xFFFF_0000; // Red

        let mut surf = Surface {
            width: 64,
            height: 64,
            pixels: &mut state.framebuffer,
        };
        surf.fill_rect(&g, 10, 10, 20, 10);
        g.color = 0xFF00_FF00; // Green
        surf.draw_string(&g, "Hi", 2, 2, TOP | LEFT);

        assert_eq!(state.framebuffer[10 * 64 + 10], 0xFFFF_0000);
        assert_eq!(state.framebuffer[0], 0xFF00_0000);
    }

    #[test]
    fn rms_persists_records_to_disk() {
        let dir = std::env::temp_dir().join("superj2me_rms_test");
        let _ = std::fs::remove_dir_all(&dir);

        let mut vm = Vm::new();
        vm.set_host_data(MidpState::new(240, 320, dir.clone()));
        register_midp(&mut vm);

        let name = vm.heap.alloc_string("save1");
        let store = vm
            .natives
            .get(
                "javax/microedition/rms/RecordStore",
                "openRecordStore",
                "(Ljava/lang/String;Z)Ljavax/microedition/rms/RecordStore;",
            )
            .unwrap()(&mut vm, &[Value::Ref(Some(name)), Value::Int(1)])
        .unwrap()
        .unwrap();

        let payload = vm.heap.alloc_array(ArrayData::Byte(vec![10, 20, 30]));
        let rec_id = vm
            .natives
            .get("javax/microedition/rms/RecordStore", "addRecord", "([BII)I")
            .unwrap()(&mut vm, &[store, Value::Ref(Some(payload)), Value::Int(0), Value::Int(3)])
        .unwrap()
        .unwrap();
        assert_eq!(rec_id, Value::Int(1));

        // Re-open from disk and verify record persisted!
        let store2 = vm
            .natives
            .get(
                "javax/microedition/rms/RecordStore",
                "openRecordStore",
                "(Ljava/lang/String;Z)Ljavax/microedition/rms/RecordStore;",
            )
            .unwrap()(&mut vm, &[Value::Ref(Some(name)), Value::Int(0)])
        .unwrap()
        .unwrap();
        let got = vm
            .natives
            .get("javax/microedition/rms/RecordStore", "getRecord", "(I)[B")
            .unwrap()(&mut vm, &[store2, Value::Int(1)])
        .unwrap()
        .unwrap()
        .as_non_null_ref()
        .unwrap();

        match vm.heap.get_array(got).unwrap() {
            ArrayData::Byte(v) => assert_eq!(v, &[10, 20, 30]),
            _ => panic!("expected byte[]"),
        }

        let _ = std::fs::remove_dir_all(&dir);
    }
}
