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

/// `grove --install-test <repo>...`: really installs each app, checks Windows lists it with the
/// right version and that Grove can find its program, then removes it and checks it's gone.
/// Used by CI on a Windows machine; prints each step and exits 1 on the first problem.
fn install_test(repos: &[String]) -> ! {
    use grove::catalog::{Client, System};
    use grove::installer;
    let fail = |msg: String| -> ! {
        println!("FAIL: {msg}");
        std::process::exit(1)
    };
    let apps = Client::new().catalog(System::current()).unwrap_or_else(|e| fail(e));
    println!("{} apps for {}: {}", apps.len(), System::current().name(), apps.iter().map(|a| a.title.as_str()).collect::<Vec<_>>().join(", "));
    let titles: Vec<(String, String)> = apps.iter().map(|a| (a.repo.clone(), a.title.clone())).collect();
    for repo in repos {
        let app = apps.iter().find(|a| &a.repo == repo).unwrap_or_else(|| fail(format!("{repo} is not in the list")));
        println!("== {} {} from {}", app.title, app.version, app.download.name);
        let started = std::time::Instant::now();
        installer::install(app, &|_| {}).unwrap_or_else(|e| fail(format!("install: {e}")));
        println!("installed in {:.0?}", started.elapsed());
        let found = installer::installed(&titles);
        let inst = found.get(repo).unwrap_or_else(|| fail(format!("{} is not in the uninstall list after installing", app.title)));
        println!("listed: version {:?}, program {:?}, uninstall {:?} / quiet {:?}", inst.version, inst.program, inst.uninstall, inst.quiet_uninstall);
        if installer::is_newer(&app.version, &inst.version) || inst.version.is_empty() {
            fail(format!("installed version {:?} isn't {}", inst.version, app.version));
        }
        if !inst.program.as_ref().is_some_and(|p| p.exists()) {
            fail(format!("could not find {}'s program", app.title));
        }
        installer::uninstall(repo, inst, &|_| {}).unwrap_or_else(|e| fail(format!("remove: {e}")));
        std::thread::sleep(std::time::Duration::from_secs(3));
        if installer::installed(&titles).contains_key(repo) {
            fail(format!("{} is still listed after removing it", app.title));
        }
        println!("removed, and no longer listed");
    }
    println!("PASS");
    std::process::exit(0)
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--install-test") {
        install_test(&args[1..]);
    }
    // Used by CI: the installed program starts, and its built-in list and pictures load.
    if args.iter().any(|a| a == "--self-check") {
        let _ = app::GroveApp::new();
        println!("Grove {} is OK", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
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
    // Other Sedge apps start Grove with --appearance from their "Manage in Grove" link.
    let appearance = args.iter().any(|a| a == "--appearance");
    eframe::run_native(
        "Grove",
        options,
        Box::new(move |_cc| {
            let mut app = app::GroveApp::new();
            if appearance {
                app.show_page("appearance");
            }
            Ok(Box::new(Shell(app)))
        }),
    )
}
