//! Consistent slate surfaces, readable text, and a single blue action accent.
//! The app owns its dark palette instead of mixing it with OS light widgets.

use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle, Visuals};

/// Window canvas behind panels.
pub(crate) const CANVAS_BG: Color32 = Color32::from_rgb(0x10, 0x17, 0x22);
/// Raised panel / card fill.
pub(crate) const PANEL_BG: Color32 = Color32::from_rgb(0x1b, 0x26, 0x36);
/// Text field and transcript fill.
pub(crate) const FIELD_BG: Color32 = Color32::from_rgb(0x12, 0x1c, 0x2b);
/// Field outline.
pub(crate) const FIELD_BORDER: Color32 = Color32::from_rgb(0x46, 0x56, 0x6f);
/// Hairline separators.
pub(crate) const SEPARATOR: Color32 = Color32::from_rgb(0x32, 0x42, 0x59);
/// Primary text.
pub(crate) const TEXT: Color32 = Color32::from_rgb(0xf1, 0xf5, 0xfb);
/// Secondary text.
pub(crate) const TEXT_DIM: Color32 = Color32::from_rgb(0xba, 0xc8, 0xda);
/// Primary action fill.
pub(crate) const ACCENT: Color32 = Color32::from_rgb(0x28, 0x5a, 0xcc);
/// Primary action hover fill.
pub(crate) const ACCENT_HOVER: Color32 = Color32::from_rgb(0x38, 0x6d, 0xdf);
/// Hovered control fill.
pub(crate) const HOVER: Color32 = Color32::from_rgb(0x32, 0x46, 0x61);
/// Pressed control fill.
pub(crate) const PRESSED: Color32 = Color32::from_rgb(0x20, 0x36, 0x54);
/// Positive status.
pub(crate) const SUCCESS: Color32 = Color32::from_rgb(0x59, 0xc7, 0x9e);
/// Error / destructive status.
pub(crate) const DANGER: Color32 = Color32::from_rgb(0xf0, 0x78, 0x68);

/// Install the app palette in both styles and opt out of OS theme switching.
pub(crate) fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    let mut visuals = Visuals::dark();
    visuals.panel_fill = PANEL_BG;
    visuals.window_fill = PANEL_BG;
    visuals.extreme_bg_color = FIELD_BG;
    visuals.faint_bg_color = PANEL_BG;
    visuals.text_edit_bg_color = Some(FIELD_BG);
    visuals.weak_text_color = Some(TEXT_DIM);
    visuals.hyperlink_color = Color32::from_rgb(0x8b, 0xb6, 0xff);
    visuals.error_fg_color = DANGER;
    visuals.warn_fg_color = Color32::from_rgb(0xf4, 0xc2, 0x6b);
    visuals.override_text_color = Some(TEXT);
    visuals.selection.bg_fill = ACCENT;
    visuals.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.noninteractive.bg_fill = PANEL_BG;
    visuals.widgets.noninteractive.weak_bg_fill = PANEL_BG;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, SEPARATOR);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.inactive.bg_fill = Color32::from_rgb(0x26, 0x36, 0x4d);
    visuals.widgets.inactive.weak_bg_fill = visuals.widgets.inactive.bg_fill;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, FIELD_BORDER);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.hovered.bg_fill = HOVER;
    visuals.widgets.hovered.weak_bg_fill = HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, FIELD_BORDER);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.active.bg_fill = PRESSED;
    visuals.widgets.active.weak_bg_fill = PRESSED;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT_HOVER);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.open.bg_fill = HOVER;
    visuals.widgets.open.weak_bg_fill = HOVER;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, ACCENT_HOVER);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, TEXT);
    for widget in [
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.corner_radius = CornerRadius::same(4);
    }
    ctx.all_styles_mut(|style| {
        style.visuals = visuals.clone();
        style.wrap_mode = Some(egui::TextWrapMode::Wrap);
        style.spacing.item_spacing = egui::vec2(10.0, 8.0);
        style.spacing.button_padding = egui::vec2(14.0, 8.0);
        style
            .text_styles
            .insert(TextStyle::Body, FontId::new(15.0, FontFamily::Proportional));
        style.text_styles.insert(
            TextStyle::Button,
            FontId::new(15.0, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Small,
            FontId::new(13.0, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Heading,
            FontId::new(21.0, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Monospace,
            FontId::new(13.0, FontFamily::Monospace),
        );
    });
}

/// Card container: subtle raised panel with rounded corners.
pub(crate) fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::default()
        .fill(PANEL_BG)
        .stroke(Stroke::new(1.0_f32, SEPARATOR))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::same(16))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// Muted section label and a subtle separator.
pub(crate) fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(4.0);
    ui.label(egui::RichText::new(title).small().strong().color(TEXT_DIM));
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 4.0), egui::Sense::hover());
    ui.painter().hline(
        rect.x_range(),
        rect.center().y,
        Stroke::new(1.0_f32, SEPARATOR),
    );
    ui.add_space(4.0);
}

