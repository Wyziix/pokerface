// Без консольного окна в Windows.
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use eframe::egui::ViewportBuilder;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("Pokerface")
            .with_inner_size([1920.0, 1080.0])
            .with_maximized(true)
            .with_min_inner_size([960.0, 540.0])
            // Прозрачность оверлея работает, только если её поддерживает и главное окно.
            .with_transparent(true),
        centered: true,
        ..Default::default()
    };
    eframe::run_native("pokerface", options, Box::new(|cc| Ok(Box::new(app::ui::App::new(cc)))))
}
