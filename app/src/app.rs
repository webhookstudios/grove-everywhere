//! The Grove window: Discover (Spotlight, picture cards by group), Installed and Updates, and a
//! details window for each app. Phase 1: the buttons open the app's download; installing,
//! updating and removing from inside Grove come next.

use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use egui::{Align, Color32, CornerRadius, FontId, Layout, Margin, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2};
use sedge_kit::{Palette, icons, mix};

use crate::catalog::{App, Client, System};
use crate::settings::Settings;
use crate::shelf::{self, Shelf};

const ROTATE: Duration = Duration::from_secs(7);
const CARD_W: f32 = 158.0;
const CARD_GAP: f32 = 12.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Discover,
    Installed,
    Updates,
}

enum Loaded {
    Done(Result<Vec<App>, String>, bool),
}

/// One Spotlight slide: an app that's out here, or one still being made.
struct Slide {
    shelf: &'static Shelf,
    app: Option<usize>,
}

pub struct GroveApp {
    system: System,
    client: Arc<Client>,
    apps: Vec<App>,
    loading: bool,
    error: Option<String>,
    stale: bool,
    rx: Option<mpsc::Receiver<Loaded>>,
    page: Page,
    search: String,
    searching: bool,
    settings: Settings,
    palette: Option<Palette>,
    spot: usize,
    spot_since: Instant,
    /// Someone picked a Spotlight app: it stays until they pick another or close Grove.
    spot_pinned: bool,
    details: Option<Details>,
    started: bool,
}

enum Details {
    App(usize),
    Later(&'static Shelf),
}

impl GroveApp {
    pub fn new() -> Self {
        Self {
            system: System::current(),
            client: Arc::new(Client::new()),
            apps: Vec::new(),
            loading: false,
            error: None,
            stale: false,
            rx: None,
            page: Page::Discover,
            search: String::new(),
            searching: false,
            settings: Settings::load(),
            palette: None,
            spot: 0,
            spot_since: Instant::now(),
            spot_pinned: false,
            details: None,
            started: false,
        }
    }

    /// First frame: fonts, picture loaders and the first look at GitHub.
    fn start(&mut self, ctx: &egui::Context) {
        egui_extras::install_image_loaders(ctx);
        sedge_kit::install_fonts(ctx);
        self.started = true;
        self.reload(ctx);
    }

    /// True while the list is still being fetched (for the screenshot tool).
    pub fn is_loading(&self) -> bool {
        !self.started || self.loading
    }

    /// For the screenshot tool: which page to show and which details to open.
    pub fn show_page(&mut self, page: &str) {
        self.page = match page {
            "installed" => Page::Installed,
            "updates" => Page::Updates,
            _ => Page::Discover,
        };
    }

    pub fn open_details(&mut self, repo: &str) {
        self.details = match self.find(repo) {
            Some(i) => Some(Details::App(i)),
            None => shelf::find(repo).map(Details::Later),
        };
    }

    pub fn set_search(&mut self, q: &str) {
        self.searching = !q.is_empty();
        self.search = q.to_string();
    }

