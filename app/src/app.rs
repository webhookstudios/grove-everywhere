//! The Grove window: Discover (Spotlight, picture cards by group), Installed and Updates, and a
//! details window for each app. Grove installs, updates, opens and removes apps itself
//! (installer.rs) on Windows and on a Mac.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use egui::{Align, Color32, CornerRadius, FontId, Layout, Margin, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2};
use sedge_kit::shared::{self, Follower};
use sedge_kit::{Palette, icons, mix};

use crate::catalog::{App, Client, System};
use crate::installer::{self, Installed, Step};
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
    Appearance,
}

enum Loaded {
    Done(Result<Vec<App>, String>, bool, HashMap<String, Installed>),
}

/// Something Grove is asked to do with an app. Jobs run one at a time, in order.
enum Job {
    Install(App),
    Remove(String, Installed),
}

/// What a running job reports back.
enum Work {
    Step(String, Step),
    Done(String, Result<String, String>, HashMap<String, Installed>),
}

/// What an app's main button does right now.
#[derive(Clone, Copy, PartialEq)]
enum Action {
    Busy(Step),
    Queued,
    Update,
    Open,
    Install,
    /// Installing isn't ready on this computer yet: open the download instead.
    Download,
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
    installed: HashMap<String, Installed>,
    busy: HashMap<String, Step>,
    queue: VecDeque<Job>,
    work: Option<mpsc::Receiver<Work>>,
    /// A message shown above the page: (text, is_problem).
    notice: Option<(String, bool)>,
    confirm_remove: Option<String>,
    extra_shelves: HashMap<String, &'static Shelf>,
    /// Keeps Grove in the shared look, and tells it when another app changed the shared files.
    follower: Follower,
    /// The Appearance page's list of apps, and the `follower.changes` it was read at.
    joined: Vec<shared::AppEntry>,
    joined_at: Option<u64>,
}

enum Details {
    App(usize),
    Later(&'static Shelf),
}

impl GroveApp {
    pub fn new() -> Self {
        let existed = Settings::exists();
        let mut settings = Settings::load();
        let s = &mut settings;
        let follower = Follower::new("io.github.webhookstudios.Grove", "Grove", &mut s.theme, &mut s.scheme, &mut s.accent, existed);
        settings.save();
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
            settings,
            palette: None,
            spot: 0,
            spot_since: Instant::now(),
            spot_pinned: false,
            details: None,
            started: false,
            installed: HashMap::new(),
            busy: HashMap::new(),
            queue: VecDeque::new(),
            work: None,
            notice: None,
            confirm_remove: None,
            extra_shelves: HashMap::new(),
            follower,
            joined: Vec::new(),
            joined_at: None,
        }
    }

