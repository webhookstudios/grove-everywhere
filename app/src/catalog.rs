//! Finds the apps on GitHub: every public webhookstudios repo whose latest release has a
//! download for this computer ‚Äî a Windows installer (.msi or a setup .exe) on Windows, a .dmg on
//! a Mac. Apps without one for this computer are left out, so Grove only lists what runs here.
//!
//! Answers are kept on disk with their ETag: an unchanged answer costs GitHub's rate limit
//! nothing, and the last list still works with no connection.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const OWNER: &str = "webhookstudios";
const API: &str = "https://api.github.com";

/// The computers the new Grove runs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum System {
    Windows,
    Mac,
}

impl System {
    /// This computer. `GROVE_SYSTEM=windows|mac` previews the other one (for testing on Linux).
    pub fn current() -> Self {
        match std::env::var("GROVE_SYSTEM").as_deref() {
            Ok("windows") => return Self::Windows,
            Ok("mac") => return Self::Mac,
            _ => {}
        }
        if cfg!(target_os = "macos") { Self::Mac } else { Self::Windows }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Windows => "Windows",
            Self::Mac => "Mac",
        }
    }

    /// The download in a release that installs the app here, best first.
    pub fn pick<'a>(self, assets: &'a [Asset]) -> Option<&'a Asset> {
        let rank = |name: &str| -> Option<u8> {
            let n = name.to_ascii_lowercase();
            match self {
                Self::Windows if n.ends_with(".msi") => Some(0),
                Self::Windows if n.ends_with(".exe") && n.contains("setup") => Some(1),
                Self::Mac if n.ends_with(".dmg") && !n.contains("cli") => Some(0),
                _ => None,
            }
        };
        assets.iter().filter_map(|a| rank(&a.name).map(|r| (r, a))).min_by_key(|(r, _)| *r).map(|(_, a)| a)
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Asset {
    pub name: String,
    pub browser_download_url: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub digest: Option<String>,
}

/// One app that can be installed here.
#[derive(Clone, Debug)]
pub struct App {
    pub repo: String,
    pub title: String,
    pub description: String,
    pub version: String,
    pub download: Asset,
    pub notes: String,
    pub published: String,
    pub html_url: String,
}

#[derive(Default, Serialize, Deserialize)]
struct Cache {
    entries: BTreeMap<String, CacheEntry>,
}

#[derive(Clone, Serialize, Deserialize)]
struct CacheEntry {
    etag: Option<String>,
    data: Value,
}

pub struct Client {
    path: PathBuf,
    cache: Mutex<Cache>,
    agent: ureq::Agent,
    /// Set when GitHub couldn't be reached and the saved list was used instead.
    pub stale: std::sync::atomic::AtomicBool,
}

pub fn data_dir() -> PathBuf {
    if let Ok(d) = std::env::var("GROVE_DATA_DIR") {
        return PathBuf::from(d);
    }
    dirs::data_local_dir().unwrap_or_else(std::env::temp_dir).join("Grove")
}

impl Client {
    pub fn new() -> Self {
        let path = data_dir().join("github.json");
        let cache = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(20)))
            .http_status_as_error(false)
            .user_agent(format!("grove/{}", env!("CARGO_PKG_VERSION")))
            .build()
            .into();
        Self { path, cache: Mutex::new(cache), agent, stale: Default::default() }
    }

    fn save(&self) {
        if let Ok(cache) = self.cache.lock() {
            let _ = std::fs::create_dir_all(self.path.parent().unwrap());
            let _ = std::fs::write(&self.path, serde_json::to_vec(&*cache).unwrap_or_default());
        }
    }

    /// A GitHub API answer, from the network when possible and the saved copy otherwise.
    /// `Ok(None)` means GitHub has no such thing (404).
    pub fn get(&self, url: &str) -> Result<Option<Value>, String> {
        let cached = self.cache.lock().ok().and_then(|c| c.entries.get(url).cloned());
        if std::env::var("GROVE_OFFLINE").is_ok() {
            return cached.map(|c| Some(c.data)).ok_or_else(|| "Offline, and nothing saved yet.".into());
        }
        let mut req = self.agent.get(url).header("Accept", "application/vnd.github+json").header("X-GitHub-Api-Version", "2022-11-28");
        // A GitHub token raises the rate limit (optional; used for testing).
        if let Ok(token) = std::env::var("GROVE_GITHUB_TOKEN") {
            req = req.header("Authorization", format!("Bearer {token}"));
        }
        if let Some(tag) = cached.as_ref().and_then(|c| c.etag.clone()) {
            req = req.header("If-None-Match", tag);
        }
        let fallback = |msg: String| -> Result<Option<Value>, String> {
            match &cached {
                Some(c) => {
                    self.stale.store(true, std::sync::atomic::Ordering::Relaxed);
                    Ok(Some(c.data.clone()))
                }
                None => Err(msg),
            }
        };
        let mut resp = match req.call() {
            Ok(r) => r,
            Err(_) => return fallback("Could not reach GitHub. Check your internet connection.".into()),
        };
        match resp.status().as_u16() {
            304 => Ok(cached.map(|c| c.data)),
            404 => Ok(None),
            403 | 429 => fallback("GitHub is limiting requests from this computer. Try again in a while.".into()),
            200 => {
                let etag = resp.headers().get("ETag").and_then(|v| v.to_str().ok()).map(String::from);
                let body = resp.body_mut().read_to_string().map_err(|e| e.to_string())?;
                let data: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
                if let Ok(mut c) = self.cache.lock() {
                    c.entries.insert(url.to_string(), CacheEntry { etag, data: data.clone() });
                }
                Ok(Some(data))
            }
            code => fallback(format!("GitHub answered with error {code}.")),
        }
    }

    /// Every app that has a download for `system`, sorted by name.
    pub fn catalog(&self, system: System) -> Result<Vec<App>, String> {
        let repos = self.get(&format!("{API}/users/{OWNER}/repos?per_page=100&type=owner"))?.unwrap_or(Value::Null);
        let repos: Vec<Value> = repos.as_array().cloned().unwrap_or_default();
        let wanted: Vec<&Value> = repos
            .iter()
            .filter(|r| !flag(r, "fork") && !flag(r, "archived") && !flag(r, "is_template") && !flag(r, "private"))
            .collect();
        let found: Vec<App> = std::thread::scope(|s| {
            let jobs: Vec<_> = wanted
                .iter()
                .map(|r| {
                    s.spawn(move || {
                        let name = r["name"].as_str()?;
                        let release = self.get(&format!("{API}/repos/{OWNER}/{name}/releases/latest")).ok()??;
                        app_from(r, &release, system)
                    })
                })
                .collect();
            jobs.into_iter().filter_map(|j| j.join().ok().flatten()).collect()
        });
        self.save();
        let mut found = found;
        found.sort_by_key(|a| a.title.to_lowercase());
        Ok(found)
    }
}

