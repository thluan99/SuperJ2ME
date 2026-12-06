#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod i18n;
mod worker;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Instant;

use config::{AppConfig, Language};
use eframe::egui;
use superj2me_midp::runner::ActiveTextBox;
use superj2me_vm::value::ObjectId;
use worker::{SharedView, VmWorker, WorkerCmd};

const RESOLUTIONS: &[(u32, u32, &str)] = &[
    (128, 160, "128×160 (S40v1)"),
    (176, 208, "176×208 (S60v2)"),
    (240, 320, "240×320 (S40v3)"),
    (320, 240, "320×240 (E71)"),
    (400, 240, "400×240 (WQVGA)"),
    (480, 320, "480×320 (HVGA)"),
    (640, 360, "640×360 (16:9)"),
    (360, 640, "360×640 (S60v5)"),
];

const BINDABLE_KEYS: &[(egui::Key, &str)] = &[
    (egui::Key::Num0, "Num0"),
    (egui::Key::Num1, "Num1"),
    (egui::Key::Num2, "Num2"),
    (egui::Key::Num3, "Num3"),
    (egui::Key::Num4, "Num4"),
    (egui::Key::Num5, "Num5"),
    (egui::Key::Num6, "Num6"),
    (egui::Key::Num7, "Num7"),
    (egui::Key::Num8, "Num8"),
    (egui::Key::Num9, "Num9"),
    (egui::Key::A, "A"),
    (egui::Key::B, "B"),
    (egui::Key::C, "C"),
    (egui::Key::D, "D"),
    (egui::Key::E, "E"),
    (egui::Key::F, "F"),
    (egui::Key::G, "G"),
    (egui::Key::H, "H"),
    (egui::Key::I, "I"),
    (egui::Key::J, "J"),
    (egui::Key::K, "K"),
    (egui::Key::L, "L"),
    (egui::Key::M, "M"),
    (egui::Key::N, "N"),
    (egui::Key::O, "O"),
    (egui::Key::P, "P"),
    (egui::Key::Q, "Q"),
    (egui::Key::R, "R"),
    (egui::Key::S, "S"),
    (egui::Key::T, "T"),
    (egui::Key::U, "U"),
    (egui::Key::V, "V"),
    (egui::Key::W, "W"),
    (egui::Key::X, "X"),
    (egui::Key::Y, "Y"),
    (egui::Key::Z, "Z"),
    (egui::Key::F1, "F1"),
    (egui::Key::F2, "F2"),
    (egui::Key::F3, "F3"),
    (egui::Key::F4, "F4"),
    (egui::Key::F5, "F5"),
    (egui::Key::F6, "F6"),
    (egui::Key::F7, "F7"),
    (egui::Key::F8, "F8"),
    (egui::Key::F9, "F9"),
    (egui::Key::F10, "F10"),
    (egui::Key::F11, "F11"),
    (egui::Key::F12, "F12"),
    (egui::Key::Space, "Space"),
    (egui::Key::Enter, "Enter"),
    (egui::Key::Tab, "Tab"),
    (egui::Key::Backspace, "Backspace"),
    (egui::Key::ArrowUp, "ArrowUp"),
    (egui::Key::ArrowDown, "ArrowDown"),
    (egui::Key::ArrowLeft, "ArrowLeft"),
    (egui::Key::ArrowRight, "ArrowRight"),
    (egui::Key::Minus, "Minus"),
    (egui::Key::Equals, "Equals"),
    (egui::Key::OpenBracket, "OpenBracket"),
    (egui::Key::CloseBracket, "CloseBracket"),
    (egui::Key::Semicolon, "Semicolon"),
    (egui::Key::Quote, "Quote"),
    (egui::Key::Comma, "Comma"),
    (egui::Key::Period, "Period"),
    (egui::Key::Slash, "Slash"),
    (egui::Key::Backslash, "Backslash"),
    (egui::Key::Backtick, "Backtick"),
];

#[derive(Clone, Copy)]
struct TouchPoint {
    key: Option<egui::Key>,
    nx: f32,
    ny: f32,
}

const J2ME_SLOTS: &[(i32, &str, &str)] = &[
    (-1, "Lên (Up)", "Up"),
    (-2, "Xuống (Down)", "Down"),
    (-3, "Trái (Left)", "Left"),
    (-4, "Phải (Right)", "Right"),
    (-5, "Giữa / OK (Fire)", "OK / Fire"),
    (-6, "Soft Left (Trái)", "Soft Left"),
    (-7, "Soft Right (Phải)", "Soft Right"),
    (-8, "Xóa / Quay lại (Clear)", "Clear / Back"),
    (49, "Phím 1", "Key 1"),
    (50, "Phím 2", "Key 2"),
    (51, "Phím 3", "Key 3"),
    (52, "Phím 4", "Key 4"),
    (53, "Phím 5", "Key 5"),
    (54, "Phím 6", "Key 6"),
    (55, "Phím 7", "Key 7"),
    (56, "Phím 8", "Key 8"),
    (57, "Phím 9", "Key 9"),
    (42, "Phím *", "Key *"),
    (48, "Phím 0", "Key 0"),
    (35, "Phím #", "Key #"),
];

fn key_to_name(key: egui::Key) -> &'static str {
    BINDABLE_KEYS
        .iter()
        .find(|&&(k, _)| k == key)
        .map(|&(_, name)| name)
        .unwrap_or("Unknown")
}

fn name_to_key(name: &str) -> Option<egui::Key> {
    BINDABLE_KEYS
        .iter()
        .find(|&&(_, n)| n.eq_ignore_ascii_case(name))
        .map(|&(k, _)| k)
}

fn key_short_label(key: egui::Key) -> &'static str {
    match key {
        egui::Key::Num0 => "0",
        egui::Key::Num1 => "1",
        egui::Key::Num2 => "2",
        egui::Key::Num3 => "3",
        egui::Key::Num4 => "4",
        egui::Key::Num5 => "5",
        egui::Key::Num6 => "6",
        egui::Key::Num7 => "7",
        egui::Key::Num8 => "8",
        egui::Key::Num9 => "9",
        egui::Key::ArrowUp => "↑",
        egui::Key::ArrowDown => "↓",
        egui::Key::ArrowLeft => "←",
        egui::Key::ArrowRight => "→",
        egui::Key::Space => "SPC",
        egui::Key::Enter => "ENT",
        egui::Key::Backspace => "BS",
        egui::Key::Tab => "TAB",
        egui::Key::Minus => "-",
        egui::Key::Equals => "=",
        egui::Key::OpenBracket => "[",
        egui::Key::CloseBracket => "]",
        egui::Key::Semicolon => ";",
        egui::Key::Quote => "'",
        egui::Key::Comma => ",",
        egui::Key::Period => ".",
        egui::Key::Slash => "/",
        egui::Key::Backslash => "\\",
        egui::Key::Backtick => "`",
        _ => key_to_name(key),
    }
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let initial_jar = args.get(1).map(PathBuf::from);

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("SuperJ2ME — Java ME Emulator (Rust)")
            .with_inner_size([780.0, 690.0])
            .with_min_inner_size([460.0, 480.0]),
        ..Default::default()
    };

    eframe::run_native(
        "SuperJ2ME",
        options,
        Box::new(move |cc| {
            configure_fonts(&cc.egui_ctx);
            cc.egui_ctx.set_visuals(egui::Visuals::dark());
            let mut app = SuperJ2meApp::new(cc.egui_ctx.clone());
            if let Some(path) = initial_jar {
                app.open_jar_in_active_tab(path);
            }
            Ok(Box::new(app))
        }),
    )
}

