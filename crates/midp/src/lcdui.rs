use superj2me_cldc::io::InputStreamPayload;
use superj2me_vm::Vm;
use superj2me_vm::error::{VmError, VmResult};
use superj2me_vm::heap::ArrayData;
use superj2me_vm::value::{ObjectId, Value};
use crate::font_bitmap::{CHAR_H, CHAR_W};
use crate::graphics::{
    GraphicsContext, GraphicsTarget, ImageBuffer, Surface, TRANS_NONE,
};
use crate::state::MidpState;

/// Helper to execute a drawing closure against either the screen framebuffer or an offscreen `Image`.
fn with_graphics_surface<F>(vm: &mut Vm, g_id: ObjectId, f: F) -> VmResult<()>
where
    F: FnOnce(&GraphicsContext, &mut Surface<'_>),
{
    let ctx = vm
        .heap
        .get_native::<GraphicsContext>(g_id)
        .cloned()
        .ok_or_else(|| VmError::Internal("invalid Graphics context".into()))?;

    match ctx.target {
        GraphicsTarget::Screen => {
            if let Some(state) = vm.host_data_mut::<MidpState>() {
                let mut surface = Surface {
                    width: state.width as i32,
                    height: state.height as i32,
                    pixels: &mut state.framebuffer,
                };
                f(&ctx, &mut surface);
            }
        }
        GraphicsTarget::Image(img_id) => {
            if let Some(img) = vm.heap.get_native_mut::<ImageBuffer>(img_id) {
                let mut surface = Surface {
                    width: img.width as i32,
                    height: img.height as i32,
                    pixels: &mut img.pixels,
                };
                f(&ctx, &mut surface);
            }
        }
    }
    Ok(())
}

pub fn register_lcdui(vm: &mut Vm) {
    let n = &mut vm.natives;

    // --- MIDlet ---
    n.register("javax/microedition/midlet/MIDlet", "<init>", "()V", |_vm, _| Ok(None));
    n.register(
        "javax/microedition/midlet/MIDlet",
        "getAppProperty",
        "(Ljava/lang/String;)Ljava/lang/String;",
        |vm, args| {
            let key = vm.heap.get_string(args[1].as_non_null_ref()?)?.to_string();
            if let Some(val) = vm.manifest.get(&key).map(str::to_string) {
                let id = vm.heap.alloc_string(val);
                Ok(Some(Value::Ref(Some(id))))
            } else {
                Ok(Some(Value::NULL))
            }
        },
    );
    n.register(
        "javax/microedition/midlet/MIDlet",
        "notifyDestroyed",
        "()V",
        |vm, _| {
            if let Some(s) = vm.host_data_mut::<MidpState>() {
                s.midlet_destroyed = true;
            }
            Ok(None)
        },
    );
    n.register("javax/microedition/midlet/MIDlet", "notifyPaused", "()V", |_vm, _| Ok(None));
    n.register(
        "javax/microedition/midlet/MIDlet",
        "platformRequest",
        "(Ljava/lang/String;)Z",
        |_vm, _| Ok(Some(Value::Int(0))),
    );

    // --- Display ---
    n.register(
        "javax/microedition/lcdui/Display",
        "getDisplay",
        "(Ljavax/microedition/midlet/MIDlet;)Ljavax/microedition/lcdui/Display;",
        |vm, _| {
            let id = vm.heap.alloc_instance("javax/microedition/lcdui/Display");
            Ok(Some(Value::Ref(Some(id))))
        },
    );
    n.register(
        "javax/microedition/lcdui/Display",
        "setCurrent",
        "(Ljavax/microedition/lcdui/Displayable;)V",
        |vm, args| {
            let disp = args[1].as_ref()?;
            if let Some(s) = vm.host_data_mut::<MidpState>() {
                s.current_displayable = disp;
                s.repaint_requested = true;
            }
            if let Some(d_id) = disp {
                if !vm.pinned_roots.contains(&d_id) {
                    vm.pinned_roots.push(d_id);
                }
                let _ = vm.invoke_instance(d_id, "showNotify", "()V", &[], 50_000);
            }
            Ok(None)
        },
    );
    n.register(
        "javax/microedition/lcdui/Display",
        "setCurrent",
        "(Ljavax/microedition/lcdui/Alert;Ljavax/microedition/lcdui/Displayable;)V",
        |vm, args| {
            let next = args[2].as_ref()?;
            if let Some(s) = vm.host_data_mut::<MidpState>() {
                s.current_displayable = next;
                s.repaint_requested = true;
            }
            Ok(None)
        },
    );
    n.register(
        "javax/microedition/lcdui/Display",
        "getCurrent",
        "()Ljavax/microedition/lcdui/Displayable;",
        |vm, _| {
            let cur = vm
                .host_data::<MidpState>()
                .and_then(|s| s.current_displayable);
            Ok(Some(Value::Ref(cur)))
        },
    );
    n.register("javax/microedition/lcdui/Display", "isColor", "()Z", |_vm, _| Ok(Some(Value::Int(1))));
    n.register("javax/microedition/lcdui/Display", "numColors", "()I", |_vm, _| Ok(Some(Value::Int(16_777_216))));
    n.register("javax/microedition/lcdui/Display", "vibrate", "(I)Z", |_vm, _| Ok(Some(Value::Int(1))));
    n.register("javax/microedition/lcdui/Display", "flashBacklight", "(I)Z", |_vm, _| Ok(Some(Value::Int(1))));
    n.register(
        "javax/microedition/lcdui/Display",
        "callSerially",
        "(Ljava/lang/Runnable;)V",
        |vm, args| {
            if let Some(r_id) = args[1].as_ref()? {
                let _ = vm.invoke_instance(r_id, "run", "()V", &[], 100_000);
            }
            Ok(None)
        },
    );

    // --- Displayable / Canvas / GameCanvas / Nokia FullCanvas ---
    for cls in [
        "javax/microedition/lcdui/Displayable",
        "javax/microedition/lcdui/Canvas",
        "javax/microedition/lcdui/game/GameCanvas",
        "com/nokia/mid/ui/FullCanvas",
        "javax/microedition/lcdui/Screen",
        "javax/microedition/lcdui/Form",
        "javax/microedition/lcdui/List",
        "javax/microedition/lcdui/TextBox",
        "javax/microedition/lcdui/Alert",
    ] {
        n.register(cls, "<init>", "()V", |_vm, _| Ok(None));
        n.register(cls, "getWidth", "()I", |vm, _| {
            let w = vm.host_data::<MidpState>().map(|s| s.width as i32).unwrap_or(240);
            Ok(Some(Value::Int(w)))
        });
        n.register(cls, "getHeight", "()I", |vm, _| {
            let h = vm.host_data::<MidpState>().map(|s| s.height as i32).unwrap_or(320);
            Ok(Some(Value::Int(h)))
        });
        n.register(cls, "setFullScreenMode", "(Z)V", |_vm, _| Ok(None));
        n.register(cls, "isDoubleBuffered", "()Z", |_vm, _| Ok(Some(Value::Int(1))));
        n.register(cls, "hasPointerEvents", "()Z", |_vm, _| Ok(Some(Value::Int(1))));
        n.register(cls, "hasPointerMotionEvents", "()Z", |_vm, _| Ok(Some(Value::Int(1))));
        n.register(cls, "hasRepeatEvents", "()Z", |_vm, _| Ok(Some(Value::Int(1))));
        n.register(cls, "repaint", "()V", |vm, _| {
            if let Some(s) = vm.host_data_mut::<MidpState>() {
                s.repaint_requested = true;
            }
            Ok(None)
        });
        n.register(cls, "repaint", "(IIII)V", |vm, _| {
            if let Some(s) = vm.host_data_mut::<MidpState>() {
                s.repaint_requested = true;
            }
            Ok(None)
        });
        n.register(cls, "serviceRepaints", "()V", |_vm, _| Ok(None));
        n.register(cls, "setTitle", "(Ljava/lang/String;)V", |vm, args| {
            let this = args[0].as_non_null_ref()?;
            vm.heap
                .get_instance_mut(this)?
                .fields
                .insert("title".into(), args[1]);
            Ok(None)
        });
        n.register(cls, "addCommand", "(Ljavax/microedition/lcdui/Command;)V", |vm, args| {
            let this = args[0].as_non_null_ref()?;
            if let Some(cmd_id) = args[1].as_ref()? {
                if !vm.pinned_roots.contains(&cmd_id) {
                    vm.pinned_roots.push(cmd_id);
                }
                if let Some(s) = vm.host_data_mut::<MidpState>() {
                    let list = s.displayable_commands.entry(this).or_default();
                    if !list.contains(&cmd_id) {
                        list.push(cmd_id);
                    }
                }
            }
            Ok(None)
        });
        n.register(cls, "removeCommand", "(Ljavax/microedition/lcdui/Command;)V", |vm, args| {
            let this = args[0].as_non_null_ref()?;
            if let Some(cmd_id) = args[1].as_ref()? {
                if let Some(s) = vm.host_data_mut::<MidpState>() {
                    if let Some(list) = s.displayable_commands.get_mut(&this) {
                        list.retain(|&id| id != cmd_id);
                    }
                }
            }
            Ok(None)
        });
        n.register(
            cls,
            "setCommandListener",
            "(Ljavax/microedition/lcdui/CommandListener;)V",
            |vm, args| {
                let this = args[0].as_non_null_ref()?;
                vm.heap
                    .get_instance_mut(this)?
                    .fields
                    .insert("commandListener".into(), args[1]);
                Ok(None)
            },
        );
        n.register(cls, "getGameAction", "(I)I", |_vm, args| {
            let key = args[1].as_int()?;
            let action = match key {
                -1 | 50 => 1, // UP / '2'
                -2 | 56 => 6, // DOWN / '8'
                -3 | 52 => 2, // LEFT / '4'
                -4 | 54 => 5, // RIGHT / '6'
                -5 | 53 => 8, // FIRE / '5'
                55 => 9,      // GAME_A / '7'
                57 => 10,     // GAME_B / '9'
                42 => 11,     // GAME_C / '*'
                35 => 12,     // GAME_D / '#'
                _ => 0,
            };
            Ok(Some(Value::Int(action)))
        });
        n.register(cls, "getKeyCode", "(I)I", |_vm, args| {
            let action = args[1].as_int()?;
            let code = match action {
                1 => -1, // UP
                6 => -2, // DOWN
                2 => -3, // LEFT
                5 => -4, // RIGHT
                8 => -5, // FIRE
                _ => 0,
            };
            Ok(Some(Value::Int(code)))
        });
    }

    // GameCanvas specific
    n.register("javax/microedition/lcdui/game/GameCanvas", "<init>", "(Z)V", |_vm, _| Ok(None));
    n.register(
        "javax/microedition/lcdui/game/GameCanvas",
        "getGraphics",
        "()Ljavax/microedition/lcdui/Graphics;",
        |vm, _| {
            let (w, h) = vm
                .host_data::<MidpState>()
                .map(|s| (s.width, s.height))
                .unwrap_or((240, 320));
            let g_id = vm.heap.alloc_native(
                "javax/microedition/lcdui/Graphics",
                GraphicsContext::new(GraphicsTarget::Screen, w, h),
            );
            Ok(Some(Value::Ref(Some(g_id))))
        },
    );
    n.register(
        "javax/microedition/lcdui/game/GameCanvas",
        "flushGraphics",
        "()V",
        |_vm, _| Ok(None),
    );
    n.register(
        "javax/microedition/lcdui/game/GameCanvas",
        "flushGraphics",
        "(IIII)V",
        |_vm, _| Ok(None),
    );
    n.register(
        "javax/microedition/lcdui/game/GameCanvas",
        "getKeyStates",
        "()I",
        |vm, _| {
            let states = vm.host_data::<MidpState>().map(|s| s.key_states).unwrap_or(0);
            Ok(Some(Value::Int(states)))
        },
    );

    // Command / TextBox / Form / TextField stubs
    n.register(
        "javax/microedition/lcdui/Command",
        "<init>",
        "(Ljava/lang/String;II)V",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let inst = vm.heap.get_instance_mut(this)?;
            inst.fields.insert("label".into(), args[1]);
            inst.fields.insert("type".into(), args[2]);
            inst.fields.insert("priority".into(), args[3]);
            Ok(None)
        },
    );
    n.register(
        "javax/microedition/lcdui/Command",
        "getLabel",
        "()Ljava/lang/String;",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let v = vm
                .heap
                .get_instance(this)?
                .fields
                .get("label")
                .copied()
                .unwrap_or(Value::NULL);
            Ok(Some(v))
        },
    );
    n.register(
        "javax/microedition/lcdui/TextBox",
        "<init>",
        "(Ljava/lang/String;Ljava/lang/String;II)V",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let inst = vm.heap.get_instance_mut(this)?;
            inst.fields.insert("title".into(), args[1]);
            inst.fields.insert("text".into(), args[2]);
            inst.fields.insert("maxSize".into(), args[3]);
            inst.fields.insert("constraints".into(), args[4]);
            Ok(None)
        },
    );
    n.register(
        "javax/microedition/lcdui/TextBox",
        "getString",
        "()Ljava/lang/String;",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let v = vm
                .heap
                .get_instance(this)?
                .fields
                .get("text")
                .copied()
                .unwrap_or_else(|| Value::Ref(Some(vm.heap.alloc_string(""))));
            Ok(Some(v))
        },
    );
    n.register(
        "javax/microedition/lcdui/TextBox",
        "setString",
        "(Ljava/lang/String;)V",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            vm.heap
                .get_instance_mut(this)?
                .fields
                .insert("text".into(), args[1]);
            Ok(None)
        },
    );
    n.register(
        "javax/microedition/lcdui/TextBox",
        "size",
        "()I",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let text_id = vm
                .heap
                .get_instance(this)?
                .fields
                .get("text")
                .copied()
                .and_then(|v| v.as_ref().ok().flatten());
            let len = text_id
                .and_then(|id| vm.heap.get_string(id).ok())
                .map(|s| s.encode_utf16().count() as i32)
                .unwrap_or(0);
            Ok(Some(Value::Int(len)))
        },
    );
    n.register("javax/microedition/lcdui/TextBox", "setConstraints", "(I)V", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        vm.heap
            .get_instance_mut(this)?
            .fields
            .insert("constraints".into(), args[1]);
        Ok(None)
    });
    n.register("javax/microedition/lcdui/TextBox", "getConstraints", "()I", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let v = vm
            .heap
            .get_instance(this)?
            .fields
            .get("constraints")
            .copied()
            .unwrap_or(Value::Int(0));
        Ok(Some(v))
    });
    n.register("javax/microedition/lcdui/TextBox", "setMaxSize", "(I)I", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        vm.heap
            .get_instance_mut(this)?
            .fields
            .insert("maxSize".into(), args[1]);
        Ok(Some(args[1]))
    });
    n.register("javax/microedition/lcdui/TextBox", "getMaxSize", "()I", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let v = vm
            .heap
            .get_instance(this)?
            .fields
            .get("maxSize")
            .copied()
            .unwrap_or(Value::Int(256));
        Ok(Some(v))
    });

    // --- Font ---
    n.register(
        "javax/microedition/lcdui/Font",
        "getDefaultFont",
        "()Ljavax/microedition/lcdui/Font;",
        |vm, _| {
            let id = vm.heap.alloc_instance("javax/microedition/lcdui/Font");
            Ok(Some(Value::Ref(Some(id))))
        },
    );
    n.register(
        "javax/microedition/lcdui/Font",
        "getFont",
        "(III)Ljavax/microedition/lcdui/Font;",
        |vm, _| {
            let id = vm.heap.alloc_instance("javax/microedition/lcdui/Font");
            Ok(Some(Value::Ref(Some(id))))
        },
    );
    n.register("javax/microedition/lcdui/Font", "getHeight", "()I", |_vm, _| {
        Ok(Some(Value::Int(CHAR_H)))
    });
    n.register(
        "javax/microedition/lcdui/Font",
        "stringWidth",
        "(Ljava/lang/String;)I",
        |vm, args| {
            let s = vm.heap.get_string(args[1].as_non_null_ref()?)?;
            Ok(Some(Value::Int(s.chars().count() as i32 * CHAR_W)))
        },
    );
    n.register(
        "javax/microedition/lcdui/Font",
        "substringWidth",
        "(Ljava/lang/String;II)I",
        |_vm, args| {
            let len = args[3].as_int()?.max(0);
            Ok(Some(Value::Int(len * CHAR_W)))
        },
    );
    n.register("javax/microedition/lcdui/Font", "charWidth", "(C)I", |_vm, _| {
        Ok(Some(Value::Int(CHAR_W)))
    });
    n.register("javax/microedition/lcdui/Font", "charsWidth", "([CII)I", |_vm, args| {
        let len = args[3].as_int()?.max(0);
        Ok(Some(Value::Int(len * CHAR_W)))
    });

    // --- Image ---
    n.register(
        "javax/microedition/lcdui/Image",
        "createImage",
        "(II)Ljavax/microedition/lcdui/Image;",
        |vm, args| {
            let w = args[0].as_int()?.max(1) as u32;
            let h = args[1].as_int()?.max(1) as u32;
            let id = vm.heap.alloc_native(
                "javax/microedition/lcdui/Image",
                ImageBuffer::new(w, h, 0xFFFF_FFFF, true),
            );
            Ok(Some(Value::Ref(Some(id))))
        },
    );
    n.register(
        "javax/microedition/lcdui/Image",
        "createImage",
        "(Ljava/lang/String;)Ljavax/microedition/lcdui/Image;",
        |vm, args| {
            let path = vm.heap.get_string(args[0].as_non_null_ref()?)?.to_string();
            let bytes = vm
                .get_resource(&path)
                .ok_or_else(|| VmError::Internal(format!("IOException: image not found: {path}")))?
                .to_vec();
            let buf = match ImageBuffer::from_encoded_bytes(&bytes) {
                Ok(b) => b,
                Err(e) => {
                    vm.stdout.push(format!("[Image.createImage({path})] decode error: {e}"));
                    return Err(VmError::Internal(e));
                }
            };
            let id = vm.heap.alloc_native("javax/microedition/lcdui/Image", buf);
            Ok(Some(Value::Ref(Some(id))))
        },
    );
    n.register(
        "javax/microedition/lcdui/Image",
        "createImage",
        "([BII)Ljavax/microedition/lcdui/Image;",
        |vm, args| {
            let arr_id = args[0].as_non_null_ref()?;
            let off = args[1].as_int()?.max(0) as usize;
            let len = args[2].as_int()?.max(0) as usize;
            let raw: Vec<u8> = match vm.heap.get_array(arr_id)? {
                ArrayData::Byte(v) => {
                    let start = off.min(v.len());
                    let end = (start + len).min(v.len());
                    v[start..end].iter().map(|&b| b as u8).collect()
                }
                _ => return Err(VmError::TypeMismatch("expected byte[]")),
            };
            let buf = match ImageBuffer::from_encoded_bytes(&raw) {
                Ok(b) => b,
                Err(e) => {
                    vm.stdout.push(format!(
                        "[Image.createImage([BII)] decode error: {e} (len={}, head={:02X?})",
                        raw.len(),
                        &raw[..raw.len().min(8)]
                    ));
                    return Err(VmError::Internal(e));
                }
            };
            let id = vm.heap.alloc_native("javax/microedition/lcdui/Image", buf);
            Ok(Some(Value::Ref(Some(id))))
        },
    );
    n.register(
        "javax/microedition/lcdui/Image",
        "createImage",
        "(Ljava/io/InputStream;)Ljavax/microedition/lcdui/Image;",
        |vm, args| {
            let stream_id = args[0].as_non_null_ref()?;
            let raw = vm
                .heap
                .get_native::<InputStreamPayload>(stream_id)
                .map(|s| s.data[s.pos..].to_vec())
                .ok_or_else(|| VmError::Internal("IOException: invalid image stream".into()))?;
            let buf = match ImageBuffer::from_encoded_bytes(&raw) {
                Ok(b) => b,
                Err(e) => {
                    vm.stdout.push(format!(
                        "[Image.createImage([BII)] decode error: {e} (len={}, head={:02X?})",
                        raw.len(),
                        &raw[..raw.len().min(8)]
                    ));
                    return Err(VmError::Internal(e));
                }
            };
            let id = vm.heap.alloc_native("javax/microedition/lcdui/Image", buf);
            Ok(Some(Value::Ref(Some(id))))
        },
    );
    n.register(
        "javax/microedition/lcdui/Image",
        "createRGBImage",
        "([IIIZ)Ljavax/microedition/lcdui/Image;",
        |vm, args| {
            let arr_id = args[0].as_non_null_ref()?;
            let w = args[1].as_int()?.max(1) as u32;
            let h = args[2].as_int()?.max(1) as u32;
            let alpha = args[3].as_int()? != 0;
            let mut pixels = vec![0u32; (w * h) as usize];
            if let ArrayData::Int(v) = vm.heap.get_array(arr_id)? {
                for (dst, &src) in pixels.iter_mut().zip(v.iter()) {
                    *dst = if alpha { src as u32 } else { (src as u32) | 0xFF00_0000 };
                }
            }
            let id = vm.heap.alloc_native(
                "javax/microedition/lcdui/Image",
                ImageBuffer {
                    width: w,
                    height: h,
                    pixels,
                    mutable: false,
                },
            );
            Ok(Some(Value::Ref(Some(id))))
        },
    );
    n.register("javax/microedition/lcdui/Image", "getWidth", "()I", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let w = vm
            .heap
            .get_native::<ImageBuffer>(this)
            .map(|i| i.width as i32)
            .unwrap_or(0);
        Ok(Some(Value::Int(w)))
    });
    n.register("javax/microedition/lcdui/Image", "getHeight", "()I", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let h = vm
            .heap
            .get_native::<ImageBuffer>(this)
            .map(|i| i.height as i32)
            .unwrap_or(0);
        Ok(Some(Value::Int(h)))
    });
    n.register("javax/microedition/lcdui/Image", "isMutable", "()Z", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let m = vm
            .heap
            .get_native::<ImageBuffer>(this)
            .map(|i| i.mutable)
            .unwrap_or(false);
        Ok(Some(Value::Int(i32::from(m))))
    });
    n.register(
        "javax/microedition/lcdui/Image",
        "getGraphics",
        "()Ljavax/microedition/lcdui/Graphics;",
        |vm, args| {
            let img_id = args[0].as_non_null_ref()?;
            let (w, h) = vm
                .heap
                .get_native::<ImageBuffer>(img_id)
                .map(|i| (i.width, i.height))
                .unwrap_or((1, 1));
            let g_id = vm.heap.alloc_native(
                "javax/microedition/lcdui/Graphics",
                GraphicsContext::new(GraphicsTarget::Image(img_id), w, h),
            );
            Ok(Some(Value::Ref(Some(g_id))))
        },
    );
    n.register(
        "javax/microedition/lcdui/Image",
        "getRGB",
        "([IIIIIII)V",
        |vm, args| {
            let img_id = args[0].as_non_null_ref()?;
            let dst_arr = args[1].as_non_null_ref()?;
            let offset = args[2].as_int()?;
            let scanlength = args[3].as_int()?;
            let x = args[4].as_int()?;
            let y = args[5].as_int()?;
            let w = args[6].as_int()?;
            let h = args[7].as_int()?;
            let img = vm
                .heap
                .get_native::<ImageBuffer>(img_id)
                .cloned()
                .ok_or_else(|| VmError::Internal("invalid Image".into()))?;
            if let ArrayData::Int(dst) = vm.heap.get_array_mut(dst_arr)? {
                for row in 0..h {
                    for col in 0..w {
                        let sx = x + col;
                        let sy = y + row;
                        let di = offset + row * scanlength + col;
                        if sx >= 0
                            && sy >= 0
                            && (sx as u32) < img.width
                            && (sy as u32) < img.height
                            && di >= 0
                            && (di as usize) < dst.len()
                        {
                            dst[di as usize] =
                                img.pixels[(sy as u32 * img.width + sx as u32) as usize] as i32;
                        }
                    }
                }
            }
            Ok(None)
        },
    );

    // --- Graphics ---
    n.register("javax/microedition/lcdui/Graphics", "setColor", "(I)V", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let rgb = (args[1].as_int()? as u32) & 0x00FF_FFFF;
        if let Some(g) = vm.heap.get_native_mut::<GraphicsContext>(this) {
            g.color = 0xFF00_0000 | rgb;
        }
        Ok(None)
    });
    n.register("javax/microedition/lcdui/Graphics", "setColor", "(III)V", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let r = (args[1].as_int()? & 0xFF) as u32;
        let g_c = (args[2].as_int()? & 0xFF) as u32;
        let b = (args[3].as_int()? & 0xFF) as u32;
        if let Some(g) = vm.heap.get_native_mut::<GraphicsContext>(this) {
            g.color = 0xFF00_0000 | (r << 16) | (g_c << 8) | b;
        }
        Ok(None)
    });
    n.register("javax/microedition/lcdui/Graphics", "getColor", "()I", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let c = vm
            .heap
            .get_native::<GraphicsContext>(this)
            .map(|g| (g.color & 0x00FF_FFFF) as i32)
            .unwrap_or(0);
        Ok(Some(Value::Int(c)))
    });
    n.register("javax/microedition/lcdui/Graphics", "translate", "(II)V", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let dx = args[1].as_int()?;
        let dy = args[2].as_int()?;
        if let Some(g) = vm.heap.get_native_mut::<GraphicsContext>(this) {
            g.translate_x += dx;
            g.translate_y += dy;
        }
        Ok(None)
    });
    n.register("javax/microedition/lcdui/Graphics", "getTranslateX", "()I", |vm, args| {
        let v = vm.heap.get_native::<GraphicsContext>(args[0].as_non_null_ref()?).map(|g| g.translate_x).unwrap_or(0);
        Ok(Some(Value::Int(v)))
    });
    n.register("javax/microedition/lcdui/Graphics", "getTranslateY", "()I", |vm, args| {
        let v = vm.heap.get_native::<GraphicsContext>(args[0].as_non_null_ref()?).map(|g| g.translate_y).unwrap_or(0);
        Ok(Some(Value::Int(v)))
    });
    n.register("javax/microedition/lcdui/Graphics", "setClip", "(IIII)V", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let (x, y, w, h) = (args[1].as_int()?, args[2].as_int()?, args[3].as_int()?, args[4].as_int()?);
        if let Some(g) = vm.heap.get_native_mut::<GraphicsContext>(this) {
            g.set_clip(x, y, w, h);
        }
        Ok(None)
    });
    n.register("javax/microedition/lcdui/Graphics", "clipRect", "(IIII)V", |vm, args| {
        let this = args[0].as_non_null_ref()?;
        let (x, y, w, h) = (args[1].as_int()?, args[2].as_int()?, args[3].as_int()?, args[4].as_int()?);
        if let Some(g) = vm.heap.get_native_mut::<GraphicsContext>(this) {
            g.clip_rect(x, y, w, h);
        }
        Ok(None)
    });
    n.register("javax/microedition/lcdui/Graphics", "getClipX", "()I", |vm, args| {
        let v = vm.heap.get_native::<GraphicsContext>(args[0].as_non_null_ref()?).map(|g| g.clip_x - g.translate_x).unwrap_or(0);
        Ok(Some(Value::Int(v)))
    });
    n.register("javax/microedition/lcdui/Graphics", "getClipY", "()I", |vm, args| {
        let v = vm.heap.get_native::<GraphicsContext>(args[0].as_non_null_ref()?).map(|g| g.clip_y - g.translate_y).unwrap_or(0);
        Ok(Some(Value::Int(v)))
    });
    n.register("javax/microedition/lcdui/Graphics", "getClipWidth", "()I", |vm, args| {
        let v = vm.heap.get_native::<GraphicsContext>(args[0].as_non_null_ref()?).map(|g| g.clip_w).unwrap_or(0);
        Ok(Some(Value::Int(v)))
    });
    n.register("javax/microedition/lcdui/Graphics", "getClipHeight", "()I", |vm, args| {
        let v = vm.heap.get_native::<GraphicsContext>(args[0].as_non_null_ref()?).map(|g| g.clip_h).unwrap_or(0);
        Ok(Some(Value::Int(v)))
    });
    n.register(
        "javax/microedition/lcdui/Graphics",
        "setFont",
        "(Ljavax/microedition/lcdui/Font;)V",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let f = args[1].as_ref()?;
            if let Some(g) = vm.heap.get_native_mut::<GraphicsContext>(this) {
                g.font_id = f;
            }
            Ok(None)
        },
    );
    n.register(
        "javax/microedition/lcdui/Graphics",
        "getFont",
        "()Ljavax/microedition/lcdui/Font;",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let existing = vm.heap.get_native::<GraphicsContext>(this).and_then(|g| g.font_id);
            let f = existing.unwrap_or_else(|| vm.heap.alloc_instance("javax/microedition/lcdui/Font"));
            Ok(Some(Value::Ref(Some(f))))
        },
    );
    n.register("javax/microedition/lcdui/Graphics", "fillRect", "(IIII)V", |vm, args| {
        let (x, y, w, h) = (args[1].as_int()?, args[2].as_int()?, args[3].as_int()?, args[4].as_int()?);
        with_graphics_surface(vm, args[0].as_non_null_ref()?, |g, s| s.fill_rect(g, x, y, w, h))?;
        Ok(None)
    });
    n.register("javax/microedition/lcdui/Graphics", "drawRect", "(IIII)V", |vm, args| {
        let (x, y, w, h) = (args[1].as_int()?, args[2].as_int()?, args[3].as_int()?, args[4].as_int()?);
        with_graphics_surface(vm, args[0].as_non_null_ref()?, |g, s| s.draw_rect(g, x, y, w, h))?;
        Ok(None)
    });
    n.register("javax/microedition/lcdui/Graphics", "fillRoundRect", "(IIIIII)V", |vm, args| {
        let (x, y, w, h) = (args[1].as_int()?, args[2].as_int()?, args[3].as_int()?, args[4].as_int()?);
        with_graphics_surface(vm, args[0].as_non_null_ref()?, |g, s| s.fill_rect(g, x, y, w, h))?;
        Ok(None)
    });
    n.register("javax/microedition/lcdui/Graphics", "drawRoundRect", "(IIIIII)V", |vm, args| {
        let (x, y, w, h) = (args[1].as_int()?, args[2].as_int()?, args[3].as_int()?, args[4].as_int()?);
        with_graphics_surface(vm, args[0].as_non_null_ref()?, |g, s| s.draw_rect(g, x, y, w, h))?;
        Ok(None)
    });
    n.register("javax/microedition/lcdui/Graphics", "drawLine", "(IIII)V", |vm, args| {
        let (x1, y1, x2, y2) = (args[1].as_int()?, args[2].as_int()?, args[3].as_int()?, args[4].as_int()?);
        with_graphics_surface(vm, args[0].as_non_null_ref()?, |g, s| s.draw_line(g, x1, y1, x2, y2))?;
        Ok(None)
    });
    n.register("javax/microedition/lcdui/Graphics", "fillTriangle", "(IIIIII)V", |vm, args| {
        let (x1, y1, x2, y2, x3, y3) = (
            args[1].as_int()?, args[2].as_int()?, args[3].as_int()?,
            args[4].as_int()?, args[5].as_int()?, args[6].as_int()?,
        );
        with_graphics_surface(vm, args[0].as_non_null_ref()?, |g, s| {
            s.fill_triangle(g, x1, y1, x2, y2, x3, y3)
        })?;
        Ok(None)
    });
    n.register(
        "javax/microedition/lcdui/Graphics",
        "drawImage",
        "(Ljavax/microedition/lcdui/Image;III)V",
        |vm, args| {
            let g_id = args[0].as_non_null_ref()?;
            let Some(img_id) = args[1].as_ref()? else {
                return Ok(None);
            };
            let (x, y, anchor) = (args[2].as_int()?, args[3].as_int()?, args[4].as_int()?);
            let Some(img) = vm.heap.get_native::<ImageBuffer>(img_id).cloned() else {
                return Ok(None);
            };
            let (w, h) = (img.width as i32, img.height as i32);
            with_graphics_surface(vm, g_id, |g, s| {
                s.draw_region(g, &img, 0, 0, w, h, TRANS_NONE, x, y, anchor);
            })?;
            Ok(None)
        },
    );
    n.register(
        "javax/microedition/lcdui/Graphics",
        "drawRegion",
        "(Ljavax/microedition/lcdui/Image;IIIIIIII)V",
        |vm, args| {
            let g_id = args[0].as_non_null_ref()?;
            let Some(img_id) = args[1].as_ref()? else {
                return Ok(None);
            };
            let (xs, ys, w, h, tr, xd, yd, anchor) = (
                args[2].as_int()?, args[3].as_int()?, args[4].as_int()?, args[5].as_int()?,
                args[6].as_int()?, args[7].as_int()?, args[8].as_int()?, args[9].as_int()?,
            );
            let Some(img) = vm.heap.get_native::<ImageBuffer>(img_id).cloned() else {
                return Ok(None);
            };
            with_graphics_surface(vm, g_id, |g, s| {
                s.draw_region(g, &img, xs, ys, w, h, tr, xd, yd, anchor);
            })?;
            Ok(None)
        },
    );
    n.register(
        "javax/microedition/lcdui/Graphics",
        "drawRGB",
        "([IIIIIIIZ)V",
        |vm, args| {
            let g_id = args[0].as_non_null_ref()?;
            let arr_id = args[1].as_non_null_ref()?;
            let (off, scan, x, y, w, h, alpha) = (
                args[2].as_int()?, args[3].as_int()?, args[4].as_int()?,
                args[5].as_int()?, args[6].as_int()?, args[7].as_int()?,
                args[8].as_int()? != 0,
            );
            let rgb = match vm.heap.get_array(arr_id)? {
                ArrayData::Int(v) => v.clone(),
                _ => return Err(VmError::TypeMismatch("expected int[]")),
            };
            with_graphics_surface(vm, g_id, |g, s| {
                s.draw_rgb(g, &rgb, off, scan, x, y, w, h, alpha);
            })?;
            Ok(None)
        },
    );
    n.register(
        "javax/microedition/lcdui/Graphics",
        "drawString",
        "(Ljava/lang/String;III)V",
        |vm, args| {
            let g_id = args[0].as_non_null_ref()?;
            let text = match args[1].as_ref()? {
                Some(id) => vm.heap.get_string(id)?.to_string(),
                None => return Ok(None),
            };
            let (x, y, anchor) = (args[2].as_int()?, args[3].as_int()?, args[4].as_int()?);
            with_graphics_surface(vm, g_id, |g, s| s.draw_string(g, &text, x, y, anchor))?;
            Ok(None)
        },
    );
    n.register(
        "javax/microedition/lcdui/Graphics",
        "drawSubstring",
        "(Ljava/lang/String;IIIII)V",
        |vm, args| {
            let g_id = args[0].as_non_null_ref()?;
            let full = match args[1].as_ref()? {
                Some(id) => vm.heap.get_string(id)?.to_string(),
                None => return Ok(None),
            };
            let off = args[2].as_int()?.max(0) as usize;
            let len = args[3].as_int()?.max(0) as usize;
            let sub: String = full.chars().skip(off).take(len).collect();
            let (x, y, anchor) = (args[4].as_int()?, args[5].as_int()?, args[6].as_int()?);
            with_graphics_surface(vm, g_id, |g, s| s.draw_string(g, &sub, x, y, anchor))?;
            Ok(None)
        },
    );
    n.register(
        "javax/microedition/lcdui/Graphics",
        "drawChar",
        "(CIII)V",
        |vm, args| {
            let g_id = args[0].as_non_null_ref()?;
            let ch = char::from_u32(args[1].as_int()? as u32).unwrap_or('?');
            let (x, y, anchor) = (args[2].as_int()?, args[3].as_int()?, args[4].as_int()?);
            let s_text = ch.to_string();
            with_graphics_surface(vm, g_id, |g, s| s.draw_string(g, &s_text, x, y, anchor))?;
            Ok(None)
        },
    );

    // --- Nokia UI (DirectUtils / DirectGraphics) ---
    n.register(
        "com/nokia/mid/ui/DirectUtils",
        "getDirectGraphics",
        "(Ljavax/microedition/lcdui/Graphics;)Lcom/nokia/mid/ui/DirectGraphics;",
        |_vm, args| Ok(Some(args[0])),
    );
    n.register(
        "com/nokia/mid/ui/DirectUtils",
        "createImage",
        "(III)Ljavax/microedition/lcdui/Image;",
        |vm, args| {
            let w = args[0].as_int()?.max(1) as u32;
            let h = args[1].as_int()?.max(1) as u32;
            let argb = args[2].as_int()? as u32;
            let id = vm.heap.alloc_native(
                "javax/microedition/lcdui/Image",
                ImageBuffer::new(w, h, argb, true),
            );
            Ok(Some(Value::Ref(Some(id))))
        },
    );
    n.register(
        "com/nokia/mid/ui/DirectUtils",
        "createImage",
        "([BII)Ljavax/microedition/lcdui/Image;",
        |vm, args| {
            let arr_id = args[0].as_non_null_ref()?;
            let off = args[1].as_int()?.max(0) as usize;
            let len = args[2].as_int()?.max(0) as usize;
            let raw: Vec<u8> = match vm.heap.get_array(arr_id)? {
                ArrayData::Byte(v) => {
                    let start = off.min(v.len());
                    let end = (start + len).min(v.len());
                    v[start..end].iter().map(|&b| b as u8).collect()
                }
                _ => return Err(VmError::TypeMismatch("expected byte[]")),
            };
            let buf = match ImageBuffer::from_encoded_bytes(&raw) {
                Ok(b) => b,
                Err(e) => {
                    vm.stdout.push(format!(
                        "[Image.createImage([BII)] decode error: {e} (len={}, head={:02X?})",
                        raw.len(),
                        &raw[..raw.len().min(8)]
                    ));
                    return Err(VmError::Internal(e));
                }
            };
            let id = vm.heap.alloc_native("javax/microedition/lcdui/Image", buf);
            Ok(Some(Value::Ref(Some(id))))
        },
    );
    n.register(
        "com/nokia/mid/ui/DirectGraphics",
        "setARGBColor",
        "(I)V",
        |vm, args| {
            let this = args[0].as_non_null_ref()?;
            let argb = args[1].as_int()? as u32;
            if let Some(g) = vm.heap.get_native_mut::<GraphicsContext>(this) {
                g.color = argb;
            }
            Ok(None)
        },
    );
    n.register(
        "com/nokia/mid/ui/DirectGraphics",
        "drawImage",
        "(Ljavax/microedition/lcdui/Image;IIII)V",
        |vm, args| {
            let g_id = args[0].as_non_null_ref()?;
            let Some(img_id) = args[1].as_ref()? else {
                return Ok(None);
            };
            let (x, y, anchor, manip) = (
                args[2].as_int()?, args[3].as_int()?, args[4].as_int()?, args[5].as_int()?,
            );
            let tr = nokia_manip_to_midp_transform(manip);
            let Some(img) = vm.heap.get_native::<ImageBuffer>(img_id).cloned() else {
                return Ok(None);
            };
            let (w, h) = (img.width as i32, img.height as i32);
            with_graphics_surface(vm, g_id, |g, s| {
                s.draw_region(g, &img, 0, 0, w, h, tr, x, y, anchor);
            })?;
            Ok(None)
        },
    );

    // Media (JSR-135) is registered by `crate::audio::register_media`.
}

fn nokia_manip_to_midp_transform(manip: i32) -> i32 {
    use crate::graphics::*;
    let flip_h = (manip & 0x2000) != 0;
    let flip_v = (manip & 0x4000) != 0;
    let rot = manip & 0x0FFF;
    match (flip_h, flip_v, rot) {
        (false, false, 0) => TRANS_NONE,
        (true, false, 0) => TRANS_MIRROR,
        (false, true, 0) => TRANS_MIRROR_ROT180,
        (true, true, 0) | (false, false, 180) => TRANS_ROT180,
        (false, false, 90) => TRANS_ROT270,
        (false, false, 270) => TRANS_ROT90,
        (true, false, 90) => TRANS_MIRROR_ROT270,
        (true, false, 270) => TRANS_MIRROR_ROT90,
        _ => TRANS_NONE,
    }
}
