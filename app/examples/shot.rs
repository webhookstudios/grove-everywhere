//! Off-screen screenshots of the Grove window (no window opens):
//! `cargo run --example shot -- out.png [discover|installed|updates] [details=<repo>] [search=<text>] [scroll=<px>] [WxH]`
//! Set GROVE_SYSTEM=windows|mac to pick which computer's list to show.
use egui::Vec2;
use egui_kittest::Harness;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = args.first().cloned().unwrap_or_else(|| "grove.png".into());
    let mut size = Vec2::new(1060.0, 760.0);
    let mut app = grove::app::GroveApp::new();
    let mut details = None;
    let mut press = Vec::new();
    for a in &args[1..] {
        if let Some(r) = a.strip_prefix("press=") {
            press.push(r.to_string());
        } else if let Some(r) = a.strip_prefix("details=") {
            details = Some(r.to_string());
        } else if let Some(q) = a.strip_prefix("search=") {
            app.set_search(q);
        } else if let Some((w, h)) = a.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))) {
            size = Vec2::new(w, h);
        } else {
            app.show_page(a);
        }
    }
    let mut harness = Harness::builder().with_size(size).with_pixels_per_point(1.5).wgpu().build_ui_state(|ui, app: &mut grove::app::GroveApp| app.frame(ui), app);
    harness.step();
    let start = std::time::Instant::now();
    while harness.state().is_loading() && start.elapsed().as_secs() < 90 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        harness.step();
    }
    for r in &press {
        let ctx = harness.ctx.clone();
        harness.state_mut().press(r, &ctx);
    }
    if !press.is_empty() {
        // Shoot mid-way if asked (`midway`), otherwise wait for the work to finish.
        let midway = args.iter().any(|a| a == "midway");
        let t = std::time::Instant::now();
        while harness.state().is_working() && t.elapsed().as_secs() < 300 && !(midway && t.elapsed().as_millis() > 1500) {
            std::thread::sleep(std::time::Duration::from_millis(100));
            harness.step();
        }
    }
    if let Some(r) = details {
        harness.state_mut().open_details(&r);
    }
    for _ in 0..12 {
        harness.step();
        std::thread::sleep(std::time::Duration::from_millis(60));
    }
    let img = harness.render().expect("render");
    img.save(&out).expect("save");
    println!("saved {out} {}x{}", img.width(), img.height());
}
