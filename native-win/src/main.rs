#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg(any(windows, test))]
mod catalog;
#[cfg(any(windows, test))]
mod layout;
#[cfg(windows)]
mod win;
#[cfg(windows)]
fn main() {
    win::run()
}
#[cfg(not(windows))]
fn main() {
    eprintln!("This is the Windows frontend; use native-linux or native-mac on other systems.")
}
