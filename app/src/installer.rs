//! Installing, updating, opening and removing apps.
//!
//! On Windows every app installs just for the person using the computer, so there is no admin
//! prompt: setup programs (Inno Setup) already default to that, and the office apps' .msi
//! installers are asked for it with MSIINSTALLPERUSER=1. What's installed, and how to remove it,
//! comes from the uninstall list Windows keeps in the registry.
//!
//! On a Mac the app is copied out of its disk image into Applications (the shared one when this
//! user can write to it, otherwise ~/Applications). What's installed comes from each app's
//! Info.plist (bundle id io.github.webhookstudios.<Name>); removing moves the app to the Trash.
//!
//! Elsewhere (and with `GROVE_FAKE_INSTALL=1`) a pretend installer stands in, so the window can be
//! tried on Linux: it remembers "installed" versions in a file and changes nothing else.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::catalog::{App, Asset};

/// An app installed here.
#[derive(Clone, Debug, Default)]
pub struct Installed {
    pub version: String,
    /// The command Windows runs to remove it.
    pub uninstall: String,
    pub quiet_uninstall: Option<String>,
    /// Where the app's program is, for Open.
    pub program: Option<PathBuf>,
}

/// What an install is doing, for the progress shown on the card.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Downloading(f32),
    Installing,
    Removing,
}

/// Can Grove install apps on this computer yet?
pub fn supported() -> bool {
    fake() || cfg!(windows) || cfg!(target_os = "macos")
}

fn fake() -> bool {
    std::env::var("GROVE_FAKE_INSTALL").is_ok_and(|v| !v.is_empty() && v != "0")
}

/// Every app from `titles` (repo → app name) that is installed, by repo.
pub fn installed(titles: &[(String, String)]) -> HashMap<String, Installed> {
    if fake() {
        return fake_store::load()
            .into_iter()
            .filter(|(repo, _)| titles.iter().any(|(r, _)| r == repo))
            .map(|(repo, version)| (repo, Installed { version, ..Default::default() }))
            .collect();
    }
    #[cfg(windows)]
    {
        windows::installed(titles)
    }
    #[cfg(target_os = "macos")]
    {
        mac::installed(titles)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        HashMap::new()
    }
}

/// Downloads the app's installer, checks it, and installs it quietly.
pub fn install(app: &App, step: &dyn Fn(Step)) -> Result<(), String> {
    let path = download(&app.download, step)?;
    step(Step::Installing);
    let result = if fake() {
        std::thread::sleep(std::time::Duration::from_millis(600));
        fake_store::set(&app.repo, Some(&app.version));
        Ok(())
    } else {
        run_installer(&path)
    };
    let _ = std::fs::remove_file(&path);
    result
}

/// Removes an installed app quietly.
pub fn uninstall(repo: &str, app: &Installed, step: &dyn Fn(Step)) -> Result<(), String> {
    step(Step::Removing);
    if fake() {
        std::thread::sleep(std::time::Duration::from_millis(400));
        fake_store::set(repo, None);
        return Ok(());
    }
    #[cfg(windows)]
    {
        windows::uninstall(app)
    }
    #[cfg(target_os = "macos")]
    {
        mac::uninstall(app)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = app;
        Err("Removing apps from Grove isn't ready on this computer yet.".into())
    }
}

/// Starts an installed app.
pub fn open(app: &Installed, title: &str) -> Result<(), String> {
    if fake() {
        return Ok(());
    }
    match &app.program {
        #[cfg(target_os = "macos")]
        Some(p) => std::process::Command::new("open").arg(p).spawn().map(|_| ()).map_err(|e| format!("Could not open {title}: {e}")),
        #[cfg(not(target_os = "macos"))]
        Some(p) => std::process::Command::new(p).spawn().map(|_| ()).map_err(|e| format!("Could not open {title}: {e}")),
        None => Err(format!("Could not find where {title} is installed. Open it from the Start menu.")),
    }
}

/// Is `latest` newer than `installed`? Compares number by number: 1.10.0 > 1.9.2.
pub fn is_newer(latest: &str, installed: &str) -> bool {
    let parts = |v: &str| -> Vec<u64> { v.trim_start_matches(['v', 'V']).split(['.', '-', '+']).map(|p| p.parse().unwrap_or(0)).collect() };
    let (a, b) = (parts(latest), parts(installed));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y {
            return x > y;
        }
    }
    false
}