fn configure_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".to_string());
    let font_dir = PathBuf::from(windir).join("Fonts");

    let mut load_font = |key: &str, candidates: &[&str]| -> bool {
        for file in candidates {
            if let Ok(bytes) = std::fs::read(font_dir.join(file)) {
                fonts
                    .font_data
                    .insert(key.to_owned(), egui::FontData::from_owned(bytes).into());
                return true;
            }
        }
        false
    };

    if load_font("win_ui", &["segoeui.ttf", "tahoma.ttf", "arial.ttf"]) {
        if let Some(list) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
            list.insert(0, "win_ui".to_owned());
        }
    }
    if load_font("win_sym", &["seguisym.ttf"]) {
        if let Some(list) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
            let pos = usize::from(list.first().map(String::as_str) == Some("win_ui"));
            list.insert(pos, "win_sym".to_owned());
        }
    }
    if load_font("win_mono", &["consola.ttf", "cour.ttf"]) {
        if let Some(list) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
            list.insert(0, "win_mono".to_owned());
        }
    }

    ctx.set_fonts(fonts);
}

struct TextBoxModalState {
    id: ObjectId,
    buffer: String,
    reveal_password: bool,
    needs_focus: bool,
}

struct GameTab {
    id: u64,
    worker: VmWorker,
    jar_path: Option<PathBuf>,
    paused: bool,
    screen_tex: Option<egui::TextureHandle>,
    last_frame_seq: u64,
    pointer_down: Option<(i32, i32)>,
    textbox_modal: Option<TextBoxModalState>,
}

impl GameTab {
    fn new(id: u64, ctx: egui::Context, speed: usize, muted: bool) -> Self {
        let worker = VmWorker::spawn(ctx);
        worker.send(WorkerCmd::SetSpeed(speed));
        worker.send(WorkerCmd::SetMuted(muted));
        Self {
            id,
            worker,
            jar_path: None,
            paused: false,
            screen_tex: None,
            last_frame_seq: 0,
            pointer_down: None,
            textbox_modal: None,
        }
    }

    fn label(&self) -> String {
        if let Some(p) = &self.jar_path {
            p.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("JAR")
                .to_string()
        } else {
            format!("Tab #{}", self.id)
        }
    }
}

struct SuperJ2meApp {
    ctx: egui::Context,
    tabs: Vec<GameTab>,
    active_tab: usize,
    next_tab_id: u64,
    config_path: PathBuf,
    recent_jars: Vec<PathBuf>,
    res_index: usize,
    use_custom_res: bool,
    custom_width: u32,
    custom_height: u32,
    custom_res_editing: bool,
    speed_multiplier: usize,
    language: Language,
    sound_enabled: bool,
    show_keypad: bool,
    show_debug: bool,
    show_keymap: bool,
    keymap: HashMap<i32, egui::Key>,
    keymap_capture_code: Option<i32>,
    show_touch_overlay: bool,
    editing_touch_map: bool,
    touch_points: Vec<TouchPoint>,
    capturing_touch_idx: Option<usize>,
    dragging_touch_idx: Option<usize>,
    held_soft_keys: HashMap<egui::Key, i32>,
    held_touch_stack: Vec<(egui::Key, i32, i32)>,
    held_virtual_keys: HashSet<i32>,
    last_key_debug: String,
    last_frame_time: Instant,
    fps_smooth: f32,
}

impl SuperJ2meApp {
    fn new(ctx: egui::Context) -> Self {
        let config_path = AppConfig::default_path();
        let cfg = AppConfig::load_from(&config_path);
        let res_index = cfg.res_index.min(RESOLUTIONS.len() - 1);
        let first_tab = GameTab::new(1, ctx.clone(), cfg.speed_multiplier, !cfg.sound_enabled);

        Self {
            ctx,
            tabs: vec![first_tab],
            active_tab: 0,
            next_tab_id: 2,
            config_path,
            recent_jars: cfg.recent_jars,
            res_index,
            use_custom_res: cfg.use_custom_res,
            custom_width: cfg.custom_width,
            custom_height: cfg.custom_height,
            custom_res_editing: false,
            speed_multiplier: cfg.speed_multiplier,
            language: cfg.language,
            sound_enabled: cfg.sound_enabled,
            show_keypad: cfg.show_keypad,
            show_debug: cfg.show_debug,
            show_keymap: false,
            keymap: cfg
                .keymap
                .iter()
                .filter_map(|(name, code)| name_to_key(name).map(|k| (*code, k)))
                .collect(),
            keymap_capture_code: None,
            show_touch_overlay: cfg.show_touch_overlay,
            editing_touch_map: false,
            touch_points: cfg
                .touch_map
                .iter()
                .filter_map(|(name, nx, ny)| {
                    name_to_key(name).map(|k| TouchPoint {
                        key: Some(k),
                        nx: *nx,
                        ny: *ny,
                    })
                })
                .collect(),
            capturing_touch_idx: None,
            dragging_touch_idx: None,
            held_soft_keys: HashMap::new(),
            held_touch_stack: Vec::new(),
            held_virtual_keys: HashSet::new(),
            last_key_debug: String::new(),
            last_frame_time: Instant::now(),
            fps_smooth: 60.0,
        }
    }

    fn current_resolution(&self) -> (u32, u32) {
        if self.use_custom_res {
            (self.custom_width.clamp(64, 1280), self.custom_height.clamp(64, 1280))
        } else {
            let (w, h, _) = RESOLUTIONS[self.res_index];
            (w, h)
        }
    }

    fn apply_resolution_to_active_tab(&mut self) {
        let (w, h) = self.current_resolution();
        self.tabs[self.active_tab]
            .worker
            .send(WorkerCmd::Resize(w, h));
        self.save_config();
    }