fn flag(v: &Value, key: &str) -> bool {
    v[key].as_bool().unwrap_or(false)
}

/// The app in `release`, if it has a download for `system`.
pub fn app_from(repo: &Value, release: &Value, system: System) -> Option<App> {
    if flag(release, "draft") || flag(release, "prerelease") {
        return None;
    }
    let assets: Vec<Asset> = serde_json::from_value(release["assets"].clone()).ok()?;
    let download = system.pick(&assets)?.clone();
    let name = repo["name"].as_str()?.to_string();
    // Whoever is reading this list already has Grove.
    if name == "grove" || name == "grove-everywhere" {
        return None;
    }
    let tag = release["tag_name"].as_str().unwrap_or_default();
    Some(App {
        title: crate::shelf::find(&name).map(|s| s.name.to_string()).unwrap_or_else(|| capitalize(&name)),
        description: repo["description"].as_str().unwrap_or_default().to_string(),
        version: tag.trim_start_matches(['v', 'V']).to_string(),
        download,
        notes: release["body"].as_str().unwrap_or_default().trim().to_string(),
        published: release["published_at"].as_str().unwrap_or_default().chars().take(10).collect(),
        html_url: repo["html_url"].as_str().unwrap_or_default().to_string(),
        repo: name,
    })
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn release(names: &[&str]) -> Value {
        json!({"tag_name": "v1.2.0", "assets": names.iter().map(|n| json!({"name": n, "browser_download_url": format!("https://x/{n}"), "size": 1})).collect::<Vec<_>>()})
    }

    #[test]
    fn grove_does_not_list_itself() {
        let r = release(&["Grove-2.0.0-macos-universal.dmg"]);
        for name in ["grove", "grove-everywhere"] {
            let repo = json!({"name": name, "description": "d", "html_url": "h"});
            assert!(app_from(&repo, &r, System::Mac).is_none());
        }
    }

    #[test]
    fn windows_takes_the_installer() {
        let repo = json!({"name": "plot", "description": "d", "html_url": "h"});
        let r = release(&["plot-1.2.0-windows-x64-portable.zip", "plot-1.2.0-windows-x64.msi", "plot_1.2.0_amd64.deb"]);
        assert_eq!(app_from(&repo, &r, System::Windows).unwrap().download.name, "plot-1.2.0-windows-x64.msi");
        let r = release(&["Leaf-2.0.1-windows-x64-setup.exe", "Leaf-2.0.1-mac-universal.dmg"]);
        assert_eq!(app_from(&repo, &r, System::Windows).unwrap().download.name, "Leaf-2.0.1-windows-x64-setup.exe");
    }

    #[test]
    fn mac_takes_the_dmg_but_not_the_cli() {
        let repo = json!({"name": "quill"});
        let r = release(&["quill-cli-1.0.0-macos-universal.zip", "quill-1.0.0-macos-universal.dmg"]);
        assert_eq!(app_from(&repo, &r, System::Mac).unwrap().download.name, "quill-1.0.0-macos-universal.dmg");
    }

    #[test]
    fn linux_only_apps_are_left_out() {
        let repo = json!({"name": "current"});
        let r = release(&["current_1.8.1_amd64.deb"]);
        assert!(app_from(&repo, &r, System::Windows).is_none());
        assert!(app_from(&repo, &r, System::Mac).is_none());
        let shore = release(&["shore_1.2.1_all.deb", "shore@webhookstudios.github.io.shell-extension.zip"]);
        assert!(app_from(&json!({"name": "shore"}), &shore, System::Windows).is_none());
    }

    #[test]
    fn a_windows_only_app_does_not_show_on_a_mac() {
        let repo = json!({"name": "x"});
        let r = release(&["X-1.0.0-windows-setup.exe"]);
        assert!(app_from(&repo, &r, System::Windows).is_some());
        assert!(app_from(&repo, &r, System::Mac).is_none());
    }
}