    fn reload(&mut self, ctx: &egui::Context) {
        if self.loading {
            return;
        }
        self.loading = true;
        let (tx, rx) = mpsc::channel();
        let client = self.client.clone();
        let system = self.system;
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = client.catalog(system);
            let stale = client.stale.swap(false, std::sync::atomic::Ordering::Relaxed);
            let _ = tx.send(Loaded::Done(result, stale));
            ctx.request_repaint();
        });
        self.rx = Some(rx);
    }

    fn poll(&mut self) {
        let Some(rx) = &self.rx else { return };
        if let Ok(Loaded::Done(result, stale)) = rx.try_recv() {
            self.loading = false;
            self.rx = None;
            self.stale = stale;
            match result {
                Ok(apps) => {
                    self.apps = apps;
                    self.error = None;
                }
                Err(e) => self.error = Some(e),
            }
        }
    }

    fn apply_theme(&mut self, ctx: &egui::Context) {
        let dark = ctx.system_theme().map(|t| t == egui::Theme::Dark).unwrap_or(false);
        let p = Palette::resolve(&self.settings.theme, &self.settings.scheme, &self.settings.accent, dark);
        if self.palette != Some(p) {
            sedge_kit::apply(ctx, &p);
            crisp_text(ctx);
            self.palette = Some(p);
        }
    }

    fn find(&self, repo: &str) -> Option<usize> {
        self.apps.iter().position(|a| a.repo == repo)
    }

    fn slides(&self) -> Vec<Slide> {
        let mut out: Vec<Slide> = shelf::SPOTLIGHT
            .iter()
            .filter_map(|r| Some(Slide { shelf: shelf::find(r)?, app: Some(self.find(r)?) }))
            .collect();
        out.extend(shelf::SPOTLIGHT_LATER.iter().filter(|r| self.find(r).is_none()).filter_map(|r| Some(Slide { shelf: shelf::find(r)?, app: None })));
        out
    }

    pub fn frame(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        if !self.started {
            self.start(&ctx);
        }
        self.poll();
        self.apply_theme(&ctx);
        let p = sedge_kit::palette(&ctx);

        egui::Panel::top("grove-header")
            .frame(egui::Frame::new().fill(p.header_bg).inner_margin(Margin::symmetric(10, 8)))
            .show(ui, |ui| self.header(ui));
        if self.searching {
            egui::Panel::top("grove-search").frame(egui::Frame::new().fill(p.header_bg).inner_margin(Margin::symmetric(10, 6))).show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    let edit = egui::TextEdit::singleline(&mut self.search).hint_text("Search apps").desired_width(420.0);
                    let r = ui.add(edit);
                    if !r.has_focus() && self.search.is_empty() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        self.searching = false;
                    }
                    r.request_focus();
                });
            });
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(p.window_bg)).show(ui, |ui| {
            if self.apps.is_empty() && self.loading {
                centered(ui, |ui| {
                    ui.add(egui::Spinner::new().size(36.0));
                    ui.label("Checking GitHub…");
                });
                return;
            }
            if self.apps.is_empty() {
                if let Some(err) = self.error.clone() {
                    centered(ui, |ui| {
                        ui.label(RichText::new(icons::WIFI_SLASH).size(48.0).color(p.muted));
                        ui.label(sedge_kit::display("Could not load the library", 22.0));
                        ui.label(RichText::new(err).color(p.muted));
                        if sedge_kit::suggested_button(ui, "Try again").clicked() {
                            self.reload(&ctx);
                        }
                    });
                    return;
                }
            }
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                let width = ui.available_width().min(1100.0);
                let side = ((ui.available_width() - width) / 2.0).max(0.0);
                egui::Frame::new().inner_margin(Margin { left: (side + 22.0) as i8, right: (side + 22.0) as i8, top: 18, bottom: 24 }).show(ui, |ui| {
                    ui.set_width(width - 44.0);
                    if self.stale {
                        ui.label(RichText::new("You are offline, so this list may be out of date.").color(p.muted));
                        ui.add_space(8.0);
                    }
                    if self.page == Page::Discover && self.search.trim().is_empty() {
                        self.discover(ui);
                    } else {
                        self.list(ui);
                    }
                });
            });
        });
        self.details_window(&ctx);
        if self.page == Page::Discover && !self.spot_pinned {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }

    fn header(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            let busy = self.loading;
            if sedge_kit::icon_button_sized(ui, icons::ARROWS_CLOCKWISE, "Check for updates", 18.0, !busy, Some("checking now")).clicked() {
                self.reload(&ctx);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let menu = sedge_kit::icon_button(ui, icons::LIST, "Main menu");
                egui::Popup::menu(&menu).show(|ui| {
                    let s = &mut self.settings;
                    if sedge_kit::theme_picker(ui, &mut s.theme, &mut s.scheme, &mut s.accent).changed {
                        s.save();
                    }
                    ui.separator();
                    ui.label(RichText::new(format!("Grove {} for {}", env!("CARGO_PKG_VERSION"), self.system.name())).small());
                    ui.hyperlink_to("webhookstudios on GitHub", format!("https://github.com/{}", crate::catalog::OWNER));
                });
                if sedge_kit::icon_button(ui, icons::MAGNIFYING_GLASS, "Search apps").clicked() {
                    self.searching = !self.searching;
                    if !self.searching {
                        self.search.clear();
                    }
                }
                // The page switcher, centered in the space left.
                let left = ui.available_width();
                ui.allocate_ui_with_layout(Vec2::new(left, 32.0), Layout::centered_and_justified(egui::Direction::LeftToRight), |ui| {
                    ui.horizontal(|ui| {
                        let total = 3.0 * 104.0;
                        ui.add_space(((left - total) / 2.0 - 40.0).max(0.0));
                        for (page, label) in [(Page::Discover, "Discover"), (Page::Installed, "Installed"), (Page::Updates, "Updates")] {
                            let on = self.page == page;
                            let b = egui::Button::new(RichText::new(label).strong()).selected(on).min_size(Vec2::new(100.0, 30.0)).corner_radius(CornerRadius::same(9));
                            if ui.add(b).clicked() {
                                self.page = page;
                            }
                        }
                    });
                });
            });
        });
    }

    // ---- Discover ---------------------------------------------------------------------------

    fn discover(&mut self, ui: &mut Ui) {
        let slides = self.slides();
        if !slides.is_empty() {
            self.spotlight(ui, &slides);
            ui.add_space(14.0);
        }
        for (title, items) in shelf::GROUPS {
            let shown: Vec<(&'static Shelf, Option<usize>)> =
                items.iter().filter_map(|s| match self.find(s.repo) { Some(i) => Some((s, Some(i))), None if s.later => Some((s, None)), None => None }).collect();
            if shown.is_empty() {
                continue;
            }
            ui.add_space(6.0);
            ui.label(sedge_kit::display(*title, 22.0));
            ui.add_space(6.0);
            self.card_grid(ui, &shown);
            ui.add_space(10.0);
        }
    }

    fn spotlight(&mut self, ui: &mut Ui, slides: &[Slide]) {
        let p = sedge_kit::palette(ui.ctx());
        let n = slides.len();
        if self.spot >= n {
            self.spot = 0;
        }
        if !self.spot_pinned && n > 1 && self.spot_since.elapsed() >= ROTATE && !ui.ui_contains_pointer() {
            self.spot = (self.spot + 1) % n;
            self.spot_since = Instant::now();
        }
        let slide = &slides[self.spot];
        let width = ui.available_width();
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 270.0), Sense::click());
        if resp.contains_pointer() {
            self.spot_since = Instant::now(); // don't turn while the pointer is on it
        }
        let painter = ui.painter_at(rect);
        let deep = mix(p.accent_bg, Color32::BLACK, 0.35);
        // A diagonal gradient from the accent to a deeper shade.
        let mut mesh = egui::Mesh::default();
        let corners = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()];
        let colors = [p.accent_bg, mix(p.accent_bg, deep, 0.5), deep, mix(p.accent_bg, deep, 0.5)];
        for (pos, c) in corners.iter().zip(colors) {
            mesh.colored_vertex(*pos, c);
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        painter.add(egui::Shape::mesh(mesh));
        // Round the corners by painting the window color outside them.
        round_corners(&painter, rect, 18.0, p.window_bg);

        // The picture on the right, cut off at the bottom like a window peeking in.
        if let Some(bytes) = shelf::picture(slide.shelf.repo) {
            let pw = (rect.width() * 0.45).min(460.0);
            let pic = Rect::from_min_size(Pos2::new(rect.right() - pw - 26.0, rect.top() + 34.0), Vec2::new(pw, rect.height() - 34.0));
            let uv_h = (pic.height() / pic.width()) * 1.6;
            egui::Image::from_bytes(format!("bytes://shot/{}.jpg", slide.shelf.repo), bytes)
                .uv(Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, uv_h.min(1.0))))
                .corner_radius(CornerRadius { nw: 12, ne: 12, sw: 0, se: 0 })
                .paint_at(ui, pic);
        }

        let text_rect = Rect::from_min_max(rect.min + Vec2::new(30.0, 26.0), Pos2::new(rect.left() + (rect.width() * 0.5).max(300.0), rect.bottom() - 50.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(text_rect).layout(Layout::top_down(Align::Min)));
        let white = Color32::WHITE;
        child.label(RichText::new(if slide.app.is_some() { "SPOTLIGHT" } else { "COMING LATER" }).size(12.0).strong().color(mix(white, p.accent_bg, 0.3)));
        child.add_space(6.0);
        child.horizontal(|ui| {
            app_icon(ui, slide.shelf.repo, 60.0);
            ui.add_space(8.0);
            ui.label(sedge_kit::display(slide.shelf.name, 36.0).color(white));
        });
        child.add_space(6.0);
        child.label(RichText::new(slide.shelf.pitch).size(15.0).color(mix(white, p.accent_bg, 0.15)));
        let mut clicked = false;
        child.with_layout(Layout::bottom_up(Align::Min), |ui| {
            ui.horizontal(|ui| match slide.app {
                Some(i) => {
                    let get = egui::Button::new(RichText::new(format!("Get for {}", self.system.name())).strong().color(deep)).fill(white).corner_radius(CornerRadius::same(10));
                    if ui.add(get).clicked() {
                        clicked = true;
                        let _ = open::that(&self.apps[i].download.browser_download_url);
                    }
                    let more = egui::Button::new(RichText::new("See what's inside").strong().color(white)).fill(Color32::from_white_alpha(40)).corner_radius(CornerRadius::same(10));
                    if ui.add(more).clicked() {
                        clicked = true;
                        self.details = Some(Details::App(i));
                    }
                }
                None => {
                    egui::Frame::new().fill(Color32::from_white_alpha(40)).corner_radius(CornerRadius::same(99)).inner_margin(Margin::symmetric(14, 6)).show(ui, |ui| {
                        ui.label(RichText::new("For Windows, Mac and Linux").strong().color(white));
                    });
                }
            });
        });

        // The bar: one segment per app; click one to pick it.
        if n > 1 {
            let mut x = rect.left() + 30.0;
            let y = rect.bottom() - 18.0;
            for (k, s) in slides.iter().enumerate() {
                let w = if k == self.spot { 44.0 } else { 26.0 };
                let hit = Rect::from_min_size(Pos2::new(x - 2.0, y - 8.0), Vec2::new(w + 4.0, 16.0));
                let r = ui.interact(hit, ui.scope_id().with(("seg", k)), Sense::click()).on_hover_text(s.shelf.name);
                let alpha = if k == self.spot { 255 } else if r.hovered() { 170 } else { 90 };
                ui.painter().rect_filled(Rect::from_min_size(Pos2::new(x, y - 2.0), Vec2::new(w, 4.0)), CornerRadius::same(2), Color32::from_white_alpha(alpha));
                if r.clicked() {
                    self.spot = k;
                    clicked = true;
                }
                x += w + 8.0;
            }
        }
        if clicked || resp.clicked() || resp.drag_started() {
            self.spot_pinned = true;
        }
    }

    fn card_grid(&mut self, ui: &mut Ui, items: &[(&'static Shelf, Option<usize>)]) {
        let per_row = (((ui.available_width() + CARD_GAP) / (CARD_W + CARD_GAP)).floor() as usize).clamp(2, 6);
        let w = (ui.available_width() - CARD_GAP * (per_row as f32 - 1.0)) / per_row as f32 - 2.0;
        for row in items.chunks(per_row) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = CARD_GAP;
                for (s, i) in row {
                    self.card(ui, s, *i, w);
                }
            });
            ui.add_space(CARD_GAP);
        }
    }

    fn card(&mut self, ui: &mut Ui, s: &'static Shelf, i: Option<usize>, w: f32) {
        let p = sedge_kit::palette(ui.ctx());
        let frame = egui::Frame::new().fill(p.card_bg).corner_radius(CornerRadius::same(14)).stroke(Stroke::new(1.0, mix(p.line, p.window_bg, 0.4)));
        let r = frame.show(ui, |ui| ui.vertical(|ui| {
            ui.set_width(w);
            ui.spacing_mut().item_spacing.y = 0.0;
            let (thumb, thumb_resp) = ui.allocate_exact_size(Vec2::new(w, 96.0), Sense::click());
            ui.painter().rect_filled(thumb, CornerRadius { nw: 14, ne: 14, sw: 0, se: 0 }, mix(p.card_bg, p.accent_bg, 0.16));
            if let Some(bytes) = shelf::picture(s.repo) {
                let pic = thumb.shrink2(Vec2::new(9.0, 0.0)).with_min_y(thumb.top() + 9.0);
                let uv_h = (pic.height() / pic.width()) * 1.6;
                egui::Image::from_bytes(format!("bytes://shot/{}.jpg", s.repo), bytes)
                    .uv(Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, uv_h.min(1.0))))
                    .corner_radius(CornerRadius { nw: 6, ne: 6, sw: 0, se: 0 })
                    .paint_at(ui, pic);
            }
            let mut open_it = thumb_resp.clicked();
            egui::Frame::new().inner_margin(Margin::same(10)).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                let who = ui.horizontal(|ui| {
                    app_icon(ui, s.repo, 34.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(sedge_kit::display(s.name, 16.0));
                        ui.label(RichText::new(s.kind).small().color(p.muted));
                    });
                });
                if ui.interact(who.response.rect, ui.scope_id().with(("who", s.repo)), Sense::click()).clicked() {
                    open_it = true;
                }
                let bw = ui.available_width();
                match i {
                    Some(i) => {
                        let b = egui::Button::new(RichText::new("Get").strong().color(p.accent_fg)).fill(p.accent_bg).corner_radius(CornerRadius::same(9));
                        if ui.add_sized([bw, 30.0], b).on_hover_text(format!("Download {} for {}", s.name, self.system.name())).clicked() {
                            let _ = open::that(&self.apps[i].download.browser_download_url);
                        }
                    }
                    None => {
                        ui.add_enabled_ui(false, |ui| ui.add_sized([bw, 30.0], egui::Button::new("Coming later").corner_radius(CornerRadius::same(9))));
                    }
                }
            });
            open_it
        }).inner);
        if r.inner {
            self.details = Some(match i {
                Some(i) => Details::App(i),
                None => Details::Later(s),
            });
        }
    }

    // ---- Installed, Updates, search --------------------------------------------------------

    fn list(&mut self, ui: &mut Ui) {
        let p = sedge_kit::palette(ui.ctx());
        let q = self.search.trim().to_lowercase();
        if !q.is_empty() {
            let found: Vec<usize> = (0..self.apps.len())
                .filter(|&i| self.apps[i].title.to_lowercase().contains(&q) || self.apps[i].description.to_lowercase().contains(&q))
                .collect();
            if found.is_empty() {
                empty(ui, icons::MAGNIFYING_GLASS, "Nothing found", "No app matches your search.");
                return;
            }
            let items: Vec<(&'static Shelf, Option<usize>)> = found.iter().filter_map(|&i| shelf::find(&self.apps[i].repo).map(|s| (s, Some(i)))).collect();
            self.card_grid(ui, &items);
            return;
        }
        // Installing from inside Grove comes in the next phase; until then nothing is tracked.
        match self.page {
            Page::Updates => empty(ui, icons::CHECK_CIRCLE, "No updates at this time", "Every app Grove installed is up to date. Grove checks again each time it opens."),
            _ => empty(ui, icons::DOWNLOAD_SIMPLE, "Nothing installed yet", "Apps you install from Discover show up here."),
        }
        let _ = p;
    }

    // ---- details --------------------------------------------------------------------------

    fn details_window(&mut self, ctx: &egui::Context) {
        let Some(which) = &self.details else { return };
        let p = sedge_kit::palette(ctx);
        let (s, app) = match which {
            Details::App(i) => match self.apps.get(*i) {
                Some(a) => (shelf::find(&a.repo), Some(a.clone())),
                None => (None, None),
            },
            Details::Later(s) => (Some(*s), None),
        };
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("grove-details")).frame(egui::Frame::popup(&ctx.global_style()).inner_margin(Margin::same(20))).show(ctx, |ui| {
            ui.set_width(540.0);
            ui.horizontal(|ui| {
                app_icon(ui, s.map(|s| s.repo).or(app.as_ref().map(|a| a.repo.as_str())).unwrap_or(""), 72.0);
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    let name = s.map(|s| s.name.to_string()).or(app.as_ref().map(|a| a.title.clone())).unwrap_or_default();
                    ui.label(sedge_kit::display(name, 30.0));
                    if let Some(s) = s {
                        ui.label(RichText::new(s.kind).color(p.muted));
                    }
                });
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    if sedge_kit::icon_button(ui, icons::X, "Close").clicked() {
                        close = true;
                    }
                });
            });
            ui.add_space(8.0);
            let text = s.map(|s| s.pitch.to_string()).or(app.as_ref().map(|a| a.description.clone())).unwrap_or_default();
            ui.label(text);
            ui.add_space(10.0);
            egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                if let Some(bytes) = s.and_then(|s| shelf::picture(s.repo)) {
                    let w = ui.available_width();
                    ui.add(egui::Image::from_bytes(format!("bytes://shot/{}.jpg", s.unwrap().repo), bytes).fit_to_exact_size(Vec2::new(w, w / 1.6)).corner_radius(CornerRadius::same(10)));
                    ui.add_space(10.0);
                }
                match &app {
                    Some(a) => {
                        let bw = ui.available_width();
                        let b = egui::Button::new(RichText::new(format!("Get {} for {}", a.title, self.system.name())).strong().color(p.accent_fg)).fill(p.accent_bg).corner_radius(CornerRadius::same(10));
                        if ui.add_sized([bw, 34.0], b).clicked() {
                            let _ = open::that(&a.download.browser_download_url);
                        }
                        ui.add_space(10.0);
                        sedge_kit::card(ui).inner_margin(Margin::same(12)).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            egui::Grid::new("grove-facts").num_columns(2).spacing(Vec2::new(18.0, 6.0)).show(ui, |ui| {
                                for (k, v) in [
                                    ("Version", a.version.clone()),
                                    ("Released", a.published.clone()),
                                    ("Download", format!("{} ({})", a.download.name, size(a.download.size))),
                                ] {
                                    ui.label(RichText::new(k).color(p.muted));
                                    ui.label(v);
                                    ui.end_row();
                                }
                            });
                        });
                        if !a.notes.is_empty() {
                            ui.add_space(12.0);
                            ui.label(RichText::new("What is new").strong());
                            ui.add_space(4.0);
                            crate::notes::show(ui, &a.notes);
                        }
                        ui.add_space(8.0);
                        ui.hyperlink_to("View on GitHub", &a.html_url);
                    }
                    None => {
                        egui::Frame::new().fill(mix(p.card_bg, p.accent_bg, 0.14)).corner_radius(CornerRadius::same(10)).inner_margin(Margin::same(12)).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(RichText::new("Coming later").strong());
                            ui.label("It will be here for you to get as soon as it is out, for Windows, Mac and Linux.");
                        });
                    }
                }
            });
        });
        if close || modal.should_close() {
            self.details = None;
        }
    }
}

