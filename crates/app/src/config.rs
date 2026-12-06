use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    Vi,
    En,
}

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub res_index: usize,
    pub use_custom_res: bool,
    pub custom_width: u32,
    pub custom_height: u32,
    pub speed_multiplier: usize,
    pub language: Language,
    pub sound_enabled: bool,
    pub show_keypad: bool,
    pub show_debug: bool,
    pub show_touch_overlay: bool,
    pub keymap: Vec<(String, i32)>,
    pub touch_map: Vec<(String, f32, f32)>,
    pub recent_jars: Vec<PathBuf>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            res_index: 2, // 240x320
            use_custom_res: false,
            custom_width: 480,
            custom_height: 320,
            speed_multiplier: 1,
            language: Language::En,
            sound_enabled: true,
            show_keypad: false,
            show_debug: false,
            show_touch_overlay: true,
            keymap: vec![("F1".to_string(), -6), ("F2".to_string(), -7)],
            touch_map: Vec::new(),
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
        let mut has_keymap_section = false;
        let mut parsed_keymap = Vec::new();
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
                "use_custom_res" => cfg.use_custom_res = val == "true",
                "custom_width" => {
                    if let Ok(w) = val.parse::<u32>() {
                        cfg.custom_width = w.clamp(64, 1280);
                    }
                }
                "custom_height" => {
                    if let Ok(h) = val.parse::<u32>() {
                        cfg.custom_height = h.clamp(64, 1280);
                    }
                }
                "speed_multiplier" => {
                    if let Ok(spd) = val.parse::<usize>() {
                        cfg.speed_multiplier = spd.clamp(1, 3);
                    }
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
                "show_touch_overlay" => cfg.show_touch_overlay = val != "false",
                "keymap_configured" => {
                    if val == "true" {
                        has_keymap_section = true;
                    }
                }
                "keymap" => {
                    has_keymap_section = true;
                    if let Some((pc, j2me)) = val.split_once(':') {
                        if let Ok(code) = j2me.trim().parse::<i32>() {
                            let pc = pc.trim().to_string();
                            if !pc.is_empty() {
                                parsed_keymap.push((pc, code));
                            }
                        }
                    }
                }
                "touch_map" => {
                    let mut parts = val.split(':');
                    if let (Some(k), Some(xs), Some(ys)) = (parts.next(), parts.next(), parts.next()) {
                        if let (Ok(x), Ok(y)) = (xs.trim().parse::<f32>(), ys.trim().parse::<f32>()) {
                            let key_name = k.trim().to_string();
                            if !key_name.is_empty() && x.is_finite() && y.is_finite() {
                                cfg.touch_map.push((key_name, x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)));
                            }
                        }
                    }
                }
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
        if has_keymap_section {
            cfg.keymap = parsed_keymap;
        }
        cfg
    }

    pub fn serialize(&self) -> String {
        let mut out = String::new();
        out.push_str("# SuperJ2ME Configuration\n");
        out.push_str(&format!("res_index={}\n", self.res_index));
        out.push_str(&format!("use_custom_res={}\n", self.use_custom_res));
        out.push_str(&format!("custom_width={}\n", self.custom_width));
        out.push_str(&format!("custom_height={}\n", self.custom_height));
        out.push_str(&format!("speed_multiplier={}\n", self.speed_multiplier));
        let lang = match self.language {
            Language::Vi => "vi",
            Language::En => "en",
        };
        out.push_str(&format!("language={lang}\n"));
        out.push_str(&format!("sound_enabled={}\n", self.sound_enabled));
        out.push_str(&format!("show_keypad={}\n", self.show_keypad));
        out.push_str(&format!("show_debug={}\n", self.show_debug));
        out.push_str(&format!("show_touch_overlay={}\n", self.show_touch_overlay));
        out.push_str("keymap_configured=true\n");
        for (pc, j2me) in &self.keymap {
            out.push_str(&format!("keymap={pc}:{j2me}\n"));
        }
        for (key, x, y) in &self.touch_map {
            out.push_str(&format!("touch_map={key}:{x:.4}:{y:.4}\n"));
        }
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
            use_custom_res: true,
            custom_width: 480,
            custom_height: 320,
            speed_multiplier: 2,
            language: Language::En,
            sound_enabled: false,
            show_keypad: true,
            show_debug: true,
            show_touch_overlay: false,
            keymap: vec![("F1".into(), -6), ("W".into(), -1)],
            touch_map: vec![("Num1".into(), 0.25, 0.75), ("ArrowLeft".into(), 0.1, 0.8)],
            recent_jars: Vec::new(),
        };
        cfg.push_recent_jar(Path::new(r"D:\Games\A.jar"));
        cfg.push_recent_jar(Path::new(r"D:\Games\B.jar"));
        cfg.push_recent_jar(Path::new(r"D:\Games\A.jar")); // moves A to top without duplicating

        let text = cfg.serialize();
        let parsed = AppConfig::parse(&text);
        assert_eq!(parsed.res_index, 3);
        assert_eq!(parsed.speed_multiplier, 2);
        assert!(parsed.show_keypad);
        assert!(parsed.show_debug);
        assert!(!parsed.show_touch_overlay);
        assert_eq!(parsed.keymap, vec![("F1".into(), -6), ("W".into(), -1)]);
        assert_eq!(parsed.touch_map.len(), 2);
        assert_eq!(parsed.touch_map[0].0, "Num1");
        assert!((parsed.touch_map[0].1 - 0.25).abs() < 0.001);
        assert!((parsed.touch_map[0].2 - 0.75).abs() < 0.001);
        assert_eq!(parsed.touch_map[1].0, "ArrowLeft");
        assert_eq!(
            parsed.recent_jars,
            vec![PathBuf::from(r"D:\Games\A.jar"), PathBuf::from(r"D:\Games\B.jar")]
        );
    }
}