    fn save_config(&self) {
        let cfg = AppConfig {
            res_index: self.res_index,
            use_custom_res: self.use_custom_res,
            custom_width: self.custom_width,
            custom_height: self.custom_height,
            speed_multiplier: self.speed_multiplier,
            language: self.language,
            sound_enabled: self.sound_enabled,
            show_keypad: self.show_keypad,
            show_debug: self.show_debug,
            show_touch_overlay: self.show_touch_overlay,
            keymap: J2ME_SLOTS
                .iter()
                .filter_map(|&(code, _, _)| {
                    self.keymap
                        .get(&code)
                        .map(|k| (key_to_name(*k).to_string(), code))
                })
                .collect(),
            touch_map: self
                .touch_points
                .iter()
                .filter_map(|tp| tp.key.map(|k| (key_to_name(k).to_string(), tp.nx, tp.ny)))
                .collect(),
            recent_jars: self.recent_jars.clone(),
        };
        cfg.save_to(&self.config_path);
    }

    fn rms_root() -> PathBuf {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("rms_data")))
            .unwrap_or_else(|| PathBuf::from("rms_data"))
    }

    fn release_all_held_inputs(&mut self) {
        if let Some(tab) = self.tabs.get(self.active_tab) {
            for (_, jkey) in self.held_soft_keys.drain() {
                tab.worker.send(WorkerCmd::KeyReleased(jkey));
            }
            if let Some(&(_, jx, jy)) = self.held_touch_stack.last() {
                tab.worker.send(WorkerCmd::PointerReleased(jx, jy));
            }
            self.held_touch_stack.clear();
            for k in self.held_virtual_keys.drain() {
                tab.worker.send(WorkerCmd::KeyReleased(k));
            }
        } else {
            self.held_soft_keys.clear();
            self.held_touch_stack.clear();
            self.held_virtual_keys.clear();
        }
    }

    fn add_new_tab(&mut self) {
        self.release_all_held_inputs();
        let tab = GameTab::new(
            self.next_tab_id,
            self.ctx.clone(),
            self.speed_multiplier,
            !self.sound_enabled,
        );
        self.next_tab_id += 1;
        self.tabs.push(tab);
        self.active_tab = self.tabs.len() - 1;
    }

    fn close_tab(&mut self, idx: usize) {
        self.release_all_held_inputs();
        if self.tabs.len() <= 1 {
            // Reset single tab back to empty state
            let id = self.next_tab_id;
            self.next_tab_id += 1;
            self.tabs[0] = GameTab::new(id, self.ctx.clone(), self.speed_multiplier, !self.sound_enabled);
            self.active_tab = 0;
            return;
        }
        self.tabs.remove(idx);
        if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        } else if idx < self.active_tab {
            self.active_tab -= 1;
        }
    }

    fn open_jar_in_active_tab(&mut self, path: PathBuf) {
        let (w, h) = self.current_resolution();
        self.release_all_held_inputs();

        let mut cfg = AppConfig {
            res_index: self.res_index,
            use_custom_res: self.use_custom_res,
            custom_width: self.custom_width,
            custom_height: self.custom_height,
            speed_multiplier: self.speed_multiplier,
            language: self.language,
            sound_enabled: self.sound_enabled,
            show_keypad: self.show_keypad,
            show_debug: self.show_debug,
            show_touch_overlay: self.show_touch_overlay,
            keymap: J2ME_SLOTS
                .iter()
                .filter_map(|&(code, _, _)| {
                    self.keymap
                        .get(&code)
                        .map(|k| (key_to_name(*k).to_string(), code))
                })
                .collect(),
            touch_map: self
                .touch_points
                .iter()
                .filter_map(|tp| tp.key.map(|k| (key_to_name(k).to_string(), tp.nx, tp.ny)))
                .collect(),
            recent_jars: std::mem::take(&mut self.recent_jars),
        };
        cfg.push_recent_jar(&path);
        self.recent_jars = cfg.recent_jars;
        self.save_config();

        let tab = &mut self.tabs[self.active_tab];
        tab.jar_path = Some(path.clone());
        tab.paused = false;
        tab.screen_tex = None;
        tab.last_frame_seq = 0;
        tab.pointer_down = None;
        tab.textbox_modal = None;

        tab.worker.send(WorkerCmd::OpenJar {
            path,
            width: w,
            height: h,
            rms_root: Self::rms_root(),
        });
        tab.worker.send(WorkerCmd::SetSpeed(self.speed_multiplier));
        tab.worker.send(WorkerCmd::SetMuted(!self.sound_enabled));
    }

    fn handle_physical_keyboard(&mut self, ctx: &egui::Context, game_w: u32, game_h: u32) {
        let tab = &self.tabs[self.active_tab];

        if !ctx.input(|i| i.focused) {
            for (_, jkey) in self.held_soft_keys.drain() {
                tab.worker.send(WorkerCmd::KeyReleased(jkey));
            }
            if let Some(&(_, jx, jy)) = self.held_touch_stack.last() {
                tab.worker.send(WorkerCmd::PointerReleased(jx, jy));
            }
            self.held_touch_stack.clear();
            return;
        }

        let sw = game_w.max(1) as i32;
        let sh = game_h.max(1) as i32;

        ctx.input(|input| {
            // Only explicitly mapped J2ME keys are sent to Java keyPressed/keyReleased
            for (&jkey, &ekey) in &self.keymap {
                if (input.key_pressed(ekey) || input.key_down(ekey))
                    && !self.held_soft_keys.contains_key(&ekey)
                {
                    self.held_soft_keys.insert(ekey, jkey);
                    self.last_key_debug = format!("{} -> J2ME ({jkey})", key_to_name(ekey));
                    tab.worker.send(WorkerCmd::KeyPressed(jkey));
                }
                if (input.key_released(ekey) || !input.key_down(ekey))
                    && self.held_soft_keys.contains_key(&ekey)
                {
                    if let Some(code) = self.held_soft_keys.remove(&ekey) {
                        tab.worker.send(WorkerCmd::KeyReleased(code));
                    }
                }
            }

            // All touch-mapped keys simulate single-touch PointerPressed/PointerReleased using a LIFO stack
            // so releasing a secondary key automatically restores any still-held primary key.
            for tp in &self.touch_points {
                let Some(ekey) = tp.key else {
                    continue;
                };
                let is_held = self.held_touch_stack.iter().any(|&(k, _, _)| k == ekey);
                if (input.key_pressed(ekey) || input.key_down(ekey)) && !is_held {
                    let jx = (tp.nx * sw as f32).round().clamp(0.0, (sw - 1) as f32) as i32;
                    let jy = (tp.ny * sh as f32).round().clamp(0.0, (sh - 1) as f32) as i32;
                    self.held_touch_stack.push((ekey, jx, jy));
                    self.last_key_debug = format!("{} -> Touch ({jx}, {jy})", key_to_name(ekey));
                    tab.worker.send(WorkerCmd::PointerPressed(jx, jy));
                }
                if (input.key_released(ekey) || !input.key_down(ekey))
                    && self.held_touch_stack.iter().any(|&(k, _, _)| k == ekey)
                {
                    let was_top = self
                        .held_touch_stack
                        .last()
                        .map(|&(k, _, _)| k == ekey)
                        .unwrap_or(false);
                    if let Some(pos) = self.held_touch_stack.iter().rposition(|&(k, _, _)| k == ekey)
                    {
                        let (_, jx, jy) = self.held_touch_stack.remove(pos);
                        if was_top {
                            if let Some(&(_, rx, ry)) = self.held_touch_stack.last() {
                                tab.worker.send(WorkerCmd::PointerReleasedAndRestore {
                                    x: jx,
                                    y: jy,
                                    restore: (rx, ry),
                                });
                            } else {
                                tab.worker.send(WorkerCmd::PointerReleased(jx, jy));
                            }
                        }
                    }
                }
            }
        });
    }

    fn keypad_button(&mut self, ui: &mut egui::Ui, label: &str, key_code: i32, size: [f32; 2]) {
        let resp = ui.add_sized(size, egui::Button::new(label));
        let tab = &self.tabs[self.active_tab];
        if resp.is_pointer_button_down_on() && self.held_virtual_keys.insert(key_code) {
            tab.worker.send(WorkerCmd::KeyPressed(key_code));
        } else if !resp.is_pointer_button_down_on() && self.held_virtual_keys.remove(&key_code) {
            tab.worker.send(WorkerCmd::KeyReleased(key_code));
        }
    }
}

