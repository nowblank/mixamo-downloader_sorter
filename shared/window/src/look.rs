//! Colours, text sizes and the few shapes the window is made of. The colours are those of version 2.

use eframe::egui::{self, Button, Color32, ComboBox, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, Margin, Response, RichText, Shadow, Stroke, TextStyle, Theme, Ui, Visuals, vec2};
use std::sync::Arc;

const fn c(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

pub const BACK: Color32 = c(0x0D1117);
pub const PANEL: Color32 = c(0x161B22);
pub const RAISED: Color32 = c(0x21262D);
pub const LINE: Color32 = c(0x30363D);
pub const INK: Color32 = c(0xE6EDF3);
pub const SOFT: Color32 = c(0x9BA5B0);
pub const ACCENT: Color32 = c(0x58A6FF);
pub const PICKED: Color32 = c(0x1B3150);
pub const GOOD: Color32 = c(0x3FB950);
pub const WARN: Color32 = c(0xD9A62E);
pub const BAD: Color32 = c(0xFF7B72);
const GREEN: Color32 = c(0x238636);
const GREEN_HOVER: Color32 = c(0x2C9A42);
const RED: Color32 = c(0xC93C37);
const RED_HOVER: Color32 = c(0xDA4D47);
pub const SHADE: Color32 = Color32::from_rgba_premultiplied(0, 0, 0, 160);

pub fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}

pub fn set_up(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    for (name, bytes) in [("Inter", &include_bytes!("../assets/Inter-Regular.otf")[..]), ("InterBold", &include_bytes!("../assets/Inter-SemiBold.otf")[..])] {
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
    }
    let usual = fonts.families.entry(FontFamily::Proportional).or_default();
    usual.insert(0, "Inter".into());
    let mut heavy = usual.clone();
    heavy.insert(0, "InterBold".into());
    fonts.families.insert(bold(), heavy);
    ctx.set_fonts(fonts);
    ctx.set_theme(Theme::Dark);
    ctx.options_mut(|o| o.zoom_with_keyboard = false); // The app has its own steps.
    ctx.style_mut_of(Theme::Dark, |s| {
        let sans = FontFamily::Proportional;
        s.text_styles = [
            (TextStyle::Small, FontId::new(12.0, sans.clone())),
            (TextStyle::Body, FontId::new(13.5, sans.clone())),
            (TextStyle::Button, FontId::new(13.5, sans)),
            (TextStyle::Monospace, FontId::new(12.0, FontFamily::Monospace)),
            (TextStyle::Heading, FontId::new(16.0, bold())),
        ]
        .into();
        s.spacing.item_spacing = vec2(8.0, 6.0);
        s.spacing.button_padding = vec2(11.0, 5.0);
        s.spacing.interact_size.y = 28.0;
        s.spacing.icon_width = 17.0;
        s.spacing.icon_width_inner = 10.0;
        s.interaction.selectable_labels = false;
        let mut v = Visuals::dark();
        v.override_text_color = Some(INK);
        v.weak_text_color = Some(SOFT);
        v.panel_fill = BACK;
        v.window_fill = PANEL;
        v.window_stroke = Stroke::new(1.0, LINE);
        v.extreme_bg_color = BACK;
        v.text_edit_bg_color = Some(BACK);
        v.hyperlink_color = ACCENT;
        v.selection.bg_fill = PICKED;
        v.selection.stroke = Stroke::new(1.5, ACCENT);
        v.disabled_alpha = 1.0;
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open, &mut v.widgets.noninteractive] {
            w.corner_radius = CornerRadius::same(6);
            w.expansion = 0.0;
            w.fg_stroke = Stroke::new(1.5, INK);
            w.bg_stroke = Stroke::new(1.0, LINE);
            w.bg_fill = RAISED;
            w.weak_bg_fill = RAISED;
        }
        for w in [&mut v.widgets.hovered, &mut v.widgets.active] {
            w.weak_bg_fill = LINE;
            w.bg_fill = LINE;
            w.bg_stroke = Stroke::new(1.0, ACCENT);
        }
        v.widgets.noninteractive.weak_bg_fill = Color32::TRANSPARENT;
        s.visuals = v;
    });
}

#[derive(Clone, Copy, PartialEq)]
pub enum Look {
    Plain,
    Main,
    Danger,
}

/// A button. One that can't be pressed is drawn pale, without a fill.
pub fn button(ui: &mut Ui, text: &str, look: Look, enabled: bool) -> Response {
    button_wide(ui, text, look, enabled, 0.0)
}

