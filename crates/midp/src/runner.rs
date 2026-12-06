use std::path::{Path, PathBuf};
use superj2me_classfile::jar::JarArchive;
use superj2me_cldc::register_cldc;
use superj2me_vm::Vm;
use superj2me_vm::value::{ObjectId, Value};
use crate::graphics::{GraphicsContext, GraphicsTarget};
use crate::register_midp;
use crate::state::MidpState;

#[derive(Debug, Clone)]
pub struct TextBoxCommand {
    pub id: ObjectId,
    pub label: String,
    pub cmd_type: i32,
}

#[derive(Debug, Clone)]
pub struct ActiveTextBox {
    pub id: ObjectId,
    pub title: String,
    pub text: String,
    pub max_size: usize,
    pub is_password: bool,
    pub commands: Vec<TextBoxCommand>,
}

#[derive(Debug, Clone)]
pub struct VmStats {
    pub midlet_name: String,
    pub main_class: String,
    pub heap_objects: usize,
    pub alive_threads: usize,
    pub destroyed: bool,
}

pub struct MidletRunner {
    pub vm: Vm,
    pub midlet_name: String,
    pub main_class: String,
    pub last_error: Option<String>,
    pub paused: bool,
}

impl MidletRunner {
    pub fn from_jar_path(
        jar_path: impl AsRef<Path>,
        width: u32,
        height: u32,
        rms_root: PathBuf,
    ) -> Result<Self, String> {
        let jar = JarArchive::open(jar_path)?;
        Self::from_jar(jar, width, height, rms_root)
    }

    pub fn from_jar(
        jar: JarArchive,
        width: u32,
        height: u32,
        rms_root: PathBuf,
    ) -> Result<Self, String> {
        let midlets = jar.manifest.midlets();
        let (midlet_name, main_class) = if let Some(first) = midlets.first() {
            (first.name.clone(), first.class_name.clone())
        } else {
            return Err("MANIFEST.MF does not contain a MIDlet-1 entry".into());
        };

        let safe_folder: String = midlet_name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        let rms_dir = rms_root.join(safe_folder);

        let mut vm = Vm::new();
        vm.set_host_data(MidpState::new(width, height, rms_dir));
        register_cldc(&mut vm);
        register_midp(&mut vm);
        vm.load_jar(jar);

        // Instantiate MIDlet and call `<init>()V` + `startApp()V`
        vm.ensure_initialized(&main_class)
            .map_err(|e| format!("failed to initialize {main_class}: {e}"))?;
        let midlet_id = vm.heap.alloc_instance(&main_class);
        vm.pinned_roots.push(midlet_id);
        if let Some(s) = vm.host_data_mut::<MidpState>() {
            s.current_midlet = Some(midlet_id);
        }

        let mut last_error = None;
        if let Err(e) = vm.invoke_instance(midlet_id, "<init>", "()V", &[], 10_000_000) {
            last_error = Some(format!("<init> error: {e}"));
        }
        if last_error.is_none() {
            if let Err(e) = vm.invoke_instance(midlet_id, "startApp", "()V", &[], 10_000_000) {
                last_error = Some(format!("startApp error: {e}"));
            }
        }

        Ok(Self {
            vm,
            midlet_name,
            main_class,
            last_error,
            paused: false,
        })
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if let Some(s) = self.vm.host_data_mut::<MidpState>() {
            s.resize(width, height);
        }
        let disp = self
            .vm
            .host_data::<MidpState>()
            .and_then(|s| s.current_displayable);
        if let Some(d_id) = disp {
            let _ = self.vm.invoke_instance(
                d_id,
                "sizeChanged",
                "(II)V",
                &[Value::Int(width as i32), Value::Int(height as i32)],
                50_000,
            );
        }
    }

    /// Run one frame (~16ms): advance green threads, and call `Canvas.paint(Graphics)` if requested.
    pub fn tick_frame(&mut self) {
        self.tick_frame_scaled(1);
    }

