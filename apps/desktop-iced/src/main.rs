// A release build opens no console window on Windows; a debug build keeps one for its logs.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

fn main() -> iced::Result {
    dissent_desktop_iced::run()
}
