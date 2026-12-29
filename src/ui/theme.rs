//! Оформление приложения в стиле Windows 11: светлая и тёмная темы, Segoe UI, акцент #0067C0.
//!
//! Цвета — функции (`c_card()`, `c_text()` и т. д.), возвращающие цвет активной темы.
//! Активная тема хранится в thread-local флаге и переключается во время работы.

use eframe::egui::{
    self, Align2, Button, Color32, Context, CursorIcon, FontData, FontDefinitions, FontFamily,
    FontId, Frame, Margin, Response, RichText, Rounding, Sense, Stroke, TextStyle, Ui, Vec2,
};
use std::cell::Cell;

thread_local! {
    static DARK: Cell<bool> = const { Cell::new(false) };
}

/// Включить (true) или выключить (false) тёмную тему.
pub fn set_dark(dark: bool) {
    DARK.with(|d| d.set(dark));
}

/// Активна ли тёмная тема.
pub fn is_dark() -> bool {
    DARK.with(|d| d.get())
}

fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}
fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

macro_rules! theme_colors {
    ($( $name:ident => ($light:expr, $dark:expr) ),* $(,)?) => {
        $(
            /// Цвет активной темы (светлая / тёмная).
            #[inline]
            pub fn $name() -> Color32 {
                if is_dark() { $dark } else { $light }
            }
        )*
    };
}