// ---- download ------------------------------------------------------------------------------------

fn download(asset: &Asset, step: &dyn Fn(Step)) -> Result<PathBuf, String> {
    step(Step::Downloading(0.0));
    let folder = std::env::temp_dir().join("grove-downloads");
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let path = folder.join(&asset.name);
    let failed = || "The download failed. Check your internet connection.".to_string();
    let mut resp = ureq::get(&asset.browser_download_url).header("User-Agent", concat!("grove/", env!("CARGO_PKG_VERSION"))).call().map_err(|_| failed())?;
    let total = resp.headers().get("Content-Length").and_then(|v| v.to_str().ok()?.parse::<u64>().ok()).unwrap_or(asset.size);
    let mut reader = resp.body_mut().with_config().limit(4 * 1024 * 1024 * 1024).reader();
    let mut out = std::fs::File::create(&path).map_err(|e| e.to_string())?;
    let mut sha = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    let mut done = 0u64;
    loop {
        let n = reader.read(&mut buf).map_err(|_| failed())?;
        if n == 0 {
            break;
        }
        std::io::Write::write_all(&mut out, &buf[..n]).map_err(|e| e.to_string())?;
        sha.update(&buf[..n]);
        done += n as u64;
        if total > 0 {
            step(Step::Downloading((done as f32 / total as f32).min(1.0)));
        }
    }
    drop(out);
    if let Some(want) = asset.digest.as_deref().and_then(|d| d.strip_prefix("sha256:")) {
        if !sha.hex().eq_ignore_ascii_case(want) {
            let _ = std::fs::remove_file(&path);
            return Err("The download did not match its checksum, so it was not installed.".into());
        }
    }
    Ok(path)
}

/// SHA-256, small and dependency-free, for checking downloads against GitHub's digest.
struct Sha256 {
    h: [u32; 8],
    buf: Vec<u8>,
    len: u64,
}

impl Sha256 {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3,
        0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13,
        0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208,
        0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];

    fn new() -> Self {
        Self { h: [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19], buf: Vec::with_capacity(64), len: 0 }
    }

    fn update(&mut self, mut data: &[u8]) {
        self.len += data.len() as u64;
        if !self.buf.is_empty() {
            let take = (64 - self.buf.len()).min(data.len());
            self.buf.extend_from_slice(&data[..take]);
            data = &data[take..];
            if self.buf.len() == 64 {
                let block: [u8; 64] = self.buf[..].try_into().unwrap();
                self.block(&block);
                self.buf.clear();
            }
        }
        while data.len() >= 64 {
            self.block(data[..64].try_into().unwrap());
            data = &data[64..];
        }
        self.buf.extend_from_slice(data);
    }

    fn block(&mut self, b: &[u8; 64]) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([b[4 * i], b[4 * i + 1], b[4 * i + 2], b[4 * i + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let mut v = self.h;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7].wrapping_add(s1).wrapping_add(ch).wrapping_add(Self::K[i]).wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            let t2 = s0.wrapping_add(maj);
            v = [t1.wrapping_add(t2), v[0], v[1], v[2], v[3].wrapping_add(t1), v[4], v[5], v[6]];
        }
        for (h, x) in self.h.iter_mut().zip(v) {
            *h = h.wrapping_add(x);
        }
    }

    fn hex(mut self) -> String {
        let bits = self.len * 8;
        self.update(&[0x80]);
        while self.buf.len() != 56 {
            self.update(&[0]);
        }
        self.update(&bits.to_be_bytes());
        self.h.iter().map(|x| format!("{x:08x}")).collect()
    }
}

// ---- running installers --------------------------------------------------------------------------