    /// First frame: fonts, picture loaders and the first look at GitHub.
    fn start(&mut self, ctx: &egui::Context) {
        egui_extras::install_image_loaders(ctx);
        sedge_kit::install_fonts(ctx);
        self.started = true;
        if let Ok(exe) = std::env::current_exe() {
            shared::register_grove(&exe, &["--appearance"]);
        }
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
            "appearance" => Page::Appearance,
            _ => Page::Discover,
        };
    }

    pub fn open_details(&mut self, repo: &str) {
        self.details = match self.find(repo) {
            Some(i) => Some(Details::App(i)),
            None => shelf::find(repo).map(Details::Later),
        };
    }

    /// For the screenshot tool: press an app's main button, as a click would.
    pub fn press(&mut self, repo: &str, ctx: &egui::Context) {
        if let Some(i) = self.find(repo) {
            self.act(i, ctx);
        }
    }

    /// True while an install or removal is running or waiting.
    pub fn is_working(&self) -> bool {
        self.work.is_some() || !self.queue.is_empty()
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
            crate::shelf::refresh(); // the shared Discover list from the website
            let result = client.catalog(system);
            let stale = client.stale.swap(false, std::sync::atomic::Ordering::Relaxed);
            let installed = result.as_ref().map(|apps| installer::installed(&titles(apps))).unwrap_or_default();
            let _ = tx.send(Loaded::Done(result, stale, installed));
            ctx.request_repaint();
        });
        self.rx = Some(rx);
    }

    fn poll(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.rx {
            if let Ok(Loaded::Done(result, stale, installed)) = rx.try_recv() {
                self.loading = false;
                self.rx = None;
                self.stale = stale;
                match result {
                    Ok(apps) => {
                        self.apps = apps;
                        self.installed = installed;
                        self.error = None;
                    }
                    Err(e) => self.error = Some(e),
                }
            }
        }
        let mut finished = false;
        if let Some(rx) = &self.work {
            while let Ok(w) = rx.try_recv() {
                match w {
                    Work::Step(repo, step) => {
                        self.busy.insert(repo, step);
                    }
                    Work::Done(repo, result, installed) => {
                        self.busy.remove(&repo);
                        self.installed = installed;
                        self.notice = Some(match result {
                            Ok(text) => (text, false),
                            Err(text) => (text, true),
                        });
                        finished = true;
                    }
                }
            }
        }
        if finished {
            self.work = None;
            self.start_next(ctx);
        }
    }

    // ---- installing --------------------------------------------------------------------------

    fn action(&self, i: usize) -> Action {
        let a = &self.apps[i];
        if let Some(step) = self.busy.get(&a.repo) {
            return Action::Busy(*step);
        }
        if self.queue.iter().any(|j| matches!(j, Job::Install(x) if x.repo == a.repo) || matches!(j, Job::Remove(r, _) if *r == a.repo)) {
            return Action::Queued;
        }
        if !installer::supported() {
            return Action::Download;
        }
        match self.installed.get(&a.repo) {
            Some(inst) if installer::is_newer(&a.version, &inst.version) => Action::Update,
            Some(_) => Action::Open,
            None => Action::Install,
        }
    }

    fn act(&mut self, i: usize, ctx: &egui::Context) {
        let a = self.apps[i].clone();
        match self.action(i) {
            Action::Install | Action::Update => self.enqueue(Job::Install(a), ctx),
            Action::Open => {
                if let Some(inst) = self.installed.get(&a.repo) {
                    if let Err(e) = installer::open(inst, &a.title) {
                        self.notice = Some((e, true));
                    }
                }
            }
            Action::Download => {
                let _ = open::that(&a.download.browser_download_url);
            }
            Action::Busy(_) | Action::Queued => {}
        }
    }

    fn updates(&self) -> Vec<usize> {
        (0..self.apps.len()).filter(|&i| self.installed.get(&self.apps[i].repo).is_some_and(|inst| installer::is_newer(&self.apps[i].version, &inst.version))).collect()
    }

    fn enqueue(&mut self, job: Job, ctx: &egui::Context) {
        self.queue.push_back(job);
        self.start_next(ctx);
    }

    fn start_next(&mut self, ctx: &egui::Context) {
        if self.work.is_some() {
            return;
        }
        let Some(job) = self.queue.pop_front() else { return };
        let (tx, rx) = mpsc::channel();
        let all = titles(&self.apps);
        let ctx = ctx.clone();
        let repo = match &job {
            Job::Install(a) => a.repo.clone(),
            Job::Remove(r, _) => r.clone(),
        };
        self.busy.insert(repo.clone(), if matches!(job, Job::Remove(..)) { Step::Removing } else { Step::Downloading(0.0) });
        std::thread::spawn(move || {
            let tx2 = tx.clone();
            let ctx2 = ctx.clone();
            let r2 = repo.clone();
            let step = move |s: Step| {
                let _ = tx2.send(Work::Step(r2.clone(), s));
                ctx2.request_repaint();
            };
            let result = match &job {
                Job::Install(a) => {
                    let was = installer::installed(&all).get(&a.repo).map(|i| i.version.clone());
                    installer::install(a, &step).map(|_| match was {
                        Some(_) => format!("{} is updated to {}.", a.title, a.version),
                        None => format!("{} is installed.", a.title),
                    })
                }
                Job::Remove(r, inst) => {
                    let title = all.iter().find(|(x, _)| x == r).map(|(_, t)| t.clone()).unwrap_or_else(|| r.clone());
                    installer::uninstall(r, inst, &step).map(|_| format!("{title} is removed."))
                }
            };
            let _ = tx.send(Work::Done(repo, result, installer::installed(&all)));
            ctx.request_repaint();
        });
        self.work = Some(rx);
    }

    /// The main button for app `i`: Install, Update, Open, or progress while busy.
    fn main_button(&mut self, ui: &mut Ui, i: usize, size: Vec2, on_banner: bool) -> egui::Response {
        let p = sedge_kit::palette(ui.ctx());
        let action = self.action(i);
        let label = match action {
            Action::Busy(Step::Downloading(f)) => format!("Downloading {}%", (f * 100.0).round() as u32),
            Action::Busy(Step::Installing) => "Installing…".into(),
            Action::Busy(Step::Removing) => "Removing…".into(),
            Action::Queued => "Waiting…".into(),
            Action::Update => "Update".into(),
            Action::Open => "Open".into(),
            Action::Install => "Install".into(),
            Action::Download => "Get".into(),
        };
        let strong = matches!(action, Action::Install | Action::Update | Action::Download);
        let deep = mix(p.accent_bg, Color32::BLACK, 0.35);
        let (fill, text) = match (on_banner, strong) {
            (true, _) => (Color32::WHITE, deep),
            (false, true) => (p.accent_bg, p.accent_fg),
            (false, false) => (mix(p.card_bg, p.fg, 0.08), p.fg),
        };
        let enabled = !matches!(action, Action::Busy(_) | Action::Queued);
        let b = egui::Button::new(RichText::new(label).strong().color(text)).fill(fill).corner_radius(CornerRadius::same(9));
        let r = ui.add_enabled_ui(enabled, |ui| ui.add_sized(size, b)).inner;
        let r = match action {
            Action::Download => r.on_hover_text(format!("Download {} for {}", self.apps[i].title, self.system.name())),
            _ => r,
        };
        if let Action::Busy(Step::Downloading(f)) = action {
            let bar = Rect::from_min_size(r.rect.left_bottom() - Vec2::new(0.0, 3.0), Vec2::new(r.rect.width() * f, 3.0));
            ui.painter().rect_filled(bar, CornerRadius::same(2), p.accent_bg);
        }
        if r.clicked() {
            let ctx = ui.ctx().clone();
            self.act(i, &ctx);
        }
        r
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
        let d = shelf::data();
        let mut out: Vec<Slide> = d.spotlight
            .iter()
            .filter_map(|r| Some(Slide { shelf: shelf::find(r)?, app: Some(self.find(r)?) }))
            .collect();
        out.extend(d.spotlight_later.iter().filter(|r| self.find(r).is_none()).filter_map(|r| Some(Slide { shelf: shelf::find(r)?, app: None })));
        out
    }

    pub fn frame(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        if !self.started {
            self.start(&ctx);
        }
        self.poll(&ctx);
        let s = &mut self.settings;
        if self.follower.poll(&ctx, &mut s.theme, &mut s.scheme, &mut s.accent) {
            s.save();
        }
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
        if let Some((text, problem)) = self.notice.clone() {
            let fill = if problem { mix(p.window_bg, Color32::from_rgb(0xc0, 0x39, 0x2b), 0.22) } else { mix(p.window_bg, p.accent_bg, 0.22) };
            egui::Panel::top("grove-notice").frame(egui::Frame::new().fill(fill).inner_margin(Margin::symmetric(16, 8))).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(if problem { icons::WARNING_CIRCLE } else { icons::CHECK_CIRCLE }).size(17.0));
                    ui.label(text);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if sedge_kit::icon_button(ui, icons::X, "Dismiss").clicked() {
                            self.notice = None;
                        }
                    });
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
                    if self.page == Page::Appearance {
                        self.appearance(ui);
                    } else if self.page == Page::Discover && self.search.trim().is_empty() {
                        self.discover(ui);
                    } else {
                        self.list(ui);
                    }
                });
            });
        });
        self.details_window(&ctx);
        self.confirm_window(&ctx);
        let s = &mut self.settings;
        if shared::overlays(&ctx, &mut self.follower, &mut s.theme, &mut s.scheme, &mut s.accent).changed {
            s.save();
        }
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
                // A click on the themes header or a switch keeps the menu open.
                egui::Popup::menu(&menu).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                    let s = &mut self.settings;
                    if shared::theme_section(ui, &mut self.follower, &mut s.theme, &mut s.scheme, &mut s.accent).changed {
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
                        let total = 4.0 * 104.0;
                        ui.add_space(((left - total) / 2.0 - 40.0).max(0.0));
                        let n = self.updates().len();
                        let updates = if n > 0 { format!("Updates ({n})") } else { "Updates".to_string() };
                        for (page, label) in [(Page::Discover, "Discover"), (Page::Installed, "Installed"), (Page::Updates, updates.as_str()), (Page::Appearance, "Appearance")] {
                            let on = self.page == page;
                            let mut text = RichText::new(label).strong();
                            if on {
                                text = text.color(sedge_kit::palette(ui.ctx()).accent_fg); // strong() alone stays dark on the accent
                            }
                            let b = egui::Button::new(text).selected(on).min_size(Vec2::new(100.0, 30.0)).corner_radius(CornerRadius::same(9));
                            if ui.add(b).clicked() {
                                self.page = page;
                            }
                        }
                    });
                });
            });
        });
    }

    // ---- Appearance ------------------------------------------------------------------------

    /// One theme for every Sedge app: the shared picker, and which apps follow it.
    fn appearance(&mut self, ui: &mut Ui) {
        let p = sedge_kit::palette(ui.ctx());
        if self.joined_at != Some(self.follower.changes) {
            self.joined = shared::list_apps();
            self.joined_at = Some(self.follower.changes);
        }
        // Installed apps that haven't joined yet (an older version without the shared theme).
        let joined_names: Vec<String> = self.joined.iter().map(|a| a.name.to_lowercase()).collect();
        let mut waiting: Vec<String> = self
            .installed
            .keys()
            .filter_map(|repo| self.find(repo).map(|i| self.apps[i].title.clone()))
            .filter(|t| !joined_names.contains(&t.to_lowercase()) && t != "Grove")
            .collect();
        waiting.sort();
        let repo_of = |name: &str| -> String {
            self.apps.iter().find(|a| a.title.eq_ignore_ascii_case(name)).map_or_else(|| name.to_lowercase(), |a| a.repo.clone())
        };
        let joined_repos: Vec<String> = self.joined.iter().map(|a| repo_of(&a.name)).collect();
        let waiting_repos: Vec<String> = waiting.iter().map(|n| repo_of(n)).collect();

        ui.columns_const(|[left, right]| {
            left.set_max_width(320.0);
            left.label(sedge_kit::display("Theme for all apps", 22.0));
            left.label(RichText::new("Every app set to follow changes at once, even open ones.").color(p.muted));
            left.add_space(10.0);
            sedge_kit::card(left).show(left, |ui| {
                let mut look = shared::load_shared().unwrap_or_default();
                if sedge_kit::theme_picker(ui, &mut look.theme, &mut look.scheme, &mut look.accent).changed {
                    shared::save_shared(&look, "io.github.webhookstudios.Grove");
                    if self.follower.follow {
                        look.put(&mut self.settings.theme, &mut self.settings.scheme, &mut self.settings.accent);
                        self.settings.save();
                    }
                }
            });

            right.horizontal(|ui| {
                ui.label(sedge_kit::display("Your apps", 22.0));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let any_own = self.joined.iter().any(|a| !a.follow);
                    if ui.add_enabled(any_own, egui::Button::new("Make all follow")).clicked() {
                        for a in self.joined.iter_mut().filter(|a| !a.follow) {
                            shared::save_follow(&a.id, &a.name, true);
                            a.follow = true;
                        }
                    }
                });
            });
            right.add_space(8.0);
            if self.joined.is_empty() && waiting.is_empty() {
                right.label(RichText::new("No Sedge apps with themes yet. Apps you install show up here.").color(p.muted));
            }
            sedge_kit::card(right).show(right, |ui| {
                ui.set_width(ui.available_width());
                let rows = self.joined.len() + waiting.len();
                let mut n = 0;
                for (a, repo) in self.joined.iter_mut().zip(&joined_repos) {
                    n += 1;
                    ui.horizontal(|ui| {
                        ui.set_min_height(34.0);
                        app_icon(ui, repo, 26.0);
                        ui.label(RichText::new(&a.name).strong());
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let mut on = a.follow;
                            if shared::toggle(ui, &mut on).on_hover_text(if on { "Follows the shared theme" } else { "Uses its own theme" }).changed() {
                                shared::save_follow(&a.id, &a.name, on);
                                a.follow = on;
                            }
                            ui.add_space(6.0);
                            shared::status_pill(ui, if a.follow { "Follows" } else { "Own theme" }, a.follow);
                        });
                    });
                    if n < rows {
                        ui.separator();
                    }
                }
                for (name, repo) in waiting.iter().zip(&waiting_repos) {
                    n += 1;
                    ui.horizontal(|ui| {
                        ui.set_min_height(34.0);
                        app_icon(ui, repo, 26.0);
                        ui.label(RichText::new(name).strong());
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new("Update to join").small().color(p.muted));
                            ui.add_space(6.0);
                            shared::status_pill(ui, "Not updated", false);
                        });
                    });
                    if n < rows {
                        ui.separator();
                    }
                }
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
        for (title, items) in shelf::groups() {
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
        // Apps with a download for this computer that aren't on a shelf yet.
        let unshelved: Vec<usize> = (0..self.apps.len()).filter(|&i| !shelf::on_shelf(&self.apps[i].repo)).collect();
        let more: Vec<(&'static Shelf, Option<usize>)> = unshelved.into_iter().map(|i| (self.shelf_of(i), Some(i))).collect();
        if !more.is_empty() {
            ui.add_space(6.0);
            ui.label(sedge_kit::display("More apps", 22.0));
            ui.add_space(6.0);
            self.card_grid(ui, &more);
        }
    }

    /// The shelf entry for app `i`; an app that isn't on a shelf gets one made from GitHub's
    /// name and description (made once and kept).
    fn shelf_of(&mut self, i: usize) -> &'static Shelf {
        let a = &self.apps[i];
        if let Some(s) = shelf::find(&a.repo) {
            return s;
        }
        if let Some(s) = self.extra_shelves.get(&a.repo) {
            return s;
        }
        let s: &'static Shelf = Box::leak(Box::new(Shelf {
            repo: Box::leak(a.repo.clone().into_boxed_str()),
            name: Box::leak(a.title.clone().into_boxed_str()),
            kind: "App",
            pitch: Box::leak(a.description.clone().into_boxed_str()),
            later: false,
        }));
        self.extra_shelves.insert(a.repo.clone(), s);
        s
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
                    if self.main_button(ui, i, Vec2::new(150.0, 32.0), true).clicked() {
                        clicked = true;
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
                        self.main_button(ui, i, Vec2::new(bw, 30.0), false);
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
            let items: Vec<(&'static Shelf, Option<usize>)> = found.iter().map(|&i| (self.shelf_of(i), Some(i))).collect();
            self.card_grid(ui, &items);
            return;
        }
        let rows: Vec<usize> = match self.page {
            Page::Updates => self.updates(),
            _ => {
                let mut v: Vec<usize> = (0..self.apps.len()).filter(|&i| self.installed.contains_key(&self.apps[i].repo) || self.busy.contains_key(&self.apps[i].repo)).collect();
                v.sort_by_key(|&i| self.apps[i].title.to_lowercase());
                v
            }
        };
        if rows.is_empty() {
            match self.page {
                Page::Updates => empty(ui, icons::CHECK_CIRCLE, "No updates at this time", "Every app you have is up to date. Grove checks again each time it opens."),
                _ if !installer::supported() => empty(ui, icons::DOWNLOAD_SIMPLE, "Nothing to show yet", "Installing apps from Grove on this computer is coming soon. For now, Get downloads each app."),
                _ => empty(ui, icons::DOWNLOAD_SIMPLE, "Nothing installed yet", "Apps you install from Discover show up here."),
            }
            return;
        }
        if self.page == Page::Updates {
            ui.horizontal(|ui| {
                let n = rows.len();
                ui.label(sedge_kit::display(format!("{n} update{} ready", if n == 1 { "" } else { "s" }), 22.0));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if sedge_kit::suggested_button(ui, "Update all").clicked() {
                        let ctx = ui.ctx().clone();
                        for &i in &rows {
                            if self.action(i) == Action::Update {
                                self.enqueue(Job::Install(self.apps[i].clone()), &ctx);
                            }
                        }
                    }
                });
            });
            ui.add_space(10.0);
        }
        for i in rows {
            let a = self.apps[i].clone();
            sedge_kit::card(ui).inner_margin(Margin::same(12)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    app_icon(ui, &a.repo, 44.0);
                    ui.add_space(6.0);
                    let r = ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(sedge_kit::display(&a.title, 18.0));
                        let here = self.installed.get(&a.repo).map(|x| x.version.clone()).unwrap_or_default();
                        let line = if here.is_empty() { format!("Version {}", a.version) } else if installer::is_newer(&a.version, &here) { format!("{here} installed  ·  {} ready", a.version) } else { format!("Version {here}") };
                        ui.label(RichText::new(line).small().color(p.muted));
                    });
                    if ui.interact(r.response.rect, ui.scope_id().with(("row", &a.repo)), Sense::click()).clicked() {
                        self.details = Some(Details::App(i));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if self.installed.contains_key(&a.repo) && !self.busy.contains_key(&a.repo) && sedge_kit::icon_button(ui, icons::TRASH, &format!("Remove {}", a.title)).clicked() {
                            self.confirm_remove = Some(a.repo.clone());
                        }
                        self.main_button(ui, i, Vec2::new(150.0, 32.0), false);
                    });
                });
            });
            ui.add_space(8.0);
        }
    }

    fn confirm_window(&mut self, ctx: &egui::Context) {
        let Some(repo) = self.confirm_remove.clone() else { return };
        let Some(inst) = self.installed.get(&repo).cloned() else {
            self.confirm_remove = None;
            return;
        };
        let title = self.apps.iter().find(|a| a.repo == repo).map(|a| a.title.clone()).unwrap_or_else(|| repo.clone());
        let mut answer = None;
        let modal = egui::Modal::new(egui::Id::unique("grove-remove")).frame(egui::Frame::popup(&ctx.global_style()).inner_margin(Margin::same(20))).show(ctx, |ui| {
            ui.set_width(360.0);
            ui.label(sedge_kit::display(format!("Remove {title}?"), 22.0));
            ui.add_space(6.0);
            ui.label("The app is removed from this computer. Your own files are not touched.");
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                if ui.add_sized([110.0, 32.0], egui::Button::new("Cancel").corner_radius(CornerRadius::same(9))).clicked() {
                    answer = Some(false);
                }
                let p = sedge_kit::palette(ui.ctx());
                let red = Color32::from_rgb(0xc0, 0x39, 0x2b);
                let b = egui::Button::new(RichText::new("Remove").strong().color(Color32::WHITE)).fill(red).corner_radius(CornerRadius::same(9));
                if ui.add_sized([110.0, 32.0], b).clicked() {
                    answer = Some(true);
                }
                let _ = p;
            });
        });
        if modal.should_close() {
            answer = Some(false);
        }
        match answer {
            Some(true) => {
                self.confirm_remove = None;
                self.details = None;
                self.enqueue(Job::Remove(repo, inst), ctx);
            }
            Some(false) => self.confirm_remove = None,
            None => {}
        }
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
                        let i = self.find(&a.repo).unwrap_or(0);
                        let removable = installer::supported() && self.installed.contains_key(&a.repo) && !self.busy.contains_key(&a.repo);
                        ui.horizontal(|ui| {
                            let bw = ui.available_width() - if removable { 44.0 } else { 0.0 };
                            self.main_button(ui, i, Vec2::new(bw, 34.0), false);
                            if removable && sedge_kit::icon_button(ui, icons::TRASH, &format!("Remove {}", a.title)).clicked() {
                                self.confirm_remove = Some(a.repo.clone());
                            }
                        });
                        ui.add_space(10.0);
                        sedge_kit::card(ui).inner_margin(Margin::same(12)).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            egui::Grid::new("grove-facts").num_columns(2).spacing(Vec2::new(18.0, 6.0)).show(ui, |ui| {
                                let here = self.installed.get(&a.repo).map(|i| i.version.clone()).unwrap_or_else(|| "Not installed".into());
                                for (k, v) in [
                                    ("Latest version", a.version.clone()),
                                    ("On this computer", here),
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

/// (repo, app name) of every app in the list, for finding what's installed.
fn titles(apps: &[App]) -> Vec<(String, String)> {
    apps.iter().map(|a| (a.repo.clone(), a.title.clone())).collect()
}
