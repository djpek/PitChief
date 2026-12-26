#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use pitchief::runtime::Runtime;
use pitchief::settings::Settings;
use pitchief::ui::{PitChiefUi, VERSION};
use std::sync::{Arc, OnceLock};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("PitChief {VERSION}");
        return;
    }
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("PitChief {VERSION} - crew chief and spotter for Le Mans Ultimate\n\n  pitchief            open the app\n  pitchief --demo     run a pretend race so you can hear it without the game\n  pitchief --version");
        return;
    }
    let demo = args.iter().any(|a| a == "--demo");
    let ctx_slot: Arc<OnceLock<egui::Context>> = Arc::new(OnceLock::new());
    let slot = ctx_slot.clone();
    let notify: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        if let Some(c) = slot.get() {
            c.request_repaint();
        }
    });
    let rt = Arc::new(Runtime::start(Settings::load(), demo, notify));
    let vp = egui::ViewportBuilder::default().with_title("PitChief").with_app_id("pitchief").with_inner_size([600.0, 900.0]).with_min_inner_size([440.0, 480.0]);
    let r2 = rt.clone();
    let res = eframe::run_native(
        "PitChief",
        eframe::NativeOptions { viewport: vp, ..Default::default() },
        Box::new(move |cc| {
            let _ = ctx_slot.set(cc.egui_ctx.clone());
            Ok(Box::new(PitChiefUi::new(cc, r2)))
        }),
    );
    rt.shutdown();
    if let Err(e) = res {
        eprintln!("PitChief couldn't open its window: {e}");
        std::process::exit(1);
    }
}
