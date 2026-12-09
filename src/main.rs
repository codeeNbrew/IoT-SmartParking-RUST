#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod controllers;
#[allow(dead_code)]
mod models;
#[allow(dead_code)]
mod services;

slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    let window = MainWindow::new()?;
    window.run()
}
