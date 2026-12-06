use std::collections::HashMap;

#[derive(Debug, Clone, Default)]
pub struct Manifest {
    pub entries: HashMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MidletEntry {
    pub name: String,
    pub icon: String,
    pub class_name: String,
}

impl Manifest {
    /// Parse a JAR `MANIFEST.MF` or `.jad` file (supports RFC-style line continuations).
    pub fn parse(input: &str) -> Self {
        let mut unfolded: Vec<String> = Vec::new();
        for raw_line in input.lines() {
            let line = raw_line.trim_end_matches('\r');
            if line.is_empty() {
                continue;
            }
            if let Some(rest) = line.strip_prefix(' ') {
                if let Some(last) = unfolded.last_mut() {
                    last.push_str(rest);
                }
            } else {
                unfolded.push(line.to_string());
            }
        }

        let mut entries = HashMap::new();
        for line in unfolded {
            if let Some((k, v)) = line.split_once(':') {
                entries.insert(k.trim().to_string(), v.trim().to_string());
            }
        }
        Self { entries }
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries.get(key).map(String::as_str)
    }

    /// Parse `MIDlet-1`, `MIDlet-2`, ... entries (`Name, Icon, ClassName`).
    pub fn midlets(&self) -> Vec<MidletEntry> {
        let mut result = Vec::new();
        let mut idx = 1usize;
        while let Some(val) = self.get(&format!("MIDlet-{idx}")) {
            let parts: Vec<&str> = val.splitn(3, ',').map(str::trim).collect();
            if parts.len() == 3 {
                result.push(MidletEntry {
                    name: parts[0].to_string(),
                    icon: parts[1].to_string(),
                    class_name: parts[2].replace('.', "/"),
                });
            }
            idx += 1;
        }
        result
    }
}