impl eframe::App for SuperJ2meApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame_time).as_secs_f32().max(0.001);
        self.last_frame_time = now;
        self.fps_smooth = self.fps_smooth * 0.9 + (1.0 / dt) * 0.1;

        let t = i18n::tr(self.language);

        // Drag-and-drop `.jar` loads into active tab
        let dropped: Option<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .find_map(|f| f.path.clone())
                .filter(|p| {
                    p.extension()
                        .and_then(|e| e.to_str())
                        .map(|e| e.eq_ignore_ascii_case("jar"))
                        .unwrap_or(false)
                })
        });
        if let Some(path) = dropped {
            self.open_jar_in_active_tab(path);
        }

        // Snapshot active tab
        let view: SharedView = self.tabs[self.active_tab]
            .worker
            .shared
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();

        // Sync TextBox modal state for active tab
        let active_tb: Option<ActiveTextBox> = view.active_textbox.clone();
        {
            let tab = &mut self.tabs[self.active_tab];
            match (&active_tb, &mut tab.textbox_modal) {
                (Some(tb), Some(modal)) if modal.id == tb.id => {}
                (Some(tb), _) => {
                    tab.textbox_modal = Some(TextBoxModalState {
                        id: tb.id,
                        buffer: tb.text.clone(),
                        reveal_password: false,
                        needs_focus: true,
                    });
                    self.held_soft_keys.clear();
                    self.held_touch_stack.clear();
                    self.held_virtual_keys.clear();
                }
                (None, Some(_)) => {
                    tab.textbox_modal = None;
                }
                (None, None) => {}
            }
        }

        let game_keyboard_active = view.has_runner
            && active_tb.is_none()
            && !self.editing_touch_map
            && !self.show_keymap
            && !self.custom_res_editing
            && !ctx.memory(|m| m.any_popup_open());

        if game_keyboard_active {
            self.handle_physical_keyboard(ctx, view.width, view.height);
            ctx.input_mut(|i| {
                for key in [
                    egui::Key::ArrowUp,
                    egui::Key::ArrowDown,
                    egui::Key::ArrowLeft,
                    egui::Key::ArrowRight,
                    egui::Key::Tab,
                    egui::Key::Enter,
                    egui::Key::Space,
                ] {
                    i.consume_key(egui::Modifiers::NONE, key);
                }
            });
        }

        // Capture key press for selected on-screen touch point while editing
        if self.editing_touch_map {
            if let Some(cap_idx) = self.capturing_touch_idx {
                let captured = ctx.input(|input| {
                    if input.key_pressed(egui::Key::Escape) {
                        return Some(None);
                    }
                    for &(k, _) in BINDABLE_KEYS {
                        if matches!(k, egui::Key::F1 | egui::Key::F2) {
                            continue;
                        }
                        if input.key_pressed(k) {
                            return Some(Some(k));
                        }
                    }
                    None
                });
                if let Some(res) = captured {
                    match res {
                        Some(new_key) => {
                            ctx.input_mut(|i| {
                                i.consume_key(egui::Modifiers::NONE, new_key);
                            });
                            if cap_idx < self.touch_points.len() {
                                // Remove any previous binding using the same PC key
                                let mut target_idx = cap_idx;
                                let mut i = 0;
                                while i < self.touch_points.len() {
                                    if i != target_idx && self.touch_points[i].key == Some(new_key) {
                                        self.touch_points.remove(i);
                                        if i < target_idx {
                                            target_idx -= 1;
                                        }
                                    } else {
                                        i += 1;
                                    }
                                }
                                self.touch_points[target_idx].key = Some(new_key);
                                self.save_config();
                            }
                            self.capturing_touch_idx = None;
                        }
                        None => {
                            if cap_idx < self.touch_points.len() && self.touch_points[cap_idx].key.is_none() {
                                self.touch_points.remove(cap_idx);
                            }
                            self.capturing_touch_idx = None;
                        }
                    }
                }
            }
        }

        // Fixed-slot J2ME Keymap modal (no presets, user binds any J2ME button directly)
        if self.show_keymap {
            let mut open = self.show_keymap;
            let mut close_modal = false;

            if let Some(target_code) = self.keymap_capture_code {
                let captured = ctx.input(|input| {
                    if input.key_pressed(egui::Key::Escape) {
                        return Some(None);
                    }
                    for &(k, _) in BINDABLE_KEYS {
                        if input.key_pressed(k) {
                            return Some(Some(k));
                        }
                    }
                    None
                });
                if let Some(res) = captured {
                    if let Some(new_key) = res {
                        ctx.input_mut(|i| {
                            i.consume_key(egui::Modifiers::NONE, new_key);
                        });
                        // Ensure 1-to-1 binding: remove any other J2ME slot using the same PC key
                        self.keymap.retain(|&c, &mut k| c == target_code || k != new_key);
                        self.keymap.insert(target_code, new_key);
                        self.save_config();
                    }
                    self.keymap_capture_code = None;
                }
            }

            egui::Window::new(t.keymap_title)
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.set_min_width(360.0);
                    ui.label(t.keymap_hint);
                    ui.add_space(6.0);

                    let mut unbind_code: Option<i32> = None;
                    egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                        egui::Grid::new("j2me_keymap_grid")
                            .num_columns(3)
                            .spacing([10.0, 5.0])
                            .striped(true)
                            .show(ui, |ui| {
                                ui.strong(t.keymap_j2me_col);
                                ui.strong(t.keymap_pc_col);
                                ui.label("");
                                ui.end_row();

                                for &(code, vi_name, en_name) in J2ME_SLOTS {
                                    let slot_name = match self.language {
                                        Language::Vi => vi_name,
                                        Language::En => en_name,
                                    };
                                    ui.label(slot_name);

                                    let is_capturing = self.keymap_capture_code == Some(code);
                                    let bound = self.keymap.get(&code).copied();
                                    let btn_text = if is_capturing {
                                        t.keymap_press_key.to_string()
                                    } else if let Some(k) = bound {
                                        key_to_name(k).to_string()
                                    } else {
                                        t.keymap_unbound.to_string()
                                    };
                                    let btn = if is_capturing {
                                        egui::Button::new(btn_text)
                                            .fill(egui::Color32::from_rgb(180, 110, 20))
                                    } else {
                                        egui::Button::new(btn_text)
                                    };
                                    let cap_resp = ui.add_sized([155.0, 24.0], btn);
                                    if cap_resp.clicked() {
                                        self.keymap_capture_code = Some(code);
                                    }
                                    if is_capturing {
                                        let filter = egui::EventFilter {
                                            tab: true,
                                            horizontal_arrows: true,
                                            vertical_arrows: true,
                                            escape: true,
                                        };
                                        ctx.memory_mut(|m| {
                                            if !m.has_focus(cap_resp.id) {
                                                m.request_focus(cap_resp.id);
                                            }
                                            m.set_focus_lock_filter(cap_resp.id, filter);
                                        });
                                    }

                                    if bound.is_some() {
                                        if ui.button("×").clicked() {
                                            unbind_code = Some(code);
                                        }
                                    } else {
                                        ui.label("");
                                    }
                                    ui.end_row();
                                }
                            });
                    });

                    if let Some(code) = unbind_code {
                        self.keymap.remove(&code);
                        if self.keymap_capture_code == Some(code) {
                            self.keymap_capture_code = None;
                        }
                        self.save_config();
                    }

                    ui.add_space(8.0);
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button(t.keymap_clear_all).clicked() {
                            self.keymap.clear();
                            self.keymap_capture_code = None;
                            self.save_config();
                        }
                        if ui.button(t.keymap_close).clicked() {
                            close_modal = true;
                        }
                    });
                });

            if close_modal || !open {
                self.show_keymap = false;
                self.keymap_capture_code = None;
                self.release_all_held_inputs();
            }
        }

        // Upload active tab texture only when frame_seq changed
        if view.has_runner && view.width > 0 && view.height > 0 {
            let tab = &mut self.tabs[self.active_tab];
            if view.frame_seq != tab.last_frame_seq {
                tab.last_frame_seq = view.frame_seq;
                let color_img = egui::ColorImage::from_rgba_unmultiplied(
                    [view.width as usize, view.height as usize],
                    &view.rgba,
                );
                let tex_name = format!("j2me_screen_{}", tab.id);
                match &mut tab.screen_tex {
                    Some(tex) => tex.set(color_img, egui::TextureOptions::NEAREST),
                    None => {
                        tab.screen_tex = Some(ctx.load_texture(
                            tex_name,
                            color_img,
                            egui::TextureOptions::NEAREST,
                        ));
                    }
                }
            }
        }

        // Top toolbar
        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button(t.open_jar).clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("Java ME Archive", &["jar"])
                        .pick_file()
                    {
                        self.open_jar_in_active_tab(path);
                    }
                }

                if !self.recent_jars.is_empty() {
                    let mut open_recent: Option<PathBuf> = None;
                    ui.menu_button(t.recent, |ui| {
                        for p in &self.recent_jars {
                            let label = p
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("unknown.jar");
                            if ui.button(label).on_hover_text(p.to_string_lossy()).clicked() {
                                open_recent = Some(p.clone());
                                ui.close_menu();
                            }
                        }
                    });
                    if let Some(p) = open_recent {
                        self.open_jar_in_active_tab(p);
                    }
                }

                ui.separator();

                let prev_res = self.res_index;
                let prev_custom = self.use_custom_res;
                let selected_label = if self.use_custom_res {
                    format!("{}×{} ({})", self.custom_width, self.custom_height, t.custom_res)
                } else {
                    RESOLUTIONS[self.res_index].2.to_string()
                };
                egui::ComboBox::from_id_salt("res_combo")
                    .selected_text(selected_label)
                    .show_ui(ui, |ui| {
                        for (i, &(_, _, label)) in RESOLUTIONS.iter().enumerate() {
                            if ui
                                .selectable_label(!self.use_custom_res && self.res_index == i, label)
                                .clicked()
                            {
                                self.use_custom_res = false;
                                self.res_index = i;
                            }
                        }
                        if ui.selectable_label(self.use_custom_res, t.custom_res).clicked() {
                            if !self.use_custom_res {
                                let (w, h, _) = RESOLUTIONS[self.res_index];
                                self.custom_width = w;
                                self.custom_height = h;
                            }
                            self.use_custom_res = true;
                        }
                    });

                if ui.button("⟳").on_hover_text(t.rotate_tooltip).clicked() {
                    let (w, h) = self.current_resolution();
                    self.custom_width = h;
                    self.custom_height = w;
                    self.use_custom_res = true;
                    self.apply_resolution_to_active_tab();
                }

                if prev_res != self.res_index || prev_custom != self.use_custom_res {
                    self.apply_resolution_to_active_tab();
                }

                let mut editing_res = false;
                if self.use_custom_res {
                    let rw = ui.add(
                        egui::DragValue::new(&mut self.custom_width)
                            .range(64..=1280)
                            .prefix("W:"),
                    );
                    ui.label("×");
                    let rh = ui.add(
                        egui::DragValue::new(&mut self.custom_height)
                            .range(64..=1280)
                            .prefix("H:"),
                    );
                    editing_res =
                        rw.has_focus() || rh.has_focus() || rw.gained_focus() || rh.gained_focus();
                    if ui.button(t.apply).clicked() {
                        self.apply_resolution_to_active_tab();
                    }
                }
                self.custom_res_editing = editing_res;

                if view.has_runner {
                    ui.separator();
                    let tab = &mut self.tabs[self.active_tab];
                    let pause_label = if tab.paused { t.resume } else { t.pause };
                    if ui.button(pause_label).clicked() {
                        tab.paused = !tab.paused;
                        tab.worker.send(WorkerCmd::SetPaused(tab.paused));
                    }
                    if ui.button(t.restart).clicked() {
                        if let Some(p) = tab.jar_path.clone() {
                            self.open_jar_in_active_tab(p);
                        }
                    }
                    ui.separator();
                    ui.label(t.speed);
                    for spd in [1usize, 2, 3] {
                        if ui
                            .selectable_label(self.speed_multiplier == spd, format!("{spd}x"))
                            .clicked()
                        {
                            self.speed_multiplier = spd;
                            for tb_item in &self.tabs {
                                tb_item.worker.send(WorkerCmd::SetSpeed(spd));
                            }
                            self.save_config();
                        }
                    }
                }

                ui.separator();
                if ui.selectable_label(self.show_keymap, t.keymap_btn).clicked() {
                    self.release_all_held_inputs();
                    self.show_keymap = !self.show_keymap;
                    self.keymap_capture_code = None;
                    if self.show_keymap {
                        self.editing_touch_map = false;
                        self.capturing_touch_idx = None;
                    }
                }
                let tm_label = if self.editing_touch_map {
                    t.touchmap_done
                } else {
                    t.touchmap_btn
                };
                if ui.selectable_label(self.editing_touch_map, tm_label).clicked() {
                    self.release_all_held_inputs();
                    self.editing_touch_map = !self.editing_touch_map;
                    self.capturing_touch_idx = None;
                    self.dragging_touch_idx = None;
                    if self.editing_touch_map {
                        self.show_keymap = false;
                        self.keymap_capture_code = None;
                    } else {
                        self.touch_points.retain(|tp| tp.key.is_some());
                        self.save_config();
                    }
                }
                if ui.checkbox(&mut self.show_touch_overlay, t.touchmap_overlay).changed() {
                    self.save_config();
                }

                if ui.checkbox(&mut self.sound_enabled, t.sound).changed() {
                    for tab in &self.tabs {
                        tab.worker.send(WorkerCmd::SetMuted(!self.sound_enabled));
                    }
                    self.save_config();
                }
                if ui.checkbox(&mut self.show_keypad, t.keypad).changed() {
                    self.save_config();
                }
                if ui.checkbox(&mut self.show_debug, t.debug).changed() {
                    self.save_config();
                }
                if ui.button(t.lang_btn).on_hover_text("Tiếng Việt / English").clicked() {
                    self.language = match self.language {
                        Language::Vi => Language::En,
                        Language::En => Language::Vi,
                    };
                    self.save_config();
                }
            });
        });

        // Multi-Tab Bar
        egui::TopBottomPanel::top("tab_bar").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                let mut switch_to: Option<usize> = None;
                let mut close_idx: Option<usize> = None;
                let mut add_tab = false;

                for (idx, tab) in self.tabs.iter().enumerate() {
                    let selected = idx == self.active_tab;
                    ui.group(|ui| {
                        ui.horizontal(|ui| {
                            if ui.selectable_label(selected, tab.label()).clicked() {
                                switch_to = Some(idx);
                            }
                            if ui.small_button("×").clicked() {
                                close_idx = Some(idx);
                            }
                        });
                    });
                }

                if ui.button(t.new_tab).clicked() {
                    add_tab = true;
                }

                if let Some(idx) = switch_to {
                    if idx != self.active_tab {
                        self.release_all_held_inputs();
                        self.active_tab = idx;
                    }
                }
                if let Some(idx) = close_idx {
                    self.close_tab(idx);
                }
                if add_tab {
                    self.add_new_tab();
                }
            });
        });

        // Right debug panel
        if self.show_debug {
            egui::SidePanel::right("debug_panel")
                .default_width(240.0)
                .show(ctx, |ui| {
                    ui.heading("SuperJ2ME Inspector");
                    ui.separator();
                    if let Some(stats) = &view.stats {
                        ui.label(format!("Game: {}", stats.midlet_name));
                        ui.label(format!("Class: {}", stats.main_class));
                        ui.label(format!("FPS: {:.0}", self.fps_smooth));
                        ui.label(format!("Heap Objects: {}", stats.heap_objects));
                        ui.label(format!("Active Threads: {}", stats.alive_threads));
                        if !self.last_key_debug.is_empty() {
                            ui.label(format!("Last Key: {}", self.last_key_debug));
                        }
                        if let Some(err) = &view.last_error {
                            ui.separator();
                            ui.colored_label(egui::Color32::LIGHT_RED, err);
                        }
                        ui.separator();
                        ui.label("Console (System.out):");
                        egui::ScrollArea::vertical()
                            .stick_to_bottom(true)
                            .show(ui, |ui| {
                                for line in &view.stdout {
                                    ui.monospace(line);
                                }
                            });
                    } else {
                        ui.label(t.no_jar_loaded);
                        ui.separator();
                        ui.label(t.pc_keys_title);
                        ui.monospace(t.pc_keys_arrows);
                        ui.monospace(t.pc_keys_enter);
                        ui.monospace(t.pc_keys_soft);
                        ui.monospace(t.pc_keys_chars);
                        ui.monospace(t.pc_keys_space);
                    }
                });
        }

        // Bottom virtual Nokia keypad
        if self.show_keypad {
            egui::TopBottomPanel::bottom("keypad_panel").show(ctx, |ui| {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let grid_w = 236.0;
                    let pad = ((ui.available_width() - grid_w) * 0.5).max(0.0);
                    ui.add_space(pad);
                    egui::Grid::new("nokia_keypad_grid")
                        .spacing([6.0, 4.0])
                        .show(ui, |ui| {
                            self.keypad_button(ui, "Soft L", -6, [74.0, 28.0]);
                            self.keypad_button(ui, "▲", -1, [74.0, 28.0]);
                            self.keypad_button(ui, "Soft R", -7, [74.0, 28.0]);
                            ui.end_row();

                            self.keypad_button(ui, "◀", -3, [74.0, 28.0]);
                            self.keypad_button(ui, "OK", -5, [74.0, 28.0]);
                            self.keypad_button(ui, "▶", -4, [74.0, 28.0]);
                            ui.end_row();

                            self.keypad_button(ui, "1", 49, [74.0, 26.0]);
                            self.keypad_button(ui, "▼ (2)", -2, [74.0, 26.0]);
                            self.keypad_button(ui, "3", 51, [74.0, 26.0]);
                            ui.end_row();

                            self.keypad_button(ui, "4", 52, [74.0, 26.0]);
                            self.keypad_button(ui, "5", 53, [74.0, 26.0]);
                            self.keypad_button(ui, "6", 54, [74.0, 26.0]);
                            ui.end_row();

                            self.keypad_button(ui, "7", 55, [74.0, 26.0]);
                            self.keypad_button(ui, "8", 56, [74.0, 26.0]);
                            self.keypad_button(ui, "9", 57, [74.0, 26.0]);
                            ui.end_row();

                            self.keypad_button(ui, "*", 42, [74.0, 26.0]);
                            self.keypad_button(ui, "0", 48, [74.0, 26.0]);
                            self.keypad_button(ui, "#", 35, [74.0, 26.0]);
                            ui.end_row();
                        });
                });
                ui.add_space(4.0);
            });
        }

        // Native TextBox modal overlay
        if let Some(tb) = active_tb {
            let tab = &mut self.tabs[self.active_tab];
            if let Some(modal) = tab.textbox_modal.as_mut() {
                let title = if tb.title.is_empty() {
                    t.textbox_default_title.to_string()
                } else {
                    tb.title.clone()
                };
                let mut chosen_cmd: Option<Option<ObjectId>> = None;

                egui::Window::new(title)
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .fixed_size([340.0, 0.0])
                    .show(ctx, |ui| {
                        ui.add_space(4.0);
                        let edit = if tb.is_password {
                            egui::TextEdit::singleline(&mut modal.buffer)
                                .password(!modal.reveal_password)
                                .char_limit(tb.max_size)
                                .desired_width(f32::INFINITY)
                        } else if tb.max_size > 120 {
                            egui::TextEdit::multiline(&mut modal.buffer)
                                .char_limit(tb.max_size)
                                .desired_rows(3)
                                .desired_width(f32::INFINITY)
                        } else {
                            egui::TextEdit::singleline(&mut modal.buffer)
                                .char_limit(tb.max_size)
                                .desired_width(f32::INFINITY)
                        };
                        let resp = ui.add(edit);
                        if modal.needs_focus {
                            resp.request_focus();
                            modal.needs_focus = false;
                        }

                        if tb.is_password {
                            ui.checkbox(&mut modal.reveal_password, t.show_password);
                        }

                        let enter_pressed = ui.input(|i| i.key_pressed(egui::Key::Enter))
                            && (tb.max_size <= 120 || ui.input(|i| i.modifiers.ctrl));
                        let esc_pressed = ui.input(|i| i.key_pressed(egui::Key::Escape));

                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if tb.commands.is_empty() {
                                if ui.button("OK").clicked() || enter_pressed {
                                    chosen_cmd = Some(None);
                                }
                            } else {
                                for cmd in &tb.commands {
                                    if ui.button(&cmd.label).clicked() {
                                        chosen_cmd = Some(Some(cmd.id));
                                    }
                                }
                                if enter_pressed && chosen_cmd.is_none() {
                                    let ok_cmd = tb
                                        .commands
                                        .iter()
                                        .find(|c| !matches!(c.cmd_type, 2 | 3 | 7))
                                        .or_else(|| tb.commands.first());
                                    if let Some(c) = ok_cmd {
                                        chosen_cmd = Some(Some(c.id));
                                    }
                                }
                                if esc_pressed && chosen_cmd.is_none() {
                                    if let Some(c) =
                                        tb.commands.iter().find(|c| matches!(c.cmd_type, 2 | 3 | 7))
                                    {
                                        chosen_cmd = Some(Some(c.id));
                                    }
                                }
                            }
                        });
                    });

                if let Some(cmd_opt) = chosen_cmd {
                    tab.worker.send(WorkerCmd::SubmitTextBox {
                        id: tb.id,
                        text: modal.buffer.clone(),
                        cmd_id: cmd_opt,
                    });
                }
            }
        }

        // Center game screen
        egui::CentralPanel::default().show(ctx, |ui| {
            if let Some(err) = &view.last_error {
                ui.colored_label(egui::Color32::LIGHT_RED, format!("{} {err}", t.error_prefix));
            }

            if self.editing_touch_map {
                let mut clear_all = false;
                let mut done_edit = false;
                ui.horizontal_wrapped(|ui| {
                    let msg = if self.capturing_touch_idx.is_some() {
                        t.touchmap_press_key
                    } else {
                        t.touchmap_banner
                    };
                    ui.colored_label(egui::Color32::from_rgb(255, 200, 80), msg);
                    if ui.button(t.touchmap_done).clicked() {
                        done_edit = true;
                    }
                    if ui.button(t.touchmap_clear).clicked() {
                        clear_all = true;
                    }
                });
                ui.separator();
                if clear_all {
                    self.touch_points.clear();
                    self.capturing_touch_idx = None;
                    self.dragging_touch_idx = None;
                    self.save_config();
                }
                if done_edit {
                    self.touch_points.retain(|tp| tp.key.is_some());
                    self.editing_touch_map = false;
                    self.capturing_touch_idx = None;
                    self.dragging_touch_idx = None;
                    self.save_config();
                }
            }

            let tex_info = self.tabs[self.active_tab]
                .screen_tex
                .as_ref()
                .map(|tex| (tex.id(), tex.size_vec2()));

            if view.loading {
                ui.centered_and_justified(|ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(40.0);
                        ui.spinner();
                        ui.add_space(10.0);
                        ui.heading(format!("{} {}...", t.loading_prefix, view.loading_name));
                        ui.label(t.loading_sub);
                    });
                });
            } else if let Some((tex_id, tex_size)) = tex_info {
                let avail_rect = ui.available_rect_before_wrap();
                let scale = (avail_rect.width() / tex_size.x)
                    .min(avail_rect.height() / tex_size.y)
                    .max(1.0);
                let draw_size = tex_size * scale;
                let img_rect = egui::Rect::from_center_size(avail_rect.center(), draw_size);

                let canvas_id = egui::Id::new("superj2me_game_canvas");
                let _resp = ui.interact(img_rect, canvas_id, egui::Sense::click_and_drag());
                if (game_keyboard_active || self.editing_touch_map)
                    && !self.custom_res_editing
                    && !ctx.memory(|m| m.any_popup_open())
                {
                    let filter = egui::EventFilter {
                        tab: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                    };
                    ctx.memory_mut(|m| {
                        if !m.has_focus(canvas_id) {
                            m.request_focus(canvas_id);
                        }
                        m.set_focus_lock_filter(canvas_id, filter);
                    });
                }
                ui.painter().image(
                    tex_id,
                    img_rect,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    egui::Color32::WHITE,
                );

                let sw = view.width.max(1) as i32;
                let sh = view.height.max(1) as i32;
                let to_game_coords = |pos: egui::Pos2| -> (i32, i32) {
                    let rel = pos - img_rect.min;
                    let jx = ((rel.x / scale) as i32).clamp(0, sw - 1);
                    let jy = ((rel.y / scale) as i32).clamp(0, sh - 1);
                    (jx, jy)
                };

                let (pressed_now, released_now, primary_down, secondary_pressed, pointer_pos) =
                    ctx.input(|i| {
                        (
                            i.pointer.primary_pressed(),
                            i.pointer.primary_released(),
                            i.pointer.primary_down(),
                            i.pointer.secondary_pressed(),
                            i.pointer.interact_pos(),
                        )
                    });

                if self.editing_touch_map {
                    let hit_radius = 18.0f32;
                    let find_hit = |pos: egui::Pos2, points: &[TouchPoint]| -> Option<usize> {
                        points.iter().enumerate().rev().find_map(|(idx, tp)| {
                            let c = egui::pos2(
                                img_rect.min.x + tp.nx * img_rect.width(),
                                img_rect.min.y + tp.ny * img_rect.height(),
                            );
                            (c.distance(pos) <= hit_radius).then_some(idx)
                        })
                    };

                    if secondary_pressed {
                        if let Some(pos) = pointer_pos {
                            if let Some(hit_idx) = find_hit(pos, &self.touch_points) {
                                self.touch_points.remove(hit_idx);
                                self.capturing_touch_idx = None;
                                self.dragging_touch_idx = None;
                                self.save_config();
                            }
                        }
                    } else if pressed_now {
                        if let Some(pos) = pointer_pos {
                            if img_rect.contains(pos) {
                                if let Some(hit_idx) = find_hit(pos, &self.touch_points) {
                                    self.capturing_touch_idx = Some(hit_idx);
                                    self.dragging_touch_idx = Some(hit_idx);
                                } else {
                                    // Remove any previous unbound point before placing a new one
                                    self.touch_points.retain(|tp| tp.key.is_some());
                                    let nx = ((pos.x - img_rect.min.x) / img_rect.width())
                                        .clamp(0.0, 1.0);
                                    let ny = ((pos.y - img_rect.min.y) / img_rect.height())
                                        .clamp(0.0, 1.0);
                                    self.touch_points.push(TouchPoint {
                                        key: None,
                                        nx,
                                        ny,
                                    });
                                    let new_idx = self.touch_points.len() - 1;
                                    self.capturing_touch_idx = Some(new_idx);
                                    self.dragging_touch_idx = Some(new_idx);
                                }
                            }
                        }
                    } else if primary_down {
                        if let (Some(drag_idx), Some(pos)) = (self.dragging_touch_idx, pointer_pos) {
                            if let Some(tp) = self.touch_points.get_mut(drag_idx) {
                                tp.nx = ((pos.x - img_rect.min.x) / img_rect.width())
                                    .clamp(0.0, 1.0);
                                tp.ny = ((pos.y - img_rect.min.y) / img_rect.height())
                                    .clamp(0.0, 1.0);
                            }
                        }
                    }

                    if released_now || !primary_down {
                        if self.dragging_touch_idx.take().is_some() {
                            self.save_config();
                        }
                    }
                } else {
                    let tab = &mut self.tabs[self.active_tab];
                    if pressed_now {
                        if let Some(pos) = pointer_pos {
                            if img_rect.contains(pos) {
                                let (jx, jy) = to_game_coords(pos);
                                tab.pointer_down = Some((jx, jy));
                                tab.worker.send(WorkerCmd::PointerPressed(jx, jy));
                            }
                        }
                    } else if primary_down {
                        if let (Some(prev), Some(pos)) = (tab.pointer_down, pointer_pos) {
                            let (jx, jy) = to_game_coords(pos);
                            if prev != (jx, jy) {
                                tab.pointer_down = Some((jx, jy));
                                tab.worker.send(WorkerCmd::PointerDragged(jx, jy));
                            }
                        }
                    }

                    if released_now || !primary_down {
                        if let Some((lx, ly)) = tab.pointer_down.take() {
                            let (rx, ry) = pointer_pos.map(to_game_coords).unwrap_or((lx, ly));
                            tab.worker.send(WorkerCmd::PointerReleased(rx, ry));
                        }
                    }
                }

                // Draw on-screen touch point badges
                if self.editing_touch_map || self.show_touch_overlay {
                    let painter = ui.painter();
                    for (idx, tp) in self.touch_points.iter().enumerate() {
                        let center = egui::pos2(
                            img_rect.min.x + tp.nx * img_rect.width(),
                            img_rect.min.y + tp.ny * img_rect.height(),
                        );
                        let is_capturing =
                            self.editing_touch_map && self.capturing_touch_idx == Some(idx);
                        let is_held = tp
                            .key
                            .map(|k| self.held_touch_stack.iter().any(|&(hk, _, _)| hk == k))
                            .unwrap_or(false);

                        let (fill, stroke_color, radius) = if is_capturing {
                            (
                                egui::Color32::from_rgba_unmultiplied(255, 165, 0, 170),
                                egui::Color32::WHITE,
                                18.0,
                            )
                        } else if is_held {
                            (
                                egui::Color32::from_rgba_unmultiplied(40, 210, 140, 175),
                                egui::Color32::WHITE,
                                17.0,
                            )
                        } else if self.editing_touch_map {
                            (
                                egui::Color32::from_rgba_unmultiplied(40, 130, 230, 165),
                                egui::Color32::WHITE,
                                16.0,
                            )
                        } else {
                            (
                                egui::Color32::from_rgba_unmultiplied(20, 24, 32, 110),
                                egui::Color32::from_rgba_unmultiplied(220, 230, 245, 160),
                                15.0,
                            )
                        };

                        painter.circle(center, radius, fill, egui::Stroke::new(1.5_f32, stroke_color));
                        let label = if is_capturing {
                            "..."
                        } else if let Some(k) = tp.key {
                            key_short_label(k)
                        } else {
                            "?"
                        };
                        painter.text(
                            center,
                            egui::Align2::CENTER_CENTER,
                            label,
                            egui::FontId::proportional(12.0),
                            egui::Color32::WHITE,
                        );
                    }
                }
            } else {
                let mut open_path: Option<PathBuf> = None;
                let mut remove_path: Option<PathBuf> = None;
                ui.centered_and_justified(|ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(24.0);
                        ui.heading("SuperJ2ME");
                        ui.add_space(6.0);
                        ui.label(t.welcome_sub);

                        if !self.recent_jars.is_empty() {
                            ui.add_space(20.0);
                            ui.label(t.recent_games);
                            ui.add_space(6.0);
                            for p in &self.recent_jars {
                                let name = p
                                    .file_name()
                                    .and_then(|n| n.to_str())
                                    .unwrap_or("unknown.jar");
                                ui.horizontal(|ui| {
                                    let pad = ((ui.available_width() - 340.0) * 0.5).max(0.0);
                                    ui.add_space(pad);
                                    if ui
                                        .add_sized([300.0, 28.0], egui::Button::new(format!("▶  {name}")))
                                        .on_hover_text(p.to_string_lossy())
                                        .clicked()
                                    {
                                        open_path = Some(p.clone());
                                    }
                                    if ui
                                        .add_sized([28.0, 28.0], egui::Button::new("×"))
                                        .on_hover_text(t.remove_recent)
                                        .clicked()
                                    {
                                        remove_path = Some(p.clone());
                                    }
                                });
                            }
                        }
                    });
                });
                if let Some(p) = remove_path {
                    self.recent_jars.retain(|x| x != &p);
                    self.save_config();
                }
                if let Some(p) = open_path {
                    self.open_jar_in_active_tab(p);
                }
            }
        });
    }
}