// ---- small helpers -----------------------------------------------------------------------------

fn app_icon(ui: &mut Ui, repo: &str, side: f32) {
    match shelf::icon(repo) {
        Some(bytes) => {
            ui.add(egui::Image::from_bytes(format!("bytes://icon/{repo}.svg"), bytes).fit_to_exact_size(Vec2::splat(side)));
        }
        None => {
            let p = sedge_kit::palette(ui.ctx());
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
            ui.painter().rect_filled(rect, CornerRadius::same((side * 0.22) as u8), p.accent_bg);
            let letter = repo.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, letter, FontId::new(side * 0.5, sedge_kit::display_family()), p.accent_fg);
        }
    }
}

fn round_corners(painter: &egui::Painter, rect: Rect, r: f32, outside: Color32) {
    // Paint the four corner pieces outside a rounded rect in the window color.
    for (corner, sx, sy) in [(rect.left_top(), 1.0, 1.0), (rect.right_top(), -1.0, 1.0), (rect.right_bottom(), -1.0, -1.0), (rect.left_bottom(), 1.0, -1.0)] {
        let center = corner + Vec2::new(sx * r, sy * r);
        let mut pts = vec![corner];
        for k in 0..=8 {
            let a = std::f32::consts::FRAC_PI_2 * k as f32 / 8.0;
            let (dx, dy) = (-(a.cos()) * sx * r, -(a.sin()) * sy * r);
            pts.push(center + Vec2::new(dx, dy));
        }
        // From the corner along one edge, around the arc, back to the corner.
        let mut poly = vec![corner, corner + Vec2::new(0.0, sy * r)];
        poly.extend(pts[1..].iter().copied());
        poly.push(corner + Vec2::new(sx * r, 0.0));
        painter.add(egui::Shape::convex_polygon(poly, outside, Stroke::NONE));
    }
}

