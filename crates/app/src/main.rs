#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod i18n;
mod worker;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Instant;

use config::{AppConfig, KeyboardMode, Language};
use eframe::egui;
use superj2me_midp::runner::ActiveTextBox;
use superj2me_vm::value::ObjectId;
use worker::{SharedView, VmWorker, WorkerCmd};

const RESOLUTIONS: &[(u32, u32, &str)] = &[
    (128, 160, "128×160 (S40v1)"),
    (176, 208, "176×208 (S60v2)"),
    (240, 320, "240×320 (S40v3)"),
    (320, 240, "320×240 (E71)"),
    (360, 640, "360×640 (S60v5)"),
];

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
    speed_multiplier: usize,
    keyboard_mode: KeyboardMode,
    language: Language,
    sound_enabled: bool,
    show_keypad: bool,
    show_debug: bool,
    held_pc_keys: HashMap<egui::Key, i32>,
    held_virtual_keys: HashSet<i32>,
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
            speed_multiplier: cfg.speed_multiplier,
            keyboard_mode: cfg.keyboard_mode,
            language: cfg.language,
            sound_enabled: cfg.sound_enabled,
            show_keypad: cfg.show_keypad,
            show_debug: cfg.show_debug,
            held_pc_keys: HashMap::new(),
            held_virtual_keys: HashSet::new(),
            last_frame_time: Instant::now(),
            fps_smooth: 60.0,
        }
    }

    fn save_config(&self) {
        let cfg = AppConfig {
            res_index: self.res_index,
            speed_multiplier: self.speed_multiplier,
            keyboard_mode: self.keyboard_mode,
            language: self.language,
            sound_enabled: self.sound_enabled,
            show_keypad: self.show_keypad,
            show_debug: self.show_debug,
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

    fn add_new_tab(&mut self) {
        let tab = GameTab::new(
            self.next_tab_id,
            self.ctx.clone(),
            self.speed_multiplier,
            !self.sound_enabled,
        );
        self.next_tab_id += 1;
        self.tabs.push(tab);
        self.active_tab = self.tabs.len() - 1;
        self.held_pc_keys.clear();
        self.held_virtual_keys.clear();
    }

    fn close_tab(&mut self, idx: usize) {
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
        self.held_pc_keys.clear();
        self.held_virtual_keys.clear();
    }

    fn open_jar_in_active_tab(&mut self, path: PathBuf) {
        let (w, h, _) = RESOLUTIONS[self.res_index];
        self.held_pc_keys.clear();
        self.held_virtual_keys.clear();

        let mut cfg = AppConfig {
            res_index: self.res_index,
            speed_multiplier: self.speed_multiplier,
            keyboard_mode: self.keyboard_mode,
            language: self.language,
            sound_enabled: self.sound_enabled,
            show_keypad: self.show_keypad,
            show_debug: self.show_debug,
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

    fn handle_physical_keyboard(&mut self, ctx: &egui::Context) {
        let pc_qwerty_map: &[(egui::Key, i32, Option<i32>)] = &[
            (egui::Key::ArrowUp, -1, None),
            (egui::Key::ArrowDown, -2, None),
            (egui::Key::ArrowLeft, -3, None),
            (egui::Key::ArrowRight, -4, None),
            (egui::Key::Enter, -5, None),
            (egui::Key::F1, -6, None),
            (egui::Key::F2, -7, None),
            (egui::Key::Escape, -7, None),
            (egui::Key::Backspace, -8, None),
            (egui::Key::Space, b' ' as i32, None),
            (egui::Key::Num0, b'0' as i32, Some(b')' as i32)),
            (egui::Key::Num1, b'1' as i32, Some(b'!' as i32)),
            (egui::Key::Num2, b'2' as i32, Some(b'@' as i32)),
            (egui::Key::Num3, b'3' as i32, Some(b'#' as i32)),
            (egui::Key::Num4, b'4' as i32, Some(b'$' as i32)),
            (egui::Key::Num5, b'5' as i32, Some(b'%' as i32)),
            (egui::Key::Num6, b'6' as i32, Some(b'^' as i32)),
            (egui::Key::Num7, b'7' as i32, Some(b'&' as i32)),
            (egui::Key::Num8, b'8' as i32, Some(b'*' as i32)),
            (egui::Key::Num9, b'9' as i32, Some(b'(' as i32)),
            (egui::Key::A, b'a' as i32, Some(b'A' as i32)),
            (egui::Key::B, b'b' as i32, Some(b'B' as i32)),
            (egui::Key::C, b'c' as i32, Some(b'C' as i32)),
            (egui::Key::D, b'd' as i32, Some(b'D' as i32)),
            (egui::Key::E, b'e' as i32, Some(b'E' as i32)),
            (egui::Key::F, b'f' as i32, Some(b'F' as i32)),
            (egui::Key::G, b'g' as i32, Some(b'G' as i32)),
            (egui::Key::H, b'h' as i32, Some(b'H' as i32)),
            (egui::Key::I, b'i' as i32, Some(b'I' as i32)),
            (egui::Key::J, b'j' as i32, Some(b'J' as i32)),
            (egui::Key::K, b'k' as i32, Some(b'K' as i32)),
            (egui::Key::L, b'l' as i32, Some(b'L' as i32)),
            (egui::Key::M, b'm' as i32, Some(b'M' as i32)),
            (egui::Key::N, b'n' as i32, Some(b'N' as i32)),
            (egui::Key::O, b'o' as i32, Some(b'O' as i32)),
            (egui::Key::P, b'p' as i32, Some(b'P' as i32)),
            (egui::Key::Q, b'q' as i32, Some(b'Q' as i32)),
            (egui::Key::R, b'r' as i32, Some(b'R' as i32)),
            (egui::Key::S, b's' as i32, Some(b'S' as i32)),
            (egui::Key::T, b't' as i32, Some(b'T' as i32)),
            (egui::Key::U, b'u' as i32, Some(b'U' as i32)),
            (egui::Key::V, b'v' as i32, Some(b'V' as i32)),
            (egui::Key::W, b'w' as i32, Some(b'W' as i32)),
            (egui::Key::X, b'x' as i32, Some(b'X' as i32)),
            (egui::Key::Y, b'y' as i32, Some(b'Y' as i32)),
            (egui::Key::Z, b'z' as i32, Some(b'Z' as i32)),
            (egui::Key::Minus, b'-' as i32, Some(b'_' as i32)),
            (egui::Key::Equals, b'=' as i32, Some(b'+' as i32)),
            (egui::Key::Comma, b',' as i32, Some(b'<' as i32)),
            (egui::Key::Period, b'.' as i32, Some(b'>' as i32)),
            (egui::Key::Slash, b'/' as i32, Some(b'?' as i32)),
            (egui::Key::Semicolon, b';' as i32, Some(b':' as i32)),
            (egui::Key::Quote, b'\'' as i32, Some(b'"' as i32)),
        ];

        let nokia_wasd_map: &[(egui::Key, i32, Option<i32>)] = &[
            (egui::Key::ArrowUp, -1, None),
            (egui::Key::W, -1, None),
            (egui::Key::ArrowDown, -2, None),
            (egui::Key::S, -2, None),
            (egui::Key::ArrowLeft, -3, None),
            (egui::Key::A, -3, None),
            (egui::Key::ArrowRight, -4, None),
            (egui::Key::D, -4, None),
            (egui::Key::Enter, -5, None),
            (egui::Key::Space, -5, None),
            (egui::Key::Q, -6, None),
            (egui::Key::E, -7, None),
            (egui::Key::Backspace, -8, None),
            (egui::Key::Num0, 48, None),
            (egui::Key::Num1, 49, None),
            (egui::Key::Num2, 50, None),
            (egui::Key::Num3, 51, None),
            (egui::Key::Num4, 52, None),
            (egui::Key::Num5, 53, None),
            (egui::Key::Num6, 54, None),
            (egui::Key::Num7, 55, None),
            (egui::Key::Num8, 56, None),
            (egui::Key::Num9, 57, None),
        ];

        let active_map = match self.keyboard_mode {
            KeyboardMode::PcQwerty => pc_qwerty_map,
            KeyboardMode::NokiaWasd => nokia_wasd_map,
        };
        let tab = &self.tabs[self.active_tab];

        ctx.input(|input| {
            let shift = input.modifiers.shift;
            for &(ekey, normal_code, shift_code) in active_map {
                if input.key_pressed(ekey) && !self.held_pc_keys.contains_key(&ekey) {
                    let jkey = if shift {
                        shift_code.unwrap_or(normal_code)
                    } else {
                        normal_code
                    };
                    self.held_pc_keys.insert(ekey, jkey);
                    tab.worker.send(WorkerCmd::KeyPressed(jkey));
                }
                if input.key_released(ekey) {
                    if let Some(jkey) = self.held_pc_keys.remove(&ekey) {
                        tab.worker.send(WorkerCmd::KeyReleased(jkey));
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
                    self.held_pc_keys.clear();
                    self.held_virtual_keys.clear();
                }
                (None, Some(_)) => {
                    tab.textbox_modal = None;
                }
                (None, None) => {}
            }
        }

        if view.has_runner && active_tb.is_none() {
            self.handle_physical_keyboard(ctx);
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
                egui::ComboBox::from_id_salt("res_combo")
                    .selected_text(RESOLUTIONS[self.res_index].2)
                    .show_ui(ui, |ui| {
                        for (i, &(_, _, label)) in RESOLUTIONS.iter().enumerate() {
                            ui.selectable_value(&mut self.res_index, i, label);
                        }
                    });
                if prev_res != self.res_index {
                    let (w, h, _) = RESOLUTIONS[self.res_index];
                    self.tabs[self.active_tab]
                        .worker
                        .send(WorkerCmd::Resize(w, h));
                    self.save_config();
                }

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
                let mode_label = match self.keyboard_mode {
                    KeyboardMode::PcQwerty => t.keys_pc,
                    KeyboardMode::NokiaWasd => t.keys_nokia,
                };
                if ui.button(mode_label).on_hover_text(t.keys_tooltip).clicked() {
                    self.held_pc_keys.clear();
                    self.keyboard_mode = match self.keyboard_mode {
                        KeyboardMode::PcQwerty => KeyboardMode::NokiaWasd,
                        KeyboardMode::NokiaWasd => KeyboardMode::PcQwerty,
                    };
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
                        self.active_tab = idx;
                        self.held_pc_keys.clear();
                        self.held_virtual_keys.clear();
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

            let tab = &mut self.tabs[self.active_tab];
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
            } else if let Some(tex) = &tab.screen_tex {
                let avail = ui.available_size();
                let tex_size = tex.size_vec2();
                let scale = (avail.x / tex_size.x).min(avail.y / tex_size.y).max(1.0);
                let draw_size = tex_size * scale;

                ui.centered_and_justified(|ui| {
                    let img = egui::Image::new((tex.id(), draw_size))
                        .sense(egui::Sense::click_and_drag());
                    let resp = ui.add(img);
                    let sw = view.width.max(1) as i32;
                    let sh = view.height.max(1) as i32;
                    let to_game_coords = |pos: egui::Pos2| -> (i32, i32) {
                        let rel = pos - resp.rect.min;
                        let jx = ((rel.x / scale) as i32).clamp(0, sw - 1);
                        let jy = ((rel.y / scale) as i32).clamp(0, sh - 1);
                        (jx, jy)
                    };

                    let primary_down = ctx.input(|i| i.pointer.primary_down());
                    if resp.is_pointer_button_down_on() {
                        if let Some(pos) = resp.interact_pointer_pos() {
                            let (jx, jy) = to_game_coords(pos);
                            match tab.pointer_down {
                                None => {
                                    tab.pointer_down = Some((jx, jy));
                                    tab.worker.send(WorkerCmd::PointerPressed(jx, jy));
                                }
                                Some(prev) if prev != (jx, jy) => {
                                    tab.pointer_down = Some((jx, jy));
                                    tab.worker.send(WorkerCmd::PointerDragged(jx, jy));
                                }
                                _ => {}
                            }
                        }
                    } else if !primary_down {
                        if let Some((lx, ly)) = tab.pointer_down.take() {
                            let (rx, ry) = resp
                                .interact_pointer_pos()
                                .map(to_game_coords)
                                .unwrap_or((lx, ly));
                            tab.worker.send(WorkerCmd::PointerReleased(rx, ry));
                        }
                    }
                });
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