pub fn button_wide(ui: &mut Ui, text: &str, look: Look, enabled: bool, width: f32) -> Response {
    let (ink, fill, hover, edge) = match look {
        _ if !enabled => (SOFT.gamma_multiply(0.7), Color32::TRANSPARENT, Color32::TRANSPARENT, LINE),
        Look::Plain => (INK, RAISED, LINE, LINE),
        Look::Main => (Color32::WHITE, GREEN, GREEN_HOVER, GREEN_HOVER),
        Look::Danger => (Color32::WHITE, RED, RED_HOVER, RED_HOVER),
    };
    let mut words = RichText::new(text).color(ink);
    if look != Look::Plain {
        words = words.family(bold());
    }
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        for s in [&mut w.inactive, &mut w.noninteractive] {
            s.weak_bg_fill = fill;
            s.bg_stroke = Stroke::new(1.0, edge);
        }
        for s in [&mut w.hovered, &mut w.active] {
            s.weak_bg_fill = hover;
        }
        let size = vec2(width, if look == Look::Plain { 28.0 } else { 34.0 });
        let button = Button::new(words).min_size(size);
        if width > 0.0 {
            // The words belong in the middle of a wide button.
            ui.allocate_ui_with_layout(size, egui::Layout::top_down(egui::Align::Center), |ui| ui.add_enabled(enabled, button)).inner
        } else {
            ui.add_enabled(enabled, button)
        }
    })
    .inner
}

/// A small text that can be pressed.
pub fn link(ui: &mut Ui, text: &str) -> Response {
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = vec2(0.0, 2.0);
        ui.spacing_mut().interact_size.y = 20.0;
        let w = &mut ui.visuals_mut().widgets;
        for s in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.noninteractive] {
            s.weak_bg_fill = Color32::TRANSPARENT;
            s.bg_stroke = Stroke::NONE;
        }
        ui.add(Button::new(RichText::new(text).small().color(ACCENT))).on_hover_cursor(egui::CursorIcon::PointingHand)
    })
    .inner
}

/// A box to choose one of several things from. True when something else was chosen.
pub fn choose<T: PartialEq + Clone>(ui: &mut Ui, name: &str, now: &mut T, all: &[(T, String)], width: f32, enabled: bool) -> bool {
    let (before, text) = (now.clone(), all.iter().find(|(t, _)| t == now).map(|(_, s)| s.clone()).unwrap_or_default());
    ui.add_enabled_ui(enabled, |ui| {
        let ink = if enabled { INK } else { SOFT };
        let r = ComboBox::from_id_salt(name).width(width).height(400.0).selected_text(RichText::new(&text).color(ink)).show_ui(ui, |ui| {
            for (value, label) in all {
                ui.selectable_value(now, value.clone(), label);
            }
        });
        // Screen readers say what this box is for.
        r.response.widget_info(|| egui::WidgetInfo { current_text_value: Some(text.clone()), ..egui::WidgetInfo::labeled(egui::Role::ComboBox, enabled, name) });
    });
    *now != before
}

pub fn title(ui: &mut Ui, text: &str, size: f32) {
    ui.add(egui::Label::new(RichText::new(text).font(FontId::new(size, bold()))).wrap());
}

/// The small heading above a part of the side panel.
pub fn part(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text.to_uppercase()).font(FontId::new(11.0, bold())).color(SOFT));
}

pub fn soft(ui: &mut Ui, text: impl Into<String>) {
    ui.add(egui::Label::new(RichText::new(text).color(SOFT)).wrap());
}

pub fn small(ui: &mut Ui, text: impl Into<String>) {
    small_in(ui, text, SOFT);
}

pub fn small_in(ui: &mut Ui, text: impl Into<String>, color: Color32) {
    ui.add(egui::Label::new(RichText::new(text).small().color(color)).wrap());
}

pub fn rule(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().rect_filled(r, 0.0, RAISED);
}

/// The frame of a dialog.
pub fn dialog() -> Frame {
    let shadow = Shadow { offset: [0, 6], blur: 24, spread: 0, color: Color32::from_black_alpha(120) };
    Frame::new().fill(PANEL).stroke(Stroke::new(1.0, LINE)).corner_radius(10).inner_margin(Margin::symmetric(22, 18)).shadow(shadow)
}

/// A box with a coloured edge, for something the person should see.
pub fn note<R>(ui: &mut Ui, color: Color32, add: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::new()
        .fill(BACK.lerp_to_gamma(color, 0.13))
        .stroke(Stroke::new(1.0, BACK.lerp_to_gamma(color, 0.5)))
        .corner_radius(6)
        .inner_margin(Margin::symmetric(12, 9))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// A number with a word under it.
pub fn number(ui: &mut Ui, value: &str, word: &str, width: f32) {
    Frame::new().fill(BACK).corner_radius(5).inner_margin(Margin::symmetric(6, 7)).show(ui, |ui| {
        ui.set_width(width - 12.0);
        ui.vertical_centered(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(RichText::new(value).font(FontId::new(16.0, bold())));
            ui.label(RichText::new(word).size(11.0).color(SOFT));
        });
    });
}

pub fn bar(ui: &mut Ui, part: f32) {
    ui.add(egui::ProgressBar::new(part.clamp(0.0, 1.0)).desired_height(7.0).fill(GREEN_HOVER));
}
