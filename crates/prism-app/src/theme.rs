use egui::{Color32, CornerRadius, FontFamily, FontId, Stroke, Style, TextStyle, Visuals};

/// Apply a refined, high-contrast DCC dark theme inspired by Blender 4.x / Houdini.
pub fn apply_prism_theme(ctx: &egui::Context) {
    let mut visuals = Visuals::dark();

    // Rich charcoal surfaces with crisp elevation hierarchy
    visuals.window_fill = Color32::from_rgb(26, 28, 33);
    visuals.panel_fill = Color32::from_rgb(24, 26, 30);
    visuals.faint_bg_color = Color32::from_rgb(31, 34, 40);
    visuals.extreme_bg_color = Color32::from_rgb(16, 17, 20);

    // Prism Amber accent for selection & active handles
    let accent = Color32::from_rgb(242, 153, 50);
    let accent_hover = Color32::from_rgb(255, 176, 77);

    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(242, 153, 50, 55);
    visuals.selection.stroke = Stroke::new(1.2, accent);
    visuals.hyperlink_color = accent_hover;

    // Crisp widget states
    visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(30, 33, 39);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(48, 52, 62));
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, Color32::from_rgb(212, 216, 224));
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(4);

    visuals.widgets.inactive.bg_fill = Color32::from_rgb(38, 42, 50);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(56, 61, 72));
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, Color32::from_rgb(225, 229, 236));
    visuals.widgets.inactive.corner_radius = CornerRadius::same(4);

    visuals.widgets.hovered.bg_fill = Color32::from_rgb(49, 54, 65);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, accent);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(4);

    visuals.widgets.active.bg_fill = Color32::from_rgb(66, 52, 36);
    visuals.widgets.active.bg_stroke = Stroke::new(1.2, accent_hover);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    visuals.widgets.active.corner_radius = CornerRadius::same(4);

    visuals.window_stroke = Stroke::new(1.0, Color32::from_rgb(52, 56, 66));

    let mut style = Style {
        visuals,
        ..Default::default()
    };
    style.spacing.item_spacing = egui::vec2(6.0, 5.0);
    style.spacing.button_padding = egui::vec2(8.0, 4.0);
    style.spacing.window_margin = egui::Margin::same(8);
    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(15.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Body,
        FontId::new(12.5, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(11.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::new(11.5, FontFamily::Monospace),
    );
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_style_of(egui::Theme::Dark, style);
}