fn run_installer(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        windows::run_installer(path)
    }
    #[cfg(target_os = "macos")]
    {
        mac::run_installer(path)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = path;
        Err("Installing apps from Grove isn't ready on this computer yet.".into())
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use std::process::Command;

    const BUNDLE_PREFIX: &str = "io.github.webhookstudios.";

    fn folders() -> Vec<PathBuf> {
        let mut v = vec![PathBuf::from("/Applications")];
        if let Some(home) = dirs::home_dir() {
            v.push(home.join("Applications"));
        }
        v
    }

    /// (bundle id, version) from an app's Info.plist.
    fn bundle_info(app: &Path) -> Option<(String, String)> {
        let dict = plist::Value::from_file(app.join("Contents/Info.plist")).ok()?.into_dictionary()?;
        let id = dict.get("CFBundleIdentifier")?.as_string()?.to_string();
        let version = dict.get("CFBundleShortVersionString").or_else(|| dict.get("CFBundleVersion")).and_then(|v| v.as_string()).unwrap_or_default().to_string();
        Some((id, version))
    }

    pub fn installed(titles: &[(String, String)]) -> HashMap<String, Installed> {
        let mut out = HashMap::new();
        for folder in folders() {
            let Ok(entries) = std::fs::read_dir(&folder) else { continue };
            for path in entries.flatten().map(|e| e.path()) {
                if path.extension().is_none_or(|e| e != "app") {
                    continue;
                }
                let Some((id, version)) = bundle_info(&path) else { continue };
                let Some(name) = id.strip_prefix(BUNDLE_PREFIX) else { continue };
                let Some((repo, _)) = titles.iter().find(|(_, t)| t.eq_ignore_ascii_case(name)) else { continue };
                out.entry(repo.clone()).or_insert(Installed { version, uninstall: path.display().to_string(), quiet_uninstall: None, program: Some(path) });
            }
        }
        out
    }

    /// Opens the disk image out of sight, copies the app into Applications (replacing an older
    /// copy), and closes the image again.
    pub fn run_installer(dmg: &Path) -> Result<(), String> {
        let mount = std::env::temp_dir().join(format!("grove-mount-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&mount);
        let ok = Command::new("hdiutil")
            .args(["attach", "-nobrowse", "-noautoopen", "-noverify", "-quiet", "-mountpoint"])
            .arg(&mount)
            .arg(dmg)
            .status()
            .map_err(|e| format!("Could not open the disk image: {e}"))?;
        if !ok.success() {
            return Err("Could not open the disk image.".into());
        }
        let result = copy_app(&mount);
        let _ = Command::new("hdiutil").args(["detach", "-quiet", "-force"]).arg(&mount).status();
        let _ = std::fs::remove_dir(&mount);
        result
    }

    fn copy_app(mount: &Path) -> Result<(), String> {
        let app = std::fs::read_dir(mount)
            .map_err(|e| e.to_string())?
            .flatten()
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|e| e == "app") && !p.is_symlink())
            .ok_or("The disk image has no app in it.")?;
        let name = app.file_name().unwrap().to_owned();
        // The shared Applications folder when this user can write to it (admins can), else their own.
        let shared = PathBuf::from("/Applications");
        let folder = if writable(&shared) { shared } else { dirs::home_dir().ok_or("No home folder.")?.join("Applications") };
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let dest = folder.join(&name);
        // Copy next to the old app first, then swap, so a failed copy leaves the old one working.
        let fresh = folder.join(format!(".{}.grove-new", name.to_string_lossy()));
        let _ = std::fs::remove_dir_all(&fresh);
        let copied = Command::new("ditto").arg(&app).arg(&fresh).status().map_err(|e| format!("Could not copy the app: {e}"))?;
        if !copied.success() {
            let _ = std::fs::remove_dir_all(&fresh);
            return Err("Could not copy the app into Applications.".into());
        }
        if dest.exists() {
            to_trash(&dest)?;
        }
        std::fs::rename(&fresh, &dest).map_err(|e| format!("Could not put the app in Applications: {e}"))
    }

    fn writable(dir: &Path) -> bool {
        let probe = dir.join(format!(".grove-write-test-{}", std::process::id()));
        let ok = std::fs::write(&probe, b"").is_ok();
        let _ = std::fs::remove_file(&probe);
        ok
    }

    /// Moves an app to the Trash, like dragging it there in Finder.
    fn to_trash(app: &Path) -> Result<(), String> {
        let trash = dirs::home_dir().ok_or("No home folder.")?.join(".Trash");
        let _ = std::fs::create_dir_all(&trash);
        let stem = app.file_stem().unwrap_or_default().to_string_lossy().to_string();
        let mut target = trash.join(app.file_name().unwrap_or_default());
        let mut n = 2;
        while target.exists() {
            target = trash.join(format!("{stem} {n}.app"));
            n += 1;
        }
        if std::fs::rename(app, &target).is_ok() {
            return Ok(());
        }
        // A different disk than the Trash: remove it instead.
        std::fs::remove_dir_all(app).map_err(|e| format!("Could not remove the app: {e}"))
    }

    pub fn uninstall(app: &Installed) -> Result<(), String> {
        let path = app.program.clone().ok_or("Could not find the app.")?;
        to_trash(&path)
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::os::windows::process::CommandExt;
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY};

    const NO_WINDOW: u32 = 0x0800_0000;
    const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";

    /// Reads the uninstall list (this user's first, then the computer's) for apps made by
    /// webhookstudios whose name is one of `titles`.
    pub fn installed(titles: &[(String, String)]) -> HashMap<String, Installed> {
        let mut out = HashMap::new();
        let roots = [
            (HKEY_CURRENT_USER, KEY_READ),
            (HKEY_LOCAL_MACHINE, KEY_READ | KEY_WOW64_64KEY),
            (HKEY_LOCAL_MACHINE, KEY_READ | KEY_WOW64_32KEY),
        ];
        for (root, flags) in roots {
            let Ok(list) = RegKey::predef(root).open_subkey_with_flags(UNINSTALL, flags) else { continue };
            for name in list.enum_keys().flatten() {
                let Ok(key) = list.open_subkey_with_flags(&name, flags) else { continue };
                let get = |v: &str| key.get_value::<String, _>(v).ok().filter(|s| !s.trim().is_empty());
                let (Some(display), Some(publisher)) = (get("DisplayName"), get("Publisher")) else { continue };
                if !publisher.to_lowercase().replace(' ', "").contains("webhookstudios") {
                    continue;
                }
                let Some((repo, title)) = titles.iter().find(|(_, t)| names_match(&display, t)) else { continue };
                if out.contains_key(repo) {
                    continue;
                }
                let location = get("InstallLocation").map(PathBuf::from).or_else(|| install_dir_of(title));
                let program = get("DisplayIcon")
                    .map(|i| PathBuf::from(i.split(',').next().unwrap_or("").trim_matches('"')))
                    .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) && p.exists())
                    .or_else(|| location.as_deref().and_then(|d| find_program(d, repo, title)));
                out.insert(
                    repo.clone(),
                    Installed { version: get("DisplayVersion").unwrap_or_default(), uninstall: get("UninstallString").unwrap_or_default(), quiet_uninstall: get("QuietUninstallString"), program },
                );
            }
        }
        out
    }

    /// "Leaf", "Leaf version 2.0.1" and "Leaf 2.0.1" all name Leaf; "Leafy" doesn't.
    fn names_match(display: &str, title: &str) -> bool {
        let d = display.trim();
        d.eq_ignore_ascii_case(title) || (d.len() > title.len() && d[..title.len()].eq_ignore_ascii_case(title) && d.as_bytes()[title.len()] == b' ')
    }

    /// The office apps' installers note their folder in Software\<App>\InstallDir.
    fn install_dir_of(title: &str) -> Option<PathBuf> {
        for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
            if let Ok(k) = RegKey::predef(root).open_subkey(format!(r"Software\{title}")) {
                if let Ok(d) = k.get_value::<String, _>("InstallDir") {
                    return Some(PathBuf::from(d));
                }
            }
        }
        None
    }

    fn find_program(dir: &Path, repo: &str, title: &str) -> Option<PathBuf> {
        let entries: Vec<PathBuf> = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).collect();
        entries.into_iter().find(|p| {
            let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) && (stem.eq_ignore_ascii_case(repo) || stem.eq_ignore_ascii_case(title))
        })
    }

    pub fn run_installer(path: &Path) -> Result<(), String> {
        let is_msi = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("msi"));
        let status = if is_msi {
            std::process::Command::new("msiexec")
                .arg("/i")
                .arg(path)
                .args(["/qn", "/norestart", "ALLUSERS=2", "MSIINSTALLPERUSER=1"])
                .creation_flags(NO_WINDOW)
                .status()
        } else {
            std::process::Command::new(path).args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/SP-", "/CLOSEAPPLICATIONS"]).creation_flags(NO_WINDOW).status()
        }
        .map_err(|e| format!("Could not start the installer: {e}"))?;
        match status.code() {
            Some(0) | Some(3010) => Ok(()),
            Some(1602) | Some(5) => Err("The install was cancelled.".into()),
            Some(1618) => Err("Another install is running. Try again when it finishes.".into()),
            Some(code) => Err(format!("The installer stopped with error {code}. If the app is open, close it and try again.")),
            None => Err("The installer stopped.".into()),
        }
    }

    pub fn uninstall(app: &Installed) -> Result<(), String> {
        let cmd = app.quiet_uninstall.clone().unwrap_or_else(|| app.uninstall.clone());
        if cmd.trim().is_empty() {
            return Err("Windows has no way recorded to remove this app.".into());
        }
        let lower = cmd.to_lowercase();
        let status = if lower.contains("msiexec") {
            // "MsiExec.exe /I{GUID}" or "/X{GUID}": remove it quietly.
            let code = cmd.find('{').map(|i| cmd[i..].split_whitespace().next().unwrap_or("").to_string()).unwrap_or_default();
            if code.is_empty() {
                return Err("Windows has no way recorded to remove this app.".into());
            }
            std::process::Command::new("msiexec").args(["/x", &code, "/qn", "/norestart"]).creation_flags(NO_WINDOW).status()
        } else {
            let (program, rest) = split_command(&cmd);
            let mut c = std::process::Command::new(program);
            c.args(rest.split_whitespace());
            if app.quiet_uninstall.is_none() {
                c.args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]);
            }
            c.creation_flags(NO_WINDOW).status()
        }
        .map_err(|e| format!("Could not start the uninstaller: {e}"))?;
        match status.code() {
            Some(0) | Some(3010) => {
                // A setup program's uninstaller (unins000.exe) hands over to a copy of itself and
                // returns at once; it deletes itself when it's done, so wait for that.
                if !lower.contains("msiexec") {
                    let (program, _) = split_command(&cmd);
                    let program = PathBuf::from(program);
                    let start = std::time::Instant::now();
                    while program.exists() && start.elapsed() < std::time::Duration::from_secs(180) {
                        std::thread::sleep(std::time::Duration::from_millis(500));
                    }
                    if program.exists() {
                        return Err("Removing the app is taking too long. It may still finish on its own.".into());
                    }
                }
                Ok(())
            }
            Some(code) => Err(format!("The app could not be removed (error {code}). If it is open, close it and try again.")),
            None => Err("The uninstaller stopped.".into()),
        }
    }

    /// `"C:\Program Files\X\unins000.exe" /SILENT` → (program, rest).
    fn split_command(cmd: &str) -> (String, String) {
        let cmd = cmd.trim();
        if let Some(rest) = cmd.strip_prefix('"') {
            if let Some(end) = rest.find('"') {
                return (rest[..end].to_string(), rest[end + 1..].trim().to_string());
            }
        }
        match cmd.find(".exe") {
            Some(i) => (cmd[..i + 4].to_string(), cmd[i + 4..].trim().to_string()),
            None => (cmd.to_string(), String::new()),
        }
    }
}