theme_colors! {
    // Акцент: яркий — для обводок, подсветки, текста; fill — для заливки основных кнопок.
    c_accent => (rgb(0x00, 0x67, 0xC0), rgb(0x5D, 0xBE, 0xFF)),
    c_accent_fill => (rgb(0x00, 0x67, 0xC0), rgb(0x1B, 0x6F, 0xC4)),
    c_accent_hover => (rgb(0x19, 0x77, 0xCF), rgb(0x25, 0x80, 0xD8)),
    c_accent_pressed => (rgb(0x00, 0x54, 0x9F), rgb(0x15, 0x5E, 0xAB)),
    c_accent_dark => (rgb(0x00, 0x54, 0x9F), rgb(0x8C, 0xCB, 0xFF)),
    c_accent_soft => (rgb(0xE8, 0xF1, 0xFB), rgb(0x1C, 0x38, 0x52)),

    // Фоны и рамки
    c_window_bg => (rgb(0xF3, 0xF3, 0xF3), rgb(0x1F, 0x1F, 0x1F)),
    c_panel_bg => (rgb(0xFA, 0xFA, 0xFA), rgb(0x26, 0x27, 0x2A)),
    c_card => (rgb(0xFF, 0xFF, 0xFF), rgb(0x2D, 0x2E, 0x32)),
    c_input_bg => (rgb(0xFF, 0xFF, 0xFF), rgb(0x1B, 0x1C, 0x1F)),
    c_control_bg => (rgb(0xFC, 0xFC, 0xFC), rgb(0x32, 0x33, 0x37)),
    c_control_hover => (rgb(0xF2, 0xF2, 0xF2), rgb(0x3C, 0x3E, 0x44)),
    c_control_pressed => (rgb(0xE7, 0xE8, 0xEA), rgb(0x46, 0x49, 0x50)),
    c_control_open => (rgb(0xEF, 0xF0, 0xF2), rgb(0x3A, 0x3C, 0x42)),
    c_control_disabled_bg => (rgb(0xF4, 0xF5, 0xF6), rgb(0x2A, 0x2B, 0x2E)),
    c_control_disabled_fg => (rgb(0xC0, 0xC6, 0xCD), rgb(0x60, 0x64, 0x6C)),
    c_border => (rgb(0xE3, 0xE3, 0xE3), rgb(0x3B, 0x3C, 0x40)),
    c_border_strong => (rgb(0xCF, 0xD3, 0xD8), rgb(0x4E, 0x50, 0x57)),
    c_border_hover => (rgb(0xBC, 0xC0, 0xC6), rgb(0x67, 0x6B, 0x73)),
    c_status_bg => (rgb(0xF0, 0xF1, 0xF3), rgb(0x24, 0x25, 0x28)),
    c_code_bg => (rgb(0xF4, 0xF6, 0xF8), rgb(0x22, 0x24, 0x28)),
    c_faint_bg => (rgb(0xF1, 0xF3, 0xF6), rgb(0x2B, 0x2D, 0x31)),

    // Текст
    c_text => (rgb(0x1B, 0x1B, 0x1B), rgb(0xF2, 0xF2, 0xF2)),
    c_text_dim => (rgb(0x5F, 0x63, 0x68), rgb(0xB2, 0xB5, 0xBA)),
    c_text_faint => (rgb(0x8A, 0x8F, 0x94), rgb(0x86, 0x8A, 0x91)),

    // Нейтральные плашки и статусы
    c_neutral_bg => (rgb(0xEC, 0xEE, 0xF1), rgb(0x3A, 0x3C, 0x42)),
    c_neutral_border => (rgb(0xD5, 0xD9, 0xDE), rgb(0x4C, 0x4F, 0x56)),
    c_success => (rgb(0x0F, 0x7B, 0x0F), rgb(0x6F, 0xD3, 0x7A)),
    c_success_bg => (rgb(0xDF, 0xF6, 0xDD), rgb(0x1E, 0x3A, 0x25)),
    c_warn => (rgb(0x9D, 0x5D, 0x00), rgb(0xF0, 0xB7, 0x5A)),
    c_warn_bg => (rgb(0xFF, 0xF4, 0xCE), rgb(0x3E, 0x31, 0x17)),
    c_danger => (rgb(0xC4, 0x2B, 0x1C), rgb(0xFF, 0x8A, 0x80)),
    c_danger_bg => (rgb(0xFD, 0xE7, 0xE4), rgb(0x45, 0x22, 0x1F)),
    c_danger_fill => (rgb(0xC4, 0x2B, 0x1C), rgb(0xB8, 0x36, 0x2B)),
    c_danger_btn_bg => (rgb(0xFF, 0xF6, 0xF5), rgb(0x3A, 0x23, 0x21)),
    c_danger_btn_border => (rgb(0xF0, 0xC4, 0xBF), rgb(0x6B, 0x3A, 0x35)),

    // Сигнальные цвета живой схемы
    c_sig_high => (rgb(0xD6, 0x45, 0x41), rgb(0xFF, 0x6E, 0x6A)),
    c_sig_low => (rgb(0x2F, 0x80, 0xED), rgb(0x5F, 0xAE, 0xFF)),
    c_sig_pullup => (rgb(0xD9, 0x9A, 0x2B), rgb(0xE8, 0xB1, 0x4C)),
    c_sig_float => (rgb(0x9A, 0xA3, 0xAE), rgb(0x8A, 0x94, 0xA0)),
    c_sig_conflict => (rgb(0xD6, 0x33, 0x6C), rgb(0xFF, 0x62, 0xA0)),

    // Полотно схемы
    c_canvas_bg => (rgb(0xF7, 0xF8, 0xFA), rgb(0x1B, 0x1C, 0x1F)),
    c_grid_dot => (rgb(0xD8, 0xDD, 0xE5), rgb(0x2D, 0x2F, 0x34)),
    c_grid_dot_major => (rgb(0xBF, 0xC8, 0xD4), rgb(0x3D, 0x40, 0x47)),
    c_overlay_bg => (rgba(0xFC, 0xFC, 0xFD, 0xF2), rgba(0x2A, 0x2C, 0x31, 0xF4)),
    c_overlay_soft => (rgba(0xFA, 0xFB, 0xFC, 0xF0), rgba(0x26, 0x28, 0x2D, 0xF0)),

    // Строки списков и дизассемблера
    c_row_hover => (rgb(0xF3, 0xF5, 0xF7), rgb(0x2F, 0x32, 0x38)),
    c_bp_bg => (rgb(0xFD, 0xEC, 0xEA), rgb(0x3D, 0x25, 0x24)),
    c_bp_text => (rgb(0x9E, 0x25, 0x1B), rgb(0xFF, 0x9E, 0x93)),
    c_gutter_dot => (rgb(0xCF, 0xD4, 0xDA), rgb(0x56, 0x5A, 0x62)),
    c_blank_dot => (rgb(0xC5, 0xCA, 0xD1), rgb(0x4A, 0x4E, 0x56)),
    c_slider_rail => (rgb(0xD0, 0xD5, 0xDD), rgb(0x4A, 0x4D, 0x55)),
}

