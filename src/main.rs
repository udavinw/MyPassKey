//! Native desktop entrypoint for **MyPassKey**.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod browser_bridge;
mod icons;
mod os_security;
mod system_tray;
mod theme;
mod ui;
mod windows_hello;

use std::sync::Arc;

use ui::PasswordManagerApp;

fn main() -> eframe::Result<()> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("MyPassKey")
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
        "MyPassKey",
        options,
        Box::new(|cc| Ok(Box::new(PasswordManagerApp::new(cc)))),
    )
}
