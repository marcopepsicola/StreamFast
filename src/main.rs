#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::{Arc, Mutex};

use eframe::egui;
use streamfast::mock_jellyfin::MockJellyfinServer;
use streamfast::mock_server::MockAioStreamsServer;
use streamfast::ui::StreamFastApp;

#[cfg(feature = "screens")]
fn parse_sizes(text: &str) -> Result<Vec<(u32, u32)>, String> {
    let mut sizes = Vec::new();
    for entry in text.split(',') {
        let entry = entry.trim();
        let bad = || format!("expected WxH, got \"{entry}\"");
        let Some((w, h)) = entry.split_once('x').or_else(|| entry.split_once('X')) else {
            return Err(bad());
        };
        let w = w.trim().parse::<u32>().map_err(|_| bad())?;
        let h = h.trim().parse::<u32>().map_err(|_| bad())?;
        if w == 0 || h == 0 {
            return Err(format!("size must be positive, got \"{entry}\""));
        }
        sizes.push((w, h));
    }
    Ok(sizes)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(feature = "screens")]
    {
        if args.iter().any(|a| a == "--screens") {
            let mut dir: Option<String> = None;
            let mut only: Vec<String> = Vec::new();
            let mut sizes: Vec<(u32, u32)> = Vec::new();
            let mut i = 0;
            while i < args.len() {
                if args[i] == "--screens" && i + 1 < args.len() {
                    dir = Some(args[i + 1].clone());
                    i += 2;
                } else if args[i] == "--only" && i + 1 < args.len() {
                    only = args[i + 1]
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                    i += 2;
                } else if args[i] == "--size" {
                    let Some(value) = args.get(i + 1) else {
                        eprintln!("--size needs WxH[,WxH...]");
                        std::process::exit(1);
                    };
                    match parse_sizes(value) {
                        Ok(parsed) => sizes = parsed,
                        Err(e) => {
                            eprintln!("Invalid --size: {e}");
                            std::process::exit(1);
                        }
                    }
                    i += 2;
                } else {
                    i += 1;
                }
            }
            let Some(dir) = dir else {
                eprintln!("--screens needs a directory");
                std::process::exit(1);
            };
            let code = streamfast::ui::run_screens(dir, only, sizes);
            std::process::exit(code);
        }
    }
    streamfast::updater::cleanup_old_files();
    let smoke_test = args.iter().any(|a| a == "--smoke-test");
    let mock_demo = args.iter().any(|a| a == "--mock-demo");
    let mock_demo_jellyfin = args.iter().any(|a| a == "--mock-demo-jellyfin");

    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1240.0, 760.0])
        .with_min_inner_size([900.0, 560.0]);
    if let Ok(img) = image::load_from_memory(include_bytes!("../assets/icon.png")) {
        let rgba = img.to_rgba8();
        let (width, height) = rgba.dimensions();
        viewport = viewport.with_icon(egui::IconData {
            rgba: rgba.into_raw(),
            width,
            height,
        });
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    if smoke_test {
        let server = match MockAioStreamsServer::start() {
            Ok(s) => s,
            Err(e) => {
                eprintln!("Failed to start mock server: {e}");
                std::process::exit(1);
            }
        };
        let outcome = Arc::new(Mutex::new(None));
        let outcome_ui = Arc::clone(&outcome);
        let run_res = eframe::run_native(
            "StreamFast (Smoke Test)",
            options,
            Box::new(move |cc| Ok(Box::new(StreamFastApp::new_smoke_test(cc, server, outcome_ui)))),
        );
        if let Err(e) = run_res {
            eprintln!("Smoke test failed to launch GUI: {e}");
            std::process::exit(1);
        }
        let result = outcome.lock().unwrap().take();
        match result {
            Some(Ok(summary)) => {
                println!("{summary}");
            }
            Some(Err(err)) => {
                eprintln!("Smoke test failed: {err}");
                std::process::exit(1);
            }
            None => {
                eprintln!("Smoke test closed before verification completed");
                std::process::exit(1);
            }
        }
    } else if mock_demo_jellyfin {
        let server = match MockJellyfinServer::start() {
            Ok(s) => s,
            Err(e) => {
                eprintln!("Failed to start mock server: {e}");
                std::process::exit(1);
            }
        };
        if let Err(e) = eframe::run_native(
            "StreamFast (Mock Demo Jellyfin)",
            options,
            Box::new(move |cc| Ok(Box::new(StreamFastApp::new_mock_demo_jellyfin(cc, server)))),
        ) {
            eprintln!("Application error: {e}");
            std::process::exit(1);
        }
    } else if mock_demo {
        let server = match MockAioStreamsServer::start() {
            Ok(s) => s,
            Err(e) => {
                eprintln!("Failed to start mock server: {e}");
                std::process::exit(1);
            }
        };
        if let Err(e) = eframe::run_native(
            "StreamFast (Mock Demo)",
            options,
            Box::new(move |cc| Ok(Box::new(StreamFastApp::new_mock_demo(cc, server)))),
        ) {
            eprintln!("Application error: {e}");
            std::process::exit(1);
        }
    } else if let Err(e) = eframe::run_native(
        "StreamFast",
        options,
        Box::new(|cc| Ok(Box::new(StreamFastApp::new(cc)))),
    ) {
        eprintln!("Application error: {e}");
        std::process::exit(1);
    }
}
