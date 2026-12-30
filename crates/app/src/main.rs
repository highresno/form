//! Form: quads, baking and painting in one window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod aim;
mod app;
mod bar;
mod camera;
mod decals;
mod export;
mod fill;
mod focus;
mod home;
mod islands;
mod keys;
mod layout;
mod mesh;
mod own;
mod pad;
mod panels;
mod pen;
mod pick;
mod picture;
mod settings;
mod shape;
mod shelf;
mod start;
mod strip;
mod tools;
mod updates;
mod view;
mod work;

use app_labels::label;
use app_ui_kit::tokens;
use eframe::egui_wgpu::{self, WgpuConfiguration, WgpuSetup, WgpuSetupCreateNew};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The ways to reach the card, in the order they are tried. Each is tried in a program of its own, since a window can
/// only be opened once.
const WAYS: [&str; 4] = ["vulkan,dx12", "vulkan", "dx12", "gl"];

fn main() {
    if app_update::finish() {
        return;
    }
    home::settle_in();
    let way = std::env::var("FORM_WAY").ok().and_then(|w| w.parse::<usize>().ok()).unwrap_or(0);
    let Err(why) = open(way) else { return };
    log::error!("{why}");
    let next = way + 1;
    let again = (next < WAYS.len()).then(|| {
        std::env::current_exe().and_then(|me| {
            std::process::Command::new(me).args(std::env::args_os().skip(1)).env("FORM_WAY", next.to_string()).spawn()
        })
    });
    if !matches!(again, Some(Ok(_))) {
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title(label("app.window"))
            .set_description(format!("{}\n\n{why}", label("note.no_card")))
            .show();
    }
}

fn open(way: usize) -> Result<(), String> {
    let [w, h] = tokens::WINDOW;
    let [least_w, least_h] = tokens::WINDOW_LEAST;
    let mut window = egui::ViewportBuilder::default()
        .with_title(label("app.window"))
        .with_app_id("form")
        .with_inner_size([w, h])
        .with_min_inner_size([least_w, least_h])
        .with_maximized(std::env::var_os("FORM_SMALL").is_none());
    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")) {
        window = window.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport: window,
        wgpu_options: WgpuConfiguration { wgpu_setup: WgpuSetup::CreateNew(card(way)), ..Default::default() },
        ..Default::default()
    };
    let is_open = Arc::new(AtomicBool::new(false));
    let opened = is_open.clone();
    let events = winit::event_loop::EventLoop::<eframe::UserEvent>::with_user_event();
    let events = { events }.build().map_err(|e| e.to_string())?;
    let app = eframe::create_native(
        label("app.window"),
        options,
        Box::new(move |cc| {
            tokens::install(&cc.egui_ctx);
            let app = app::App::new(cc)?;
            opened.store(true, Ordering::Relaxed);
            Ok(Box::new(app))
        }),
        &events,
    );
    events.run_app(&mut pad::Listens(app)).map_err(|e| e.to_string())?;
    // Why it did not open is in the log.
    if is_open.load(Ordering::Relaxed) { Ok(()) } else { Err(WAYS.get(way).copied().unwrap_or_default().to_owned()) }
}

/// The fastest card, with everything it can do.
fn card(way: usize) -> WgpuSetupCreateNew {
    let mut setup = WgpuSetupCreateNew {
        power_preference: wgpu::PowerPreference::HighPerformance,
        device_descriptor: Arc::new(|adapter| wgpu::DeviceDescriptor {
            label: None,
            required_limits: app_engine::limits(adapter),
            ..Default::default()
        }),
        ..WgpuSetupCreateNew::without_display_handle()
    };
    let all = WAYS.get(way).copied().unwrap_or(WAYS[0]);
    setup.instance_descriptor.backends = wgpu::Backends::from_comma_list(all);
    setup
}

/// Words that say why the window could not open.
pub fn no_card() -> Box<dyn std::error::Error + Send + Sync> {
    let _ = egui_wgpu::WgpuConfiguration::default;
    label("note.no_card").into()
}
