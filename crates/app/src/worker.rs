use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use eframe::egui;
use superj2me_midp::runner::{ActiveTextBox, MidletRunner, VmStats};
use superj2me_vm::value::ObjectId;

pub enum WorkerCmd {
    OpenJar {
        path: PathBuf,
        width: u32,
        height: u32,
        rms_root: PathBuf,
    },
    Resize(u32, u32),
    SetSpeed(usize),
    SetPaused(bool),
    SetMuted(bool),
    KeyPressed(i32),
    KeyReleased(i32),
    PointerPressed(i32, i32),
    PointerDragged(i32, i32),
    PointerReleased(i32, i32),
    /// Release `(x, y)` and then immediately re-press `restore` (for multi-key touch hold).
    PointerReleasedAndRestore {
        x: i32,
        y: i32,
        restore: (i32, i32),
    },
    SubmitTextBox {
        id: ObjectId,
        text: String,
        cmd_id: Option<ObjectId>,
    },
    Shutdown,
}

#[derive(Default, Clone)]
pub struct SharedView {
    pub loading: bool,
    pub loading_name: String,
    pub has_runner: bool,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub frame_seq: u64,
    pub stats: Option<VmStats>,
    pub stdout: Vec<String>,
    pub last_error: Option<String>,
    pub active_textbox: Option<ActiveTextBox>,
}

pub struct VmWorker {
    tx: mpsc::Sender<WorkerCmd>,
    pub shared: Arc<Mutex<SharedView>>,
    handle: Option<JoinHandle<()>>,
}

impl VmWorker {
    pub fn spawn(ctx: egui::Context) -> Self {
        let (tx, rx) = mpsc::channel::<WorkerCmd>();
        let shared = Arc::new(Mutex::new(SharedView::default()));
        let shared_bg = Arc::clone(&shared);

        let handle = thread::spawn(move || {
            worker_loop(rx, shared_bg, ctx);
        });

        Self {
            tx,
            shared,
            handle: Some(handle),
        }
    }

    pub fn send(&self, cmd: WorkerCmd) {
        let _ = self.tx.send(cmd);
    }
}