/// Цвет текста и значков на акцентной/опасной заливке (белый в обеих темах).
pub fn c_on_accent() -> Color32 {
    Color32::WHITE
}

/// Полупрозрачный акцентный цвет (подсветка выделения, ореолы).
pub fn accent_alpha(a: u8) -> Color32 {
    if is_dark() {
        Color32::from_rgba_unmultiplied(0x5D, 0xBE, 0xFF, a)
    } else {
        Color32::from_rgba_unmultiplied(0, 103, 192, a)
    }
}

/// Цвет подложки под активные элементы (выделение в egui).
pub fn selection_bg() -> Color32 {
    if is_dark() {
        Color32::from_rgba_unmultiplied(0x5D, 0xBE, 0xFF, 58)
    } else {
        Color32::from_rgba_unmultiplied(0, 103, 192, 48)
    }
}

pub const MONO_BOLD: &str = "bold";

pub fn bold_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(MONO_BOLD.into()))
}

pub fn mono_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

/// Установить шрифты (Segoe UI / Consolas), палитру и отступы.
pub fn install(ctx: &Context) {
    let mut fonts = FontDefinitions::default();

    let load = |file: &str| -> Option<Vec<u8>> {
        let path = format!(r"C:\Windows\Fonts\{}", file);
        std::fs::read(path).ok()
    };

    let regular = load("segoeui.ttf");
    let bold = load("segoeuib.ttf");
    let mono = load("consola.ttf");
    let mono_bold = load("consolab.ttf");

    if let Some(b) = regular {
        fonts.font_data.insert("segoe".to_owned(), FontData::from_owned(b));
    }
    if let Some(b) = bold {
        fonts.font_data.insert("segoe-bold".to_owned(), FontData::from_owned(b));
    }
    if let Some(b) = mono {
        fonts.font_data.insert("consolas".to_owned(), FontData::from_owned(b));
    }
    if let Some(b) = mono_bold {
        fonts.font_data.insert("consolas-bold".to_owned(), FontData::from_owned(b));
    }

    let prop_default = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mono_default = fonts
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();

    if fonts.font_data.contains_key("segoe") {
        let mut prop = vec!["segoe".to_owned()];
        prop.extend(prop_default.iter().cloned());
        fonts.families.insert(FontFamily::Proportional, prop);

        let mut b = vec![if fonts.font_data.contains_key("segoe-bold") {
            "segoe-bold".to_owned()
        } else {
            "segoe".to_owned()
        }];
        b.extend(prop_default.iter().cloned());
        fonts.families.insert(FontFamily::Name(MONO_BOLD.into()), b);
    } else {
        fonts
            .families
            .insert(FontFamily::Name(MONO_BOLD.into()), prop_default.clone());
    }

    if fonts.font_data.contains_key("consolas") {
        let mut m = vec!["consolas".to_owned()];
        m.extend(mono_default.iter().cloned());
        fonts.families.insert(FontFamily::Monospace, m);
    }

    ctx.set_fonts(fonts);
    apply_style(ctx);
}

/// Применить визуальный стиль активной темы (вызывается при запуске и при переключении темы).
pub fn apply_style(ctx: &Context) {
    let mut style = (*ctx.style()).clone();
    style.visuals = active_visuals();
    style.spacing.item_spacing = Vec2::new(8.0, 6.0);
    style.spacing.button_padding = Vec2::new(10.0, 4.0);
    style.spacing.menu_margin = Margin::same(6.0);
    style.spacing.window_margin = Margin::same(12.0);
    style.spacing.interact_size.y = 26.0;
    style.spacing.combo_width = 96.0;
    style.spacing.indent = 16.0;

    style
        .text_styles
        .insert(TextStyle::Body, FontId::new(13.5, FontFamily::Proportional));
    style
        .text_styles
        .insert(TextStyle::Button, FontId::new(13.5, FontFamily::Proportional));
    style
        .text_styles
        .insert(TextStyle::Small, FontId::new(11.5, FontFamily::Proportional));
    style.text_styles.insert(TextStyle::Heading, bold_font(19.0));
    style.text_styles.insert(TextStyle::Monospace, mono_font(12.5));
    ctx.set_style(style);
}