    pub fn tick_frame_scaled(&mut self, speed_multiplier: usize) {
        if self.paused || self.last_error.is_some() {
            return;
        }
        let budget = 100_000 * speed_multiplier.clamp(1, 5);
        if let Err(e) = self.vm.step_scheduler(budget) {
            self.last_error = Some(format!("VM error: {e}"));
            return;
        }

        let (need_repaint, disp, w, h) = match self.vm.host_data::<MidpState>() {
            Some(s) => (s.repaint_requested, s.current_displayable, s.width, s.height),
            None => return,
        };

        if need_repaint {
            if let Some(s) = self.vm.host_data_mut::<MidpState>() {
                s.repaint_requested = false;
            }
            if let Some(d_id) = disp {
                let g_id = self.vm.heap.alloc_native(
                    "javax/microedition/lcdui/Graphics",
                    GraphicsContext::new(GraphicsTarget::Screen, w, h),
                );
                if let Err(e) = self.vm.invoke_instance(
                    d_id,
                    "paint",
                    "(Ljavax/microedition/lcdui/Graphics;)V",
                    &[Value::Ref(Some(g_id))],
                    2_000_000,
                ) {
                    self.last_error = Some(format!("paint error: {e}"));
                }
            }
        }
    }

    pub fn key_pressed(&mut self, key_code: i32) {
        if let Some(s) = self.vm.host_data_mut::<MidpState>() {
            s.key_states |= key_code_to_game_bit(key_code);
            s.repaint_requested = true;
        }
        if let Some(d_id) = self
            .vm
            .host_data::<MidpState>()
            .and_then(|s| s.current_displayable)
        {
            if let Err(e) = self.vm.invoke_instance(
                d_id,
                "keyPressed",
                "(I)V",
                &[Value::Int(key_code)],
                100_000,
            ) {
                self.last_error = Some(format!("keyPressed error: {e}"));
            }
        }
    }

    pub fn key_released(&mut self, key_code: i32) {
        if let Some(s) = self.vm.host_data_mut::<MidpState>() {
            s.key_states &= !key_code_to_game_bit(key_code);
            s.repaint_requested = true;
        }
        if let Some(d_id) = self
            .vm
            .host_data::<MidpState>()
            .and_then(|s| s.current_displayable)
        {
            let _ = self.vm.invoke_instance(
                d_id,
                "keyReleased",
                "(I)V",
                &[Value::Int(key_code)],
                100_000,
            );
        }
    }

    pub fn pointer_pressed(&mut self, x: i32, y: i32) {
        if let Some(d_id) = self
            .vm
            .host_data::<MidpState>()
            .and_then(|s| s.current_displayable)
        {
            let _ = self.vm.invoke_instance(
                d_id,
                "pointerPressed",
                "(II)V",
                &[Value::Int(x), Value::Int(y)],
                100_000,
            );
        }
    }

    pub fn pointer_dragged(&mut self, x: i32, y: i32) {
        if let Some(d_id) = self
            .vm
            .host_data::<MidpState>()
            .and_then(|s| s.current_displayable)
        {
            let _ = self.vm.invoke_instance(
                d_id,
                "pointerDragged",
                "(II)V",
                &[Value::Int(x), Value::Int(y)],
                100_000,
            );
        }
    }

    pub fn pointer_released(&mut self, x: i32, y: i32) {
        if let Some(d_id) = self
            .vm
            .host_data::<MidpState>()
            .and_then(|s| s.current_displayable)
        {
            let _ = self.vm.invoke_instance(
                d_id,
                "pointerReleased",
                "(II)V",
                &[Value::Int(x), Value::Int(y)],
                100_000,
            );
        }
    }

    pub fn screen_size(&self) -> (u32, u32) {
        self.vm
            .host_data::<MidpState>()
            .map(|s| (s.width, s.height))
            .unwrap_or((240, 320))
    }

    pub fn framebuffer_rgba(&self) -> Vec<u8> {
        self.vm
            .host_data::<MidpState>()
            .map(MidpState::to_rgba_bytes)
            .unwrap_or_default()
    }

