#![forbid(unsafe_code)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;

fn main() -> eframe::Result {
    let icon = app::logo_image();
    let viewport = eframe::egui::ViewportBuilder::default()
        .with_title("Squeeze Textures")
        .with_app_id("Squeeze Textures")
        .with_inner_size([1040.0, 760.0])
        .with_min_inner_size([880.0, 660.0])
        .with_decorations(false)
        .with_drag_and_drop(true)
        .with_icon(eframe::egui::IconData {
            width: icon.width() as u32,
            height: icon.height() as u32,
            rgba: icon.pixels().iter().flat_map(|p| p.to_array()).collect(),
        });
    let options = eframe::NativeOptions {
        viewport,
        centered: true,
        ..Default::default()
    };
    eframe::run_native("Squeeze Textures", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}
