//! The few things Grove remembers between runs: the look.

use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: String,
    pub scheme: String,
    pub accent: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self { theme: "sedge".into(), scheme: "system".into(), accent: String::new() }
    }
}

fn path() -> std::path::PathBuf {
    crate::catalog::data_dir().join("settings.json")
}

impl Settings {
    /// True when Grove has run here before (so the shared theme treats this as an update).
    pub fn exists() -> bool {
        path().exists()
    }

    pub fn load() -> Self {
        std::fs::read(path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self) {
        let p = path();
        let _ = std::fs::create_dir_all(p.parent().unwrap());
        let _ = std::fs::write(p, serde_json::to_vec_pretty(self).unwrap_or_default());
    }
}