    pub fn active_textbox(&self) -> Option<ActiveTextBox> {
        let state = self.vm.host_data::<MidpState>()?;
        let d_id = state.current_displayable?;
        let inst = self.vm.heap.get_instance(d_id).ok()?;
        if inst.class_name != "javax/microedition/lcdui/TextBox" {
            return None;
        }

        let read_str_field = |field: &str| -> String {
            inst.fields
                .get(field)
                .and_then(|v| v.as_ref().ok().flatten())
                .and_then(|id| self.vm.heap.get_string(id).ok())
                .unwrap_or("")
                .to_string()
        };

        let title = read_str_field("title");
        let text = read_str_field("text");
        let max_size = inst
            .fields
            .get("maxSize")
            .and_then(|v| v.as_int().ok())
            .unwrap_or(256)
            .max(1) as usize;
        let constraints = inst
            .fields
            .get("constraints")
            .and_then(|v| v.as_int().ok())
            .unwrap_or(0);
        // javax.microedition.lcdui.TextField.PASSWORD == 0x10000
        let is_password = (constraints & 0x10000) != 0;

        let mut commands = Vec::new();
        if let Some(cmd_ids) = state.displayable_commands.get(&d_id) {
            for &cid in cmd_ids {
                if let Ok(cinst) = self.vm.heap.get_instance(cid) {
                    let label = cinst
                        .fields
                        .get("label")
                        .and_then(|v| v.as_ref().ok().flatten())
                        .and_then(|id| self.vm.heap.get_string(id).ok())
                        .unwrap_or("OK")
                        .to_string();
                    let cmd_type = cinst
                        .fields
                        .get("type")
                        .and_then(|v| v.as_int().ok())
                        .unwrap_or(4); // Command.OK
                    commands.push(TextBoxCommand {
                        id: cid,
                        label,
                        cmd_type,
                    });
                }
            }
        }

        Some(ActiveTextBox {
            id: d_id,
            title,
            text,
            max_size,
            is_password,
            commands,
        })
    }

    pub fn submit_textbox_command(
        &mut self,
        textbox_id: ObjectId,
        new_text: &str,
        cmd_id: Option<ObjectId>,
    ) {
        let str_id = self.vm.heap.alloc_string(new_text);
        if let Ok(inst) = self.vm.heap.get_instance_mut(textbox_id) {
            inst.fields.insert("text".into(), Value::Ref(Some(str_id)));
        }

        if let Some(cid) = cmd_id {
            let listener = self
                .vm
                .heap
                .get_instance(textbox_id)
                .ok()
                .and_then(|inst| inst.fields.get("commandListener").copied())
                .and_then(|v| v.as_ref().ok().flatten());
            if let Some(listener_id) = listener {
                if let Err(e) = self.vm.invoke_instance(
                    listener_id,
                    "commandAction",
                    "(Ljavax/microedition/lcdui/Command;Ljavax/microedition/lcdui/Displayable;)V",
                    &[Value::Ref(Some(cid)), Value::Ref(Some(textbox_id))],
                    500_000,
                ) {
                    self.last_error = Some(format!("commandAction error: {e}"));
                }
            }
        }
    }

    pub fn set_muted(&mut self, muted: bool) {
        if let Some(s) = self.vm.host_data_mut::<MidpState>() {
            s.audio.set_muted(muted);
        }
    }

    pub fn stats(&self) -> VmStats {
        let alive_threads = self
            .vm
            .threads
            .iter()
            .filter(|t| t.is_alive() && !t.frames.is_empty())
            .count();
        let destroyed = self
            .vm
            .host_data::<MidpState>()
            .map(|s| s.midlet_destroyed)
            .unwrap_or(false);
        VmStats {
            midlet_name: self.midlet_name.clone(),
            main_class: self.main_class.clone(),
            heap_objects: self.vm.heap.object_count(),
            alive_threads,
            destroyed,
        }
    }
}

fn key_code_to_game_bit(key: i32) -> i32 {
    match key {
        -1 | 50 => 1 << 1, // UP_PRESSED
        -2 | 56 => 1 << 6, // DOWN_PRESSED
        -3 | 52 => 1 << 2, // LEFT_PRESSED
        -4 | 54 => 1 << 5, // RIGHT_PRESSED
        -5 | 53 => 1 << 8, // FIRE_PRESSED
        55 => 1 << 9,      // GAME_A_PRESSED
        57 => 1 << 10,     // GAME_B_PRESSED
        42 => 1 << 11,     // GAME_C_PRESSED
        35 => 1 << 12,     // GAME_D_PRESSED
        _ => 0,
    }
}
