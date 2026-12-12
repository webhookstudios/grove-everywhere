//! How the Discover page arranges the apps: groups, kinds, one-line pitches, the apps that are
//! still being made ("Coming later") and the order the Spotlight goes through. The list lives on
//! the website (grove/shelf.json) and is shared with the Linux Grove, so a new app reaches every
//! Grove without a new release; assets/shelf.json is the built-in copy for when it can't be read.
//!
//! GitHub still decides what can be installed: an app on a shelf shows up once its latest
//! release has a download for this computer.

use std::collections::HashMap;
use std::sync::{Mutex, RwLock};

use serde::Deserialize;

#[derive(Debug)]
pub struct Shelf {
    pub repo: &'static str,
    pub name: &'static str,
    pub kind: &'static str,
    pub pitch: &'static str,
    pub later: bool,
}

/// The whole Discover list: from the website's grove/shelf.json (shared with the Linux Grove),
/// as last saved, or the copy built into Grove.
pub struct Data {
    pub groups: Vec<(&'static str, Vec<Shelf>)>,
    /// Apps that aren't on a shelf but get a name, kind and icon under "More apps".
    pub more: Vec<Shelf>,
    /// The order the Spotlight goes through; apps not out for this computer are skipped.
    pub spotlight: Vec<&'static str>,
    /// Apps still being made that the Spotlight shows as "Coming later".
    pub spotlight_later: Vec<&'static str>,
}

#[derive(Deserialize)]
struct RawFile {
    version: u32,
    groups: Vec<RawGroup>,
    #[serde(default)]
    more: Vec<RawApp>,
    #[serde(default)]
    spotlight: Vec<String>,
    #[serde(default)]
    spotlight_later: Vec<String>,
}

#[derive(Deserialize)]
struct RawGroup {
    title: String,
    apps: Vec<RawApp>,
}

#[derive(Deserialize)]
struct RawApp {
    repo: String,
    name: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    pitch: String,
    #[serde(default)]
    later: bool,
}

const SITE: &str = "https://webhookstudioapps.netlify.app";
const BUILT_IN: &str = include_str!("../assets/shelf.json");

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

fn shelf(a: RawApp) -> Shelf {
    Shelf { repo: leak(a.repo), name: leak(a.name), kind: leak(if a.kind.is_empty() { "App".into() } else { a.kind }), pitch: leak(a.pitch), later: a.later }
}

/// Reads a shelf file. The list is loaded a few times per run at most, so its text is simply
/// kept for the life of the program.
fn parse(text: &str) -> Option<&'static Data> {
    let raw: RawFile = serde_json::from_str(text).ok()?;
    if raw.version != 1 || raw.groups.is_empty() {
        return None;
    }
    Some(Box::leak(Box::new(Data {
        groups: raw.groups.into_iter().map(|g| (leak(g.title), g.apps.into_iter().map(shelf).collect())).collect(),
        more: raw.more.into_iter().map(shelf).collect(),
        spotlight: raw.spotlight.into_iter().map(leak).collect(),
        spotlight_later: raw.spotlight_later.into_iter().map(leak).collect(),
    })))
}

static CURRENT: RwLock<Option<&'static Data>> = RwLock::new(None);

fn saved_path() -> std::path::PathBuf {
    crate::catalog::data_dir().join("shelf.json")
}

/// The newest list Grove has.
pub fn data() -> &'static Data {
    if let Some(d) = *CURRENT.read().unwrap() {
        return d;
    }
    let d = std::fs::read_to_string(saved_path()).ok().and_then(|t| parse(&t)).or_else(|| parse(BUILT_IN)).expect("the built-in shelf.json reads");
    *CURRENT.write().unwrap() = Some(d);
    d
}

/// Fetches the website's list (call it from a worker thread) and the card pictures of apps Grove
/// doesn't ship with. Any problem leaves the saved or built-in list in place.
pub fn refresh() {
    let url = std::env::var("GROVE_SHELF_URL").unwrap_or_else(|_| format!("{SITE}/grove/shelf.json"));
    let text = if let Some(path) = url.strip_prefix("file://") {
        std::fs::read_to_string(path).ok()
    } else {
        ureq::get(&url).header("User-Agent", concat!("grove/", env!("CARGO_PKG_VERSION"))).call().ok().and_then(|mut r| r.body_mut().read_to_string().ok())
    };
    let Some(text) = text else { return };
    let Some(d) = parse(&text) else { return };
    let path = saved_path();
    let _ = std::fs::create_dir_all(path.parent().unwrap());
    let _ = std::fs::write(&path, &text);
    *CURRENT.write().unwrap() = Some(d);
    for s in d.groups.iter().flat_map(|(_, v)| v.iter()).chain(d.more.iter()) {
        if built_in_picture(s.repo).is_none() && !picture_path(s.repo).exists() {
            if let Ok(mut r) = ureq::get(&format!("{SITE}/grove/pictures/{}.jpg", s.repo)).call() {
                if r.status() == 200 {
                    if let Ok(bytes) = r.body_mut().read_to_vec() {
                        let _ = std::fs::create_dir_all(picture_path(s.repo).parent().unwrap());
                        let _ = std::fs::write(picture_path(s.repo), bytes);
                    }
                }
            }
        }
    }
}

