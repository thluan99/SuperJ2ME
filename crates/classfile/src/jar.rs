use std::collections::HashMap;
use std::fs::File;
use std::io::{Cursor, Read};
use std::path::Path;
use zip::ZipArchive;

use crate::manifest::Manifest;

#[derive(Debug, Clone)]
pub struct JarArchive {
    pub manifest: Manifest,
    /// Map of internal class name (e.g. `com/example/Main`) -> raw `.class` bytes.
    pub classes: HashMap<String, Vec<u8>>,
    /// Map of normalized resource path (e.g. `/icon.png` and `icon.png`) -> raw bytes.
    pub resources: HashMap<String, Vec<u8>>,
}

impl JarArchive {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, String> {
        let file = File::open(path.as_ref()).map_err(|e| format!("failed to open JAR: {e}"))?;
        let archive = ZipArchive::new(file).map_err(|e| format!("invalid JAR/ZIP archive: {e}"))?;
        Self::from_zip_archive(archive)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let cursor = Cursor::new(bytes);
        let archive = ZipArchive::new(cursor).map_err(|e| format!("invalid JAR/ZIP bytes: {e}"))?;
        Self::from_zip_archive(archive)
    }

    fn from_zip_archive<R: Read + std::io::Seek>(mut archive: ZipArchive<R>) -> Result<Self, String> {
        let mut manifest = Manifest::default();
        let mut classes = HashMap::new();
        let mut resources = HashMap::new();

        for i in 0..archive.len() {
            let mut entry = archive
                .by_index(i)
                .map_err(|e| format!("failed to read ZIP entry #{i}: {e}"))?;
            if entry.is_dir() {
                continue;
            }
            let name = entry.name().replace('\\', "/");
            let mut buf = Vec::with_capacity(entry.size() as usize);
            entry
                .read_to_end(&mut buf)
                .map_err(|e| format!("failed to decompress '{name}': {e}"))?;

            if name.eq_ignore_ascii_case("META-INF/MANIFEST.MF") {
                let text = String::from_utf8_lossy(&buf);
                manifest = Manifest::parse(&text);
            } else if let Some(stripped) = name.strip_suffix(".class") {
                classes.insert(stripped.to_string(), buf);
            } else {
                let normalized = name.trim_start_matches('/').to_string();
                resources.insert(normalized, buf);
            }
        }

        Ok(Self {
            manifest,
            classes,
            resources,
        })
    }

    pub fn get_resource(&self, path: &str) -> Option<&[u8]> {
        let normalized = path.trim_start_matches('/');
        self.resources.get(normalized).map(Vec::as_slice)
    }
}
