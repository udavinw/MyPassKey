#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod browser;
mod crypto;
mod icons;
mod model;
mod password_gen;
mod storage;
mod theme;

use std::sync::Arc;

use app::PasswordManagerApp;

fn main() -> eframe::Result<()> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("RustVault")
        .with_inner_size([1060.0, 680.0])
        .with_min_inner_size([460.0, 500.0]);

    if let Some(icon) = icons::load_window_icon() {
        viewport = viewport.with_icon(Arc::new(icon));
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "RustVault",
        options,
        Box::new(|cc| Ok(Box::new(PasswordManagerApp::new(cc)))),
    )
}
