#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod alignment;
mod app;
mod review;
mod workspace;

fn main() {
    pulse_ui::run("Council", app::Council::new);
}