fn active_visuals() -> egui::Visuals {
    let d = is_dark();
    let mut v = if d {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    v.dark_mode = d;
    v.override_text_color = Some(c_text());
    v.panel_fill = c_window_bg();
    v.window_fill = c_panel_bg();
    v.extreme_bg_color = c_input_bg();
    v.faint_bg_color = c_faint_bg();
    v.code_bg_color = c_code_bg();
    v.hyperlink_color = c_accent();
    v.warn_fg_color = c_warn();
    v.error_fg_color = c_danger();
    v.window_stroke = Stroke::new(1.0, c_border_strong());
    v.window_rounding = Rounding::same(8.0);
    v.menu_rounding = Rounding::same(6.0);
    v.window_shadow = egui::epaint::Shadow {
        offset: Vec2::new(0.0, 5.0),
        blur: 20.0,
        spread: 0.0,
        color: Color32::from_black_alpha(if d { 120 } else { 42 }),
    };
    v.popup_shadow = egui::epaint::Shadow {
        offset: Vec2::new(0.0, 3.0),
        blur: 10.0,
        spread: 0.0,
        color: Color32::from_black_alpha(if d { 100 } else { 32 }),
    };
    v.selection.bg_fill = selection_bg();
    v.selection.stroke = Stroke::new(1.0, c_accent());

    v.widgets.noninteractive.bg_fill = c_panel_bg();
    v.widgets.noninteractive.weak_bg_fill = c_panel_bg();
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, c_border());
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, c_text());
    v.widgets.noninteractive.rounding = Rounding::same(5.0);
    v.widgets.noninteractive.expansion = 0.0;

    v.widgets.inactive.bg_fill = c_control_bg();
    v.widgets.inactive.weak_bg_fill = c_control_bg();
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, c_border_strong());
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, c_text());
    v.widgets.inactive.rounding = Rounding::same(5.0);
    v.widgets.inactive.expansion = 0.0;

    v.widgets.hovered.bg_fill = c_control_hover();
    v.widgets.hovered.weak_bg_fill = c_control_hover();
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, c_border_hover());
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, c_text());
    v.widgets.hovered.rounding = Rounding::same(5.0);
    v.widgets.hovered.expansion = 0.0;

    v.widgets.active.bg_fill = c_control_pressed();
    v.widgets.active.weak_bg_fill = c_control_pressed();
    v.widgets.active.bg_stroke = Stroke::new(1.0, c_border_hover());
    v.widgets.active.fg_stroke = Stroke::new(1.0, c_text());
    v.widgets.active.rounding = Rounding::same(5.0);
    v.widgets.active.expansion = 0.0;

    v.widgets.open.bg_fill = c_control_open();
    v.widgets.open.weak_bg_fill = c_control_open();
    v.widgets.open.bg_stroke = Stroke::new(1.0, c_border_strong());
    v.widgets.open.fg_stroke = Stroke::new(1.0, c_text());
    v.widgets.open.rounding = Rounding::same(5.0);
    v.widgets.open.expansion = 0.0;
    v
}

// ---------------------------------------------------------------------------
// Общие элементы интерфейса
// ---------------------------------------------------------------------------

pub fn card_frame() -> Frame {
    Frame::none()
        .fill(c_card())
        .stroke(Stroke::new(1.0, c_border()))
        .rounding(Rounding::same(7.0))
        .inner_margin(Margin::same(10.0))
}

pub fn section_title(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(bold_font(13.5)).color(c_text()));
}

pub fn dim_label(ui: &mut Ui, text: impl Into<String>) {
    ui.label(RichText::new(text.into()).size(12.0).color(c_text_dim()));
}

