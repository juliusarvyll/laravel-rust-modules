use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::Serialize;

/// Reads and writes `modules_statuses.json`, like nwidart's `FileActivator`.
///
/// A module missing from the file, or a missing file, counts as enabled.
#[derive(Debug, Clone, Default)]
pub struct Statuses(BTreeMap<String, bool>);

impl Statuses {
    pub fn read(path: impl AsRef<Path>) -> Self {
        let statuses = fs::read_to_string(path)
            .ok()
            .and_then(|json| serde_json::from_str(&json).ok())
            .unwrap_or_default();

        Self(statuses)
    }

    pub fn write(&self, path: impl AsRef<Path>) -> laravel::Result<()> {
        // Four-space indentation matches the frontend formatter's style for JSON files.
        let mut json = Vec::new();
        let formatter = serde_json::ser::PrettyFormatter::with_indent(b"    ");
        self.0
            .serialize(&mut serde_json::Serializer::with_formatter(&mut json, formatter))?;
        json.push(b'\n');
        fs::write(path, json)?;
        Ok(())
    }

    pub fn is_enabled(&self, module: &str) -> bool {
        self.0.get(module).copied().unwrap_or(true)
    }

    pub fn set(&mut self, module: &str, enabled: bool) {
        self.0.insert(module.to_owned(), enabled);
    }

    pub fn remove(&mut self, module: &str) {
        self.0.remove(module);
    }
}