// ---- the pretend installer ---------------------------------------------------------------------

mod fake_store {
    use std::collections::HashMap;

    fn path() -> std::path::PathBuf {
        crate::catalog::data_dir().join("pretend-installed.json")
    }

    pub fn load() -> HashMap<String, String> {
        std::fs::read(path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn set(repo: &str, version: Option<&str>) {
        let mut all = load();
        match version {
            Some(v) => all.insert(repo.to_string(), v.to_string()),
            None => all.remove(repo),
        };
        let _ = std::fs::create_dir_all(path().parent().unwrap());
        let _ = std::fs::write(path(), serde_json::to_vec_pretty(&all).unwrap_or_default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number() {
        assert!(is_newer("1.10.0", "1.9.2"));
        assert!(is_newer("2.0.1", "2.0.0"));
        assert!(!is_newer("1.0.0", "1.0.0"));
        assert!(!is_newer("1.0.0", "1.0.0-1"));
        assert!(!is_newer("1.4.0", "1.4.1"));
        assert!(is_newer("v1.2", "1.1.9"));
    }

    #[test]
    fn sha256_matches_known_values() {
        let mut s = Sha256::new();
        s.update(b"abc");
        assert_eq!(s.hex(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        let mut s = Sha256::new();
        for _ in 0..1000 {
            s.update(&[b'a'; 1000]);
        }
        assert_eq!(s.hex(), "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0");
    }
}
