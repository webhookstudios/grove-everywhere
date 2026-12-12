//! How the Discover page arranges the apps: groups, kinds, one-line pitches, the apps that are
//! still being made ("Coming later") and the order the Spotlight goes through. The same list as
//! the Linux Grove's grove/shelf.py; keep the two in step.
//!
//! GitHub still decides what can be installed: an app on a shelf shows up once its latest
//! release has a download for this computer.

pub struct Shelf {
    pub repo: &'static str,
    pub name: &'static str,
    pub kind: &'static str,
    pub pitch: &'static str,
    pub later: bool,
}

const fn app(repo: &'static str, name: &'static str, kind: &'static str, pitch: &'static str) -> Shelf {
    Shelf { repo, name, kind, pitch, later: false }
}

const fn later(repo: &'static str, name: &'static str, kind: &'static str, pitch: &'static str) -> Shelf {
    Shelf { repo, name, kind, pitch, later: true }
}

pub const GROUPS: &[(&str, &[Shelf])] = &[
    ("For work and school", &[
        app("quill", "Quill", "Documents", "Write anything, from a letter to a book. Templates, drag-in blocks and the files you already have."),
        app("plot", "Plot", "Spreadsheets", "Budgets, gradebooks and invoices, with formulas that explain themselves and charts that keep up."),
        app("dais", "Dais", "Slides", "Slides for talks, lessons and pitches. Ten designs, charts from your numbers, and a recording of your talk."),
        app("folio", "Folio", "PDFs", "Read, mark up, fill in and sign PDFs, all on this computer without uploading anything."),
        app("leaf", "Leaf", "Notes", "Sticky notes that live on your desktop, in seven colors."),
    ]),
    ("For making things", &[
        app("current", "Current", "Video", "Make a video from a ready-made template, with titles, transitions, effects and music."),
        later("fathom", "Fathom", "Pro video", "Professional video editing, frame by frame, with color grading and a full audio mix."),
        later("glint", "Glint", "Photos", "Sort, fix and finish your photos. Your originals are never changed."),
        later("bramble", "Bramble", "Design", "Posters, posts and pictures, from a blank page or a template."),
        app("thrum", "Thrum", "Audio", "Record, clean up and edit sound, with effects you hear as you change them."),
        later("rustle", "Rustle", "Music making", "Make music with loops, beats and instruments."),
    ]),
    ("For every day", &[
        app("fireside", "Fireside", "Media player", "Videos, music, streams and free live TV, with folders shown as thumbnails."),
        app("finch", "Finch", "Podcasts", "Podcasts and internet radio, with offline downloads and an Up Next list."),
        app("cocoon", "Cocoon", "File converter", "Convert videos, music, pictures, documents and PDFs, all at once and all on this computer."),
        app("fleece", "Fleece", "Local AI", "Chat with AI models that run on your own computer, or write code with an assistant."),
    ]),
];

/// Apps that aren't on a shelf but get their own name, kind and icon where they show up under
/// "More apps" (on the computers they have a download for).
pub const MORE: &[Shelf] = &[
    app("sheaf", "Sheaf", "Window tabs", "Tab groups for any window. Put windows from different apps into one slot with a tab bar."),
];

/// The order the Spotlight goes through; apps not out for this computer are skipped.
pub const SPOTLIGHT: &[&str] = &["quill", "plot", "dais", "folio", "thrum", "fireside", "cocoon", "finch", "current"];
/// Apps still being made that the Spotlight shows as "Coming later".
pub const SPOTLIGHT_LATER: &[&str] = &["fathom", "glint"];

pub fn find(repo: &str) -> Option<&'static Shelf> {
    GROUPS.iter().flat_map(|(_, items)| items.iter()).chain(MORE).find(|s| s.repo == repo)
}

/// Is the app on one of the Discover shelves (rather than under "More apps")?
pub fn on_shelf(repo: &str) -> bool {
    GROUPS.iter().flat_map(|(_, items)| items.iter()).any(|s| s.repo == repo)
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

/// A preview of the app for its card and the Spotlight (640×400).
pub fn picture(repo: &str) -> Option<&'static [u8]> {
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
