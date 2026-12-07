use eframe::egui::{self, Color32, CornerRadius, Stroke};
use noah_workspace::view::ThemeMode;
#[derive(Clone, Copy)]
pub struct Palette {
    pub background: Color32,
    pub surface: Color32,
    pub elevated: Color32,
    pub primary: Color32,
    pub text: Color32,
    pub secondary: Color32,
    pub border: Color32,
    pub viewport: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub error: Color32,
    pub selection: Color32,
}
const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}
impl Palette {
    pub fn new(theme: ThemeMode) -> Self {
        match theme {
            ThemeMode::ArcticDark => Self {
                background: rgb(0x090D14),
                surface: rgb(0x0E131D),
                elevated: rgb(0x172231),
                primary: rgb(0x38BDF8),
                text: rgb(0xF1F5F9),
                secondary: rgb(0x94A3B8),
                border: rgb(0x263244),
                viewport: rgb(0x070A10),
                success: rgb(0x34D399),
                warning: rgb(0xFBBF24),
                error: rgb(0xFB7185),
                selection: rgb(0x164E63),
            },
            ThemeMode::ArcticLight => Self {
                background: rgb(0xF1F5F9),
                surface: rgb(0xFFFFFF),
                elevated: rgb(0xF8FAFC),
                primary: rgb(0x0284C7),
                text: rgb(0x0F172A),
                secondary: rgb(0x475569),
                border: rgb(0xE2E8F0),
                viewport: rgb(0xCBD5E1),
                success: rgb(0x059669),
                warning: rgb(0xB45309),
                error: rgb(0xDC2626),
                selection: rgb(0xE0F2FE),
            },
        }
    }
}
pub fn apply(ctx: &egui::Context, theme: ThemeMode) {
    let p = Palette::new(theme);
    let mut style = (*ctx.style()).clone();
    style.visuals = if theme == ThemeMode::ArcticDark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    style.visuals.panel_fill = p.surface;
    style.visuals.window_fill = p.elevated;
    style.visuals.extreme_bg_color = p.background;
    style.visuals.faint_bg_color = p.surface;
    style.visuals.override_text_color = Some(p.text);
    style.visuals.weak_text_color = Some(p.secondary);
    style.visuals.hyperlink_color = p.primary;
    style.visuals.selection.bg_fill = p.selection;
    style.visuals.selection.stroke = Stroke::new(1.0_f32, p.primary);
    style.visuals.error_fg_color = p.error;
    style.visuals.warn_fg_color = p.warning;
    style.visuals.window_stroke = Stroke::new(1.0_f32, p.border);
    style.visuals.window_corner_radius = CornerRadius::same(12);
    for widget in [
        &mut style.visuals.widgets.inactive,
        &mut style.visuals.widgets.noninteractive,
    ] {
        widget.bg_fill = p.surface;
        widget.weak_bg_fill = p.surface;
        widget.bg_stroke = Stroke::new(1.0_f32, p.border);
        widget.fg_stroke = Stroke::new(1.0_f32, p.text);
        widget.corner_radius = CornerRadius::same(7);
    }
    style.visuals.widgets.hovered.bg_fill = p.elevated;
    style.visuals.widgets.hovered.weak_bg_fill = p.elevated;
    style.visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.primary);
    style.visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.text);
    style.visuals.widgets.hovered.corner_radius = CornerRadius::same(7);
    style.visuals.widgets.active.bg_fill = p.selection;
    style.visuals.widgets.active.weak_bg_fill = p.selection;
    style.visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, p.primary);
    style.visuals.widgets.active.corner_radius = CornerRadius::same(7);
    style.spacing.item_spacing = egui::vec2(10., 10.);
    style.spacing.button_padding = egui::vec2(14., 8.);
    style.animation_time = 0.18;
    style
        .text_styles
        .insert(egui::TextStyle::Body, egui::FontId::proportional(13.));
    style
        .text_styles
        .insert(egui::TextStyle::Button, egui::FontId::proportional(13.));
    style
        .text_styles
        .insert(egui::TextStyle::Small, egui::FontId::proportional(11.));
    ctx.set_style(style);
}
pub fn action(ui: &mut egui::Ui, label: &str, p: Palette, primary: bool) -> egui::Response {
    let text = egui::RichText::new(label).color(if primary { p.background } else { p.text });
    let response = ui.add(if primary {
        egui::Button::new(text).fill(p.primary)
    } else {
        egui::Button::new(text)
    });
    let glow = ui.ctx().animate_bool(
        response.id.with("arctic_glow"),
        response.hovered() || response.has_focus(),
    );
    if glow > 0.001 {
        ui.painter().rect_stroke(
            response.rect.expand(glow * 1.5),
            CornerRadius::same(8),
            Stroke::new(1.0_f32, p.primary.gamma_multiply(glow)),
            egui::StrokeKind::Outside,
        );
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn palettes_follow_spec() {
        let d = Palette::new(ThemeMode::ArcticDark);
        assert_eq!(d.background, rgb(0x090D14));
        assert_eq!(d.viewport, rgb(0x070A10));
        assert_eq!(d.primary, rgb(0x38BDF8));
        assert_eq!(d.selection, rgb(0x164E63));
        let l = Palette::new(ThemeMode::ArcticLight);
        assert_eq!(l.background, rgb(0xF1F5F9));
        assert_eq!(l.text, rgb(0x0F172A));
        assert_eq!(l.elevated, rgb(0xF8FAFC));
    }
}