fn centered(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.with_layout(Layout::centered_and_justified(egui::Direction::TopDown), |ui| {
        ui.vertical_centered(|ui| {
            ui.add_space(ui.available_height() * 0.3);
            ui.spacing_mut().item_spacing.y = 10.0;
            add(ui);
        });
    });
}

fn empty(ui: &mut Ui, icon: &str, title: &str, text: &str) {
    let p = sedge_kit::palette(ui.ctx());
    ui.vertical_centered(|ui| {
        ui.add_space(110.0);
        ui.label(RichText::new(icon).size(56.0).color(p.muted));
        ui.add_space(10.0);
        ui.label(sedge_kit::display(title, 24.0));
        ui.add_space(4.0);
        ui.label(RichText::new(text).color(p.muted));
    });
}

fn size(bytes: u64) -> String {
    let mb = bytes as f64 / 1_048_576.0;
    if mb >= 1.0 { format!("{mb:.1} MB") } else { format!("{:.0} KB", bytes as f64 / 1024.0) }
}

fn crisp_text(ctx: &egui::Context) {
    use egui::epaint::FontColorTransferFunction as Tf;
    let mut style = (*ctx.global_style()).clone();
    let o = &mut style.visuals.text_options;
    o.color_transfer_function = Tf::Off;
    o.subpixel_binning = false;
    o.font_hinting = true;
    ctx.set_global_style(style);
}
