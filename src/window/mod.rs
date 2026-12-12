use std::sync::Arc;

use eframe::egui;

pub fn native_options() -> eframe::NativeOptions {
    let image = image::load_from_memory(include_bytes!("../../assets/icon/netswitch.png"))
        .expect("Failed to load application icon")
        .to_rgba8();

    let (width, height) = image.dimensions();

    let icon = egui::IconData {
        rgba: image.into_raw(),
        width,
        height,
    };

    eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([560.0, 740.0])
            .with_min_inner_size([560.0, 740.0])
            .with_max_inner_size([560.0, 740.0])
            .with_resizable(false)
            .with_maximize_button(false)
            .with_title("NetSwitch")
            .with_icon(Arc::new(icon)),
        ..Default::default()
    }
}

pub fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();

    fonts.font_data.insert(
        "Manrope".to_owned(),
        egui::FontData::from_static(include_bytes!("../../assets/fonts/Manrope.otf")).into(),
    );

    fonts
        .families
        .insert(egui::FontFamily::Proportional, vec!["Manrope".to_owned()]);

    ctx.set_fonts(fonts);
}
