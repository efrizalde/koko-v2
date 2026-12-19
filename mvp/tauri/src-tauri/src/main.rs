#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// Unsigned dev MVP test vehicle only: a Tauri shell embedding the
// Exact web build so it can be tested on Windows before an Exact
// Windows packager exists. Not the product shell.
fn main() {
    tauri::Builder::default()
        .run(tauri::generate_context!())
        .expect("error while running Koko MVP shell");
}