/// Primary blue action button.
pub(crate) fn primary_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    ui.add(
        egui::Button::new(egui::RichText::new(label).color(Color32::WHITE))
            .fill(ACCENT)
            .stroke(Stroke::NONE),
    )
}

#[cfg(test)]
mod tests {
    use super::{apply, ACCENT, CANVAS_BG, DANGER, FIELD_BG, PANEL_BG, SUCCESS, TEXT, TEXT_DIM};
    use eframe::egui::{self, Color32};

    #[test]
    fn os_light_mode_does_not_replace_the_app_palette() {
        let ctx = egui::Context::default();
        ctx.set_theme(egui::Theme::Light);
        apply(&ctx);
        for system_theme in [egui::Theme::Light, egui::Theme::Dark, egui::Theme::Light] {
            let _ = ctx.run(
                egui::RawInput {
                    system_theme: Some(system_theme),
                    ..Default::default()
                },
                |ctx| {
                    assert_eq!(ctx.theme(), egui::Theme::Dark, "palette stays dark");
                    let style = ctx.style();
                    assert_eq!(style.visuals.override_text_color, Some(TEXT));
                    assert_eq!(style.visuals.text_edit_bg_color(), FIELD_BG);
                    assert_eq!(style.visuals.selection.bg_fill, ACCENT);
                    assert_eq!(style.visuals.widgets.inactive.fg_stroke.color, TEXT);
                },
            );
        }
    }

    #[test]
    fn text_and_action_colors_meet_normal_text_contrast() {
        fn luminance(color: Color32) -> f64 {
            let linear = |channel: u8| {
                let value = f64::from(channel) / 255.0;
                if value <= 0.04045 {
                    value / 12.92
                } else {
                    ((value + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * linear(color.r()) + 0.7152 * linear(color.g()) + 0.0722 * linear(color.b())
        }
        for (foreground, background) in [
            (TEXT, PANEL_BG),
            (TEXT_DIM, PANEL_BG),
            (TEXT, FIELD_BG),
            (TEXT_DIM, CANVAS_BG),
            (SUCCESS, PANEL_BG),
            (DANGER, PANEL_BG),
            (Color32::WHITE, ACCENT),
            (Color32::WHITE, super::ACCENT_HOVER),
        ] {
            let first = luminance(foreground);
            let second = luminance(background);
            let ratio = (first.max(second) + 0.05) / (first.min(second) + 0.05);
            assert!(ratio >= 4.5, "contrast {ratio} for {foreground:?}");
        }
    }

    #[test]
    fn apply_sets_dark_visuals() {
        let ctx = egui::Context::default();
        apply(&ctx);
        assert_eq!(ctx.style().visuals.panel_fill, PANEL_BG);
        assert_eq!(ctx.style().visuals.extreme_bg_color, FIELD_BG);
        assert_eq!(
            ctx.style().visuals.widgets.inactive.corner_radius,
            egui::CornerRadius::same(4)
        );
    }
}
