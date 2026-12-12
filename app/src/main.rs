#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]
//! Grove for Windows and Mac: one library to install, update and remove every webhookstudios
//! app that runs on this computer.

use grove::app;

struct Shell(app::GroveApp);

impl eframe::App for Shell {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.0.frame(ui);
    }
}

fn main() -> eframe::Result {
    let icon = image::load_from_memory(include_bytes!("../assets/grove-256.png")).ok().map(|i| {
        let i = i.to_rgba8();
        egui::IconData { width: i.width(), height: i.height(), rgba: i.into_raw() }
    });
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Grove")
        .with_app_id("io.github.webhookstudios.Grove")
        .with_inner_size([1060.0, 760.0])
        .with_min_inner_size([560.0, 480.0]);
    if let Some(icon) = icon {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native("Grove", options, Box::new(|_cc| Ok(Box::new(Shell(app::GroveApp::new())))))
}