pub fn groups() -> &'static [(&'static str, Vec<Shelf>)] {
    &data().groups
}

pub fn find(repo: &str) -> Option<&'static Shelf> {
    let d = data();
    d.groups.iter().flat_map(|(_, items)| items.iter()).chain(d.more.iter()).find(|s| s.repo == repo)
}

/// Is the app on one of the Discover shelves (rather than under "More apps")?
pub fn on_shelf(repo: &str) -> bool {
    data().groups.iter().flat_map(|(_, items)| items.iter()).any(|s| s.repo == repo)
}

fn picture_path(repo: &str) -> std::path::PathBuf {
    crate::catalog::data_dir().join("pictures").join(format!("{repo}.jpg"))
}

/// A preview of the app for its card and the Spotlight (640×400): built in, or fetched from the
/// website for apps added since this Grove was made.
pub fn picture(repo: &str) -> Option<&'static [u8]> {
    if let Some(b) = built_in_picture(repo) {
        return Some(b);
    }
    static LOADED: Mutex<Option<HashMap<String, &'static [u8]>>> = Mutex::new(None);
    let mut loaded = LOADED.lock().unwrap();
    let map = loaded.get_or_insert_with(HashMap::new);
    if let Some(b) = map.get(repo) {
        return Some(b);
    }
    let bytes: &'static [u8] = Box::leak(std::fs::read(picture_path(repo)).ok()?.into_boxed_slice());
    map.insert(repo.to_string(), bytes);
    Some(bytes)
}

/// The app's icon, bundled so it shows before anything is downloaded.
pub fn icon(repo: &str) -> Option<&'static [u8]> {
    Some(match repo {
        "bramble" => include_bytes!("../assets/icons/bramble.svg"),
        "cocoon" => include_bytes!("../assets/icons/cocoon.svg"),
        "current" => include_bytes!("../assets/icons/current.svg"),
        "dais" => include_bytes!("../assets/icons/dais.svg"),
        "fathom" => include_bytes!("../assets/icons/fathom.svg"),
        "finch" => include_bytes!("../assets/icons/finch.svg"),
        "fireside" => include_bytes!("../assets/icons/fireside.svg"),
        "fleece" => include_bytes!("../assets/icons/fleece.svg"),
        "folio" => include_bytes!("../assets/icons/folio.svg"),
        "glint" => include_bytes!("../assets/icons/glint.svg"),
        "grove" => include_bytes!("../assets/icons/grove.svg"),
        "leaf" => include_bytes!("../assets/icons/leaf.svg"),
        "plot" => include_bytes!("../assets/icons/plot.svg"),
        "quill" => include_bytes!("../assets/icons/quill.svg"),
        "rustle" => include_bytes!("../assets/icons/rustle.svg"),
        "sheaf" => include_bytes!("../assets/icons/sheaf.svg"),
        "thrum" => include_bytes!("../assets/icons/thrum.svg"),
        _ => return None,
    })
}

fn built_in_picture(repo: &str) -> Option<&'static [u8]> {
    Some(match repo {
        "bramble" => include_bytes!("../assets/shots/bramble.jpg"),
        "cocoon" => include_bytes!("../assets/shots/cocoon.jpg"),
        "current" => include_bytes!("../assets/shots/current.jpg"),
        "dais" => include_bytes!("../assets/shots/dais.jpg"),
        "fathom" => include_bytes!("../assets/shots/fathom.jpg"),
        "finch" => include_bytes!("../assets/shots/finch.jpg"),
        "fireside" => include_bytes!("../assets/shots/fireside.jpg"),
        "fleece" => include_bytes!("../assets/shots/fleece.jpg"),
        "folio" => include_bytes!("../assets/shots/folio.jpg"),
        "glint" => include_bytes!("../assets/shots/glint.jpg"),
        "leaf" => include_bytes!("../assets/shots/leaf.jpg"),
        "plot" => include_bytes!("../assets/shots/plot.jpg"),
        "quill" => include_bytes!("../assets/shots/quill.jpg"),
        "rustle" => include_bytes!("../assets/shots/rustle.jpg"),
        "thrum" => include_bytes!("../assets/shots/thrum.jpg"),
        _ => return None,
    })
}