impl Drop for VmWorker {
    fn drop(&mut self) {
        let _ = self.tx.send(WorkerCmd::Shutdown);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn worker_loop(
    rx: mpsc::Receiver<WorkerCmd>,
    shared: Arc<Mutex<SharedView>>,
    ctx: egui::Context,
) {
    let mut runner: Option<MidletRunner> = None;
    let mut speed_multiplier: usize = 1;
    let mut muted: bool = false;
    let mut deferred_key_releases: Vec<i32> = Vec::new();
    let mut deferred_pointer_releases: Vec<((i32, i32), Option<(i32, i32)>)> = Vec::new();
    let mut deferred_pointer_presses: Vec<(i32, i32)> = Vec::new();

    loop {
        // When idle (no game running or paused), block waiting for commands so CPU stays at 0%.
        let is_paused = runner.as_ref().map(|r| r.paused).unwrap_or(true);
        let first_cmd = if is_paused {
            match rx.recv() {
                Ok(c) => Some(c),
                Err(_) => break,
            }
        } else {
            rx.try_recv().ok()
        };

        let mut pending = Vec::new();
        if let Some(c) = first_cmd {
            pending.push(c);
        }
        while let Ok(c) = rx.try_recv() {
            pending.push(c);
        }

        // Flush key/pointer releases deferred from the previous frame so quick taps always register for at least 1 full frame.
        if !deferred_key_releases.is_empty() {
            if let Some(r) = runner.as_mut() {
                for k in deferred_key_releases.drain(..) {
                    r.key_released(k);
                }
            } else {
                deferred_key_releases.clear();
            }
        }
        let mut next_deferred_presses: Vec<(i32, i32)> = Vec::new();
        if !deferred_pointer_releases.is_empty() {
            if let Some(r) = runner.as_mut() {
                for ((px, py), restore) in deferred_pointer_releases.drain(..) {
                    r.pointer_released(px, py);
                    if let Some(rest) = restore {
                        next_deferred_presses.push(rest);
                    }
                }
            } else {
                deferred_pointer_releases.clear();
            }
        }
        if !deferred_pointer_presses.is_empty() {
            if let Some(r) = runner.as_mut() {
                for (rx, ry) in deferred_pointer_presses.drain(..) {
                    r.pointer_pressed(rx, ry);
                }
            } else {
                deferred_pointer_presses.clear();
            }
        }
        deferred_pointer_presses.extend(next_deferred_presses);

        let mut pressed_this_tick: Vec<i32> = Vec::new();
        let mut pointer_pressed_this_tick: Vec<(i32, i32)> = Vec::new();
        for cmd in pending {
            match cmd {
                WorkerCmd::Shutdown => return,
                WorkerCmd::OpenJar {
                    path,
                    width,
                    height,
                    rms_root,
                } => {
                    let name = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("game.jar")
                        .to_string();
                    if let Ok(mut s) = shared.lock() {
                        s.loading = true;
                        s.loading_name = name;
                        s.last_error = None;
                    }
                    ctx.request_repaint();

                    match MidletRunner::from_jar_path(&path, width, height, rms_root) {
                        Ok(mut r) => {
                            r.set_muted(muted);
                            runner = Some(r);
                            if let Some(r) = &runner {
                                publish_view(&shared, r, false);
                            }
                        }
                        Err(err) => {
                            runner = None;
                            if let Ok(mut s) = shared.lock() {
                                s.loading = false;
                                s.has_runner = false;
                                s.last_error = Some(err);
                            }
                        }
                    }
                    ctx.request_repaint();
                }
                WorkerCmd::Resize(w, h) => {
                    if let Some(r) = runner.as_mut() {
                        r.resize(w, h);
                    }
                }
                WorkerCmd::SetSpeed(spd) => {
                    speed_multiplier = spd.clamp(1, 3);
                }
                WorkerCmd::SetPaused(p) => {
                    if let Some(r) = runner.as_mut() {
                        r.paused = p;
                    }
                }
                WorkerCmd::SetMuted(m) => {
                    muted = m;
                    if let Some(r) = runner.as_mut() {
                        r.set_muted(m);
                    }
                }
                WorkerCmd::KeyPressed(k) => {
                    pressed_this_tick.push(k);
                    if let Some(r) = runner.as_mut() {
                        r.key_pressed(k);
                    }
                }
                WorkerCmd::KeyReleased(k) => {
                    if pressed_this_tick.contains(&k) {
                        deferred_key_releases.push(k);
                    } else if let Some(r) = runner.as_mut() {
                        r.key_released(k);
                    }
                }
                WorkerCmd::PointerPressed(x, y) => {
                    pointer_pressed_this_tick.push((x, y));
                    if let Some(r) = runner.as_mut() {
                        r.pointer_pressed(x, y);
                    }
                }
                WorkerCmd::PointerDragged(x, y) => {
                    if let Some(r) = runner.as_mut() {
                        r.pointer_dragged(x, y);
                    }
                }
                WorkerCmd::PointerReleased(x, y) => {
                    // Cancel any pending restore for this coordinate if the user already released it
                    let had_pending_restore = deferred_pointer_presses.contains(&(x, y));
                    deferred_pointer_presses.retain(|&p| p != (x, y));
                    for (_, rest) in &mut deferred_pointer_releases {
                        if *rest == Some((x, y)) {
                            *rest = None;
                        }
                    }
                    if !had_pending_restore {
                        if pointer_pressed_this_tick.contains(&(x, y)) {
                            deferred_pointer_releases.push(((x, y), None));
                        } else if let Some(r) = runner.as_mut() {
                            r.pointer_released(x, y);
                        }
                    }
                }
                WorkerCmd::PointerReleasedAndRestore { x, y, restore } => {
                    if pointer_pressed_this_tick.contains(&(x, y)) {
                        deferred_pointer_releases.push(((x, y), Some(restore)));
                    } else if let Some(r) = runner.as_mut() {
                        r.pointer_released(x, y);
                        deferred_pointer_presses.push(restore);
                    }
                }
                WorkerCmd::SubmitTextBox { id, text, cmd_id } => {
                    if let Some(r) = runner.as_mut() {
                        r.submit_textbox_command(id, &text, cmd_id);
                    }
                }
            }
        }

        if let Some(r) = runner.as_mut() {
            if !r.paused {
                let tick_start = Instant::now();
                r.tick_frame_scaled(speed_multiplier);
                publish_view(&shared, r, false);
                ctx.request_repaint();

                let elapsed = tick_start.elapsed();
                let frame_budget = Duration::from_millis(16);
                if elapsed < frame_budget {
                    thread::sleep(frame_budget - elapsed);
                }
            } else {
                publish_view(&shared, r, false);
                ctx.request_repaint();
            }
        }
    }
}

fn publish_view(shared: &Arc<Mutex<SharedView>>, r: &MidletRunner, loading: bool) {
    let (w, h) = r.screen_size();
    let rgba = r.framebuffer_rgba();
    let stats = r.stats();
    let tb = r.active_textbox();
    let stdout = r.vm.stdout.clone();
    let err = r.last_error.clone();

    if let Ok(mut s) = shared.lock() {
        s.loading = loading;
        s.has_runner = true;
        s.width = w;
        s.height = h;
        s.rgba = rgba;
        s.frame_seq = s.frame_seq.wrapping_add(1);
        s.stats = Some(stats);
        s.stdout = stdout;
        s.last_error = err;
        s.active_textbox = tb;
    }
}
