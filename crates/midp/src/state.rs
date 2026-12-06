use std::collections::HashMap;
use std::path::PathBuf;
use superj2me_vm::value::ObjectId;
use crate::audio::AudioManager;

pub struct MidpState {
    pub width: u32,
    pub height: u32,
    /// ARGB8888 (`0xAARRGGBB`) screen framebuffer.
    pub framebuffer: Vec<u32>,
    pub current_midlet: Option<ObjectId>,
    pub current_displayable: Option<ObjectId>,
    pub displayable_commands: HashMap<ObjectId, Vec<ObjectId>>,
    pub repaint_requested: bool,
    pub key_states: i32,
    pub rms_dir: PathBuf,
    pub midlet_destroyed: bool,
    pub audio: AudioManager,
    pub log_events: Vec<String>,
}

impl MidpState {
    pub fn new(width: u32, height: u32, rms_dir: PathBuf) -> Self {
        Self {
            width,
            height,
            framebuffer: vec![0xFF00_0000; (width * height) as usize],
            current_midlet: None,
            current_displayable: None,
            displayable_commands: HashMap::new(),
            repaint_requested: true,
            key_states: 0,
            rms_dir,
            midlet_destroyed: false,
            audio: AudioManager::new(),
            log_events: Vec::new(),
        }
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.width = width;
        self.height = height;
        self.framebuffer = vec![0xFF00_0000; (width * height) as usize];
        self.repaint_requested = true;
    }

    pub fn clear(&mut self, argb: u32) {
        self.framebuffer.fill(argb);
    }

    pub fn to_rgba_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.framebuffer.len() * 4);
        for &px in &self.framebuffer {
            let r = ((px >> 16) & 0xFF) as u8;
            let g = ((px >> 8) & 0xFF) as u8;
            let b = (px & 0xFF) as u8;
            out.push(r);
            out.push(g);
            out.push(b);
            out.push(0xFF);
        }
        out
    }
}