pub fn accent_button(ui: &mut Ui, text: &str) -> Response {
    let btn = Button::new(
        RichText::new(text)
            .color(c_on_accent())
            .font(bold_font(13.0)),
    )
    .fill(c_accent_fill())
    .stroke(Stroke::NONE)
    .rounding(Rounding::same(5.0))
    .min_size(Vec2::new(0.0, 28.0));
    ui.add(btn)
}

pub fn danger_button(ui: &mut Ui, text: &str) -> Response {
    let btn = Button::new(RichText::new(text).color(c_on_accent()))
        .fill(c_danger_fill())
        .stroke(Stroke::NONE)
        .rounding(Rounding::same(5.0))
        .min_size(Vec2::new(0.0, 28.0));
    ui.add(btn)
}

/// Небольшая цветная плашка-статус.
pub fn pill(ui: &mut Ui, text: &str, fg: Color32, bg: Color32) -> Response {
    Frame::none()
        .fill(bg)
        .rounding(Rounding::same(9.0))
        .inner_margin(Margin::symmetric(7.0, 2.0))
        .show(ui, |ui| {
            ui.label(RichText::new(text).font(bold_font(11.0)).color(fg));
        })
        .response
}

/// Карточка элемента библиотеки с двумя строками текста.
pub fn library_item(
    ui: &mut Ui,
    title: &str,
    subtitle: &str,
    dot: Option<Color32>,
    tooltip: &str,
) -> bool {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 43.0), Sense::click());
    let hovered = resp.hovered();
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let r = rect.shrink2(Vec2::new(0.0, 1.0));
        let bg = if hovered { c_accent_soft() } else { c_card() };
        let stroke = if hovered {
            Stroke::new(1.0, c_accent())
        } else {
            Stroke::new(1.0, c_border())
        };
        p.rect(r, Rounding::same(6.0), bg, stroke);
        let mut x = r.left() + 10.0;
        if let Some(c) = dot {
            p.circle_filled(egui::pos2(x + 5.0, r.center().y), 4.2, c);
            x += 16.0;
        }
        p.text(
            egui::pos2(x, r.top() + 13.0),
            Align2::LEFT_CENTER,
            title,
            bold_font(12.8),
            c_text(),
        );
        p.text(
            egui::pos2(x, r.top() + 29.0),
            Align2::LEFT_CENTER,
            subtitle,
            FontId::proportional(10.6),
            c_text_dim(),
        );
    }
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    // Элемент добавляется на схему двойным щелчком (одиночный только подсвечивает карточку).
    resp.on_hover_text(format!(
        "{}\nДвойной щелчок — добавить на схему",
        tooltip
    ))
    .double_clicked()
}

/// Разделительная вертикальная черта для панелей инструментов.
pub fn vsep(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(9.0, 26.0), Sense::hover());
    ui.painter().line_segment(
        [
            egui::pos2(rect.center().x, rect.top() + 2.0),
            egui::pos2(rect.center().x, rect.bottom() - 2.0),
        ],
        Stroke::new(1.0, c_border_strong()),
    );
}

/// Горизонтальная линия-разделитель.
pub fn hline(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 7.0), Sense::hover());
    ui.painter().line_segment(
        [
            egui::pos2(rect.left(), rect.center().y),
            egui::pos2(rect.right(), rect.center().y),
        ],
        Stroke::new(1.0, c_border()),
    );
}

pub fn fmt_int(n: u64) -> String {
    let s = n.to_string();
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in b.iter().enumerate() {
        if i > 0 && (b.len() - i) % 3 == 0 {
            out.push('\u{2009}');
        }
        out.push(*c as char);
    }
    out
}

pub fn fmt_hz(hz: u32) -> String {
    let m = hz as f64 / 1_000_000.0;
    if (m - m.round()).abs() < 0.005 {
        format!("{:.0} МГц", m)
    } else if (m * 10.0 - (m * 10.0).round()).abs() < 0.05 {
        format!("{:.1} МГц", m)
    } else {
        format!("{:.2} МГц", m)
    }
}

pub fn fmt_secs(sec: f64) -> String {
    if sec < 1e-3 {
        format!("{:.1} мкс", sec * 1e6)
    } else if sec < 1.0 {
        format!("{:.1} мс", sec * 1e3)
    } else {
        format!("{:.2} с", sec)
    }
}
