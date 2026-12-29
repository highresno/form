//! Form: quads, baking and painting in one window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod bar;
mod camera;
mod export;
mod keys;
mod panels;
mod picture;
mod settings;
mod shelf;
mod start;
mod tools;
mod view;
mod work;

use app_labels::label;
use app_ui_kit::tokens;
use eframe::egui_wgpu::{self, WgpuConfiguration, WgpuSetup, WgpuSetupCreateNew};
use std::sync::Arc;

fn main() -> eframe::Result {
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
        wgpu_options: WgpuConfiguration { wgpu_setup: WgpuSetup::CreateNew(card()), ..Default::default() },
        ..Default::default()
    };
    eframe::run_native(
        label("app.window"),
        options,
        Box::new(|cc| {
            tokens::install(&cc.egui_ctx);
            Ok(Box::new(app::App::new(cc)?))
        }),
    )
}

/// The fastest card, with everything it can do.
fn card() -> WgpuSetupCreateNew {
    WgpuSetupCreateNew {
        power_preference: wgpu::PowerPreference::HighPerformance,
        device_descriptor: Arc::new(|adapter| wgpu::DeviceDescriptor {
            label: None,
            required_limits: app_engine::limits(adapter),
            ..Default::default()
        }),
        ..WgpuSetupCreateNew::without_display_handle()
    }
}

/// Words that say why the window could not open.
pub fn no_card() -> Box<dyn std::error::Error + Send + Sync> {
    let _ = egui_wgpu::WgpuConfiguration::default;
    label("note.no_card").into()
}
