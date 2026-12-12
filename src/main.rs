mod app;
mod config;
mod elevation;
mod i18n;
mod network;
mod window;

fn main() -> eframe::Result {
    eframe::run_native(
        "NetSwitch",
        window::native_options(),
        Box::new(|cc| {
            window::setup_fonts(&cc.egui_ctx);
            Ok(Box::new(app::NetSwitch::new()))
        }),
    )
}
