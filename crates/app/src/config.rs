use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyboardMode {
    PcQwerty,
    NokiaWasd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    Vi,
    En,
}

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub res_index: usize,
    pub speed_multiplier: usize,
    pub keyboard_mode: KeyboardMode,
    pub language: Language,
    pub sound_enabled: bool,
    pub show_keypad: bool,
    pub show_debug: bool,
    pub recent_jars: Vec<PathBuf>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            res_index: 2, // 240x320
            speed_multiplier: 1,
            keyboard_mode: KeyboardMode::PcQwerty,
            language: Language::En,
            sound_enabled: true,
            show_keypad: false,
            show_debug: false,
            recent_jars: Vec::new(),
        }
    }
}

impl AppConfig {
    pub fn default_path() -> PathBuf {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("superj2me.cfg")))
            .unwrap_or_else(|| PathBuf::from("superj2me.cfg"))
    }

    pub fn load_from(path: &Path) -> Self {
        let Ok(content) = fs::read_to_string(path) else {
            return Self::default();
        };
        Self::parse(&content)
    }

    pub fn parse(content: &str) -> Self {
        let mut cfg = Self::default();
        for raw_line in content.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let key = k.trim();
            let val = v.trim();
            match key {
                "res_index" => {
                    if let Ok(idx) = val.parse::<usize>() {
                        cfg.res_index = idx;
                    }
                }
                "speed_multiplier" => {
                    if let Ok(spd) = val.parse::<usize>() {
                        cfg.speed_multiplier = spd.clamp(1, 3);
                    }
                }
                "keyboard_mode" => {
                    cfg.keyboard_mode = match val {
                        "nokia" => KeyboardMode::NokiaWasd,
                        _ => KeyboardMode::PcQwerty,
                    };
                }
                "language" => {
                    cfg.language = match val {
                        "vi" => Language::Vi,
                        _ => Language::En,
                    };
                }
                "sound_enabled" => cfg.sound_enabled = val != "false",
                "show_keypad" => cfg.show_keypad = val == "true",
                "show_debug" => cfg.show_debug = val == "true",
                "recent_jar" => {
                    if !val.is_empty() {
                        let p = PathBuf::from(val);
                        if !cfg.recent_jars.contains(&p) {
                            cfg.recent_jars.push(p);
                        }
                    }
                }
                _ => {}
            }
        }
        cfg
    }

    pub fn serialize(&self) -> String {
        let mut out = String::new();
        out.push_str("# SuperJ2ME Configuration\n");
        out.push_str(&format!("res_index={}\n", self.res_index));
        out.push_str(&format!("speed_multiplier={}\n", self.speed_multiplier));
        let kb = match self.keyboard_mode {
            KeyboardMode::PcQwerty => "pc",
            KeyboardMode::NokiaWasd => "nokia",
        };
        out.push_str(&format!("keyboard_mode={kb}\n"));
        let lang = match self.language {
            Language::Vi => "vi",
            Language::En => "en",
        };
        out.push_str(&format!("language={lang}\n"));
        out.push_str(&format!("sound_enabled={}\n", self.sound_enabled));
        out.push_str(&format!("show_keypad={}\n", self.show_keypad));
        out.push_str(&format!("show_debug={}\n", self.show_debug));
        for p in &self.recent_jars {
            out.push_str(&format!("recent_jar={}\n", p.to_string_lossy()));
        }
        out
    }

    pub fn save_to(&self, path: &Path) {
        let _ = fs::write(path, self.serialize());
    }

    pub fn push_recent_jar(&mut self, path: &Path) {
        let canonical = path.to_path_buf();
        self.recent_jars.retain(|p| p != &canonical);
        self.recent_jars.insert(0, canonical);
        self.recent_jars.truncate(10);
    }

    pub fn remove_recent_jar(&mut self, path: &Path) {
        self.recent_jars.retain(|p| p != path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_roundtrip_preserves_fields_and_recents() {
        let mut cfg = AppConfig {
            res_index: 3,
            speed_multiplier: 2,
            keyboard_mode: KeyboardMode::NokiaWasd,
            language: Language::En,
            sound_enabled: false,
            show_keypad: true,
            show_debug: true,
            recent_jars: Vec::new(),
        };
        cfg.push_recent_jar(Path::new(r"D:\Games\A.jar"));
        cfg.push_recent_jar(Path::new(r"D:\Games\B.jar"));
        cfg.push_recent_jar(Path::new(r"D:\Games\A.jar")); // moves A to top without duplicating

        let text = cfg.serialize();
        let parsed = AppConfig::parse(&text);
        assert_eq!(parsed.res_index, 3);
        assert_eq!(parsed.speed_multiplier, 2);
        assert_eq!(parsed.keyboard_mode, KeyboardMode::NokiaWasd);
        assert!(parsed.show_keypad);
        assert!(parsed.show_debug);
        assert_eq!(
            parsed.recent_jars,
            vec![PathBuf::from(r"D:\Games\A.jar"), PathBuf::from(r"D:\Games\B.jar")]
        );
    }
}
