//! Отрисовка компонентов схемы (микроконтроллеры, модули, пользовательские элементы).

use super::canvas::{DrawCtx, View};
use crate::avr::Chip;
use crate::schematic::*;
use crate::sim::PinSignal;
use crate::ui::theme::*;
use eframe::egui::{pos2, Align2, Color32, FontId, Painter, Pos2, Rect, Rounding, Shape, Stroke};
use std::collections::HashMap;

pub fn signal_color(s: PinSignal) -> Color32 {
    if s.conflict {
        c_sig_conflict()
    } else if s.high_drive {
        c_sig_high()
    } else if s.pull_up {
        c_sig_pullup()
    } else if s.low_drive {
        c_sig_low()
    } else {
        c_sig_float()
    }
}

pub fn signal_text(s: PinSignal) -> &'static str {
    if s.conflict {
        "конфликт уровней (КЗ)"
    } else if s.high_drive {
        "высокий уровень"
    } else if s.pull_up {
        "подтяжка к питанию"
    } else if s.low_drive {
        "низкий уровень"
    } else {
        "высокий импеданс (обрыв)"
    }
}

pub fn pin_color(signals: &HashMap<(u32, usize), PinSignal>, comp: u32, pin: usize) -> Color32 {
    signal_color(signals.get(&(comp, pin)).copied().unwrap_or_default())
}

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

fn blend(a: [u8; 3], b: [u8; 3], t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    Color32::from_rgb(
        (a[0] as f32 * (1.0 - t) + b[0] as f32 * t) as u8,
        (a[1] as f32 * (1.0 - t) + b[1] as f32 * t) as u8,
        (a[2] as f32 * (1.0 - t) + b[2] as f32 * t) as u8,
    )
}

fn darken(c: [u8; 3], f: f32) -> Color32 {
    Color32::from_rgb(
        (c[0] as f32 * f) as u8,
        (c[1] as f32 * f) as u8,
        (c[2] as f32 * f) as u8,
    )
}

pub fn draw_component(
    p: &Painter,
    d: &DrawCtx,
    c: &Component,
    _lay: &Layout,
    body: Rect,
) {
    let z = d.view.zoom;
    match &c.kind {
        CompKind::Mcu { chip } => draw_mcu(p, d, c, body, *chip),
        CompKind::Led { color } => draw_led(p, d, c, body, *color),
        CompKind::Button { latching } => draw_button(p, d, c, body, *latching),
        CompKind::Relay => draw_relay(p, d, c, body),
        CompKind::Tm1637 => draw_tm(p, d, c, body),
        CompKind::Ds18b20 => draw_ds(p, d, c, body),
        CompKind::Ds1307 => draw_ds1307(p, d, c, body),
        CompKind::SegDisplay { common_anode } => draw_seg_display(p, d, c, body, *common_anode),
        CompKind::Tm1650 { keyboard } => draw_tm1650(p, d, c, body, *keyboard),
        CompKind::Keyboard { rows, cols } => draw_keyboard(p, d, c, body, *rows, *cols),
        CompKind::Pot { pos } => draw_pot(p, body, *pos, z),
        CompKind::Custom { def } => {
            // Поведение пользовательского модуля определяется его определением.
            match d.sch.custom_def(def).map(|x| &x.kind) {
                Some(CustomKind::Indicator { color }) => draw_led(p, d, c, body, *color),
                Some(CustomKind::Button) => draw_button(p, d, c, body, false),
                Some(CustomKind::Relay) => draw_relay(p, d, c, body),
                Some(CustomKind::Connector { pins }) => draw_connector(p, body, *pins, z),
                None => {
                    let r = Rounding::same((7.0 * z).clamp(3.0, 8.0));
                    p.rect(body, r, c_card(), Stroke::new(1.4, c_border_strong()));
                    p.text(
                        body.center(),
                        Align2::CENTER_CENTER,
                        "?",
                        bold_font(14.0),
                        c_text_faint(),
                    );
                }
            }
        }
    }
    if d.sel_comp == Some(c.id) {
        let r = Rounding::same((7.0 * z).clamp(3.0, 8.0) + 4.0);
        p.rect_stroke(
            body.expand((4.0 * z).clamp(3.0, 6.0)),
            r,
            Stroke::new(2.0, c_accent()),
        );
    }
}

fn draw_mcu(p: &Painter, d: &DrawCtx, c: &Component, body: Rect, chip: Chip) {
    let z = d.view.zoom;
    let round = Rounding::same((7.0 * z).clamp(3.0, 8.0));
    let fill = Color32::from_rgb(0x2E, 0x34, 0x40);
    let edge = Color32::from_rgb(0x1A, 0x1F, 0x28);
    p.rect(body, round, fill, Stroke::new((1.5 * z).clamp(1.0, 2.0), edge));

    // Полукруглый вырез сверху (имитация DIP-корпуса).
    let notch = (6.5 * z).clamp(3.0, 9.0);
    p.circle_filled(pos2(body.center().x, body.top()), notch, c_canvas_bg());
    // Метка первого вывода.
    p.circle_filled(
        pos2(body.left() + 12.0 * z, body.top() + 12.0 * z),
        (3.0 * z).clamp(1.5, 4.0),
        Color32::from_rgb(0xB8, 0xC0, 0xCC),
    );

    let name_size = (15.0 * z).clamp(10.0, 20.0);
    p.text(
        pos2(body.center().x, body.center().y - 2.0 * z),
        Align2::CENTER_CENTER,
        chip.name(),
        bold_font(name_size),
        Color32::from_rgb(0xF2, 0xF4, 0xF8),
    );
    p.text(
        pos2(body.center().x, body.center().y + 14.0 * z),
        Align2::CENTER_CENTER,
        "AVR · 8 бит",
        FontId::proportional((9.5 * z).clamp(7.0, 12.0)),
        Color32::from_rgb(0xA9, 0xB3, 0xC2),
    );

    if z >= 0.52 {
        let lay = d.sch.layout(c);
        let names = mcu_pin_names(chip);
        let fs = (8.6 * z).clamp(7.2, 10.4);
        let color = Color32::from_rgb(0xD9, 0xDF, 0xE7);
        for (i, pg) in lay.pins.iter().enumerate() {
            let Some(pname) = names.get(i) else { continue };
            let y = body.top() + pg.y * z;
            if pg.dx < 0.0 {
                p.text(
                    pos2(body.left() + 5.0 * z, y),
                    Align2::LEFT_CENTER,
                    *pname,
                    FontId::proportional(fs),
                    color,
                );
            } else {
                p.text(
                    pos2(body.right() - 5.0 * z, y),
                    Align2::RIGHT_CENTER,
                    *pname,
                    FontId::proportional(fs),
                    color,
                );
            }
        }
    }
}

fn draw_led(p: &Painter, d: &DrawCtx, c: &Component, body: Rect, col: [u8; 3]) {
    let z = d.view.zoom;
    let on = d.sim.led_on.get(&c.id).copied().unwrap_or(false);
    let cx = body.center().x;
    let cy = body.top() + 34.0 * z;
    let r = 18.0 * z;
    let anchor_y = body.top() + 20.0 * z;
    let metal = Color32::from_rgb(0x8D, 0x95, 0x9F);
    let lead = Stroke::new((2.2 * z).clamp(1.4, 3.0), metal);
    p.line_segment([pos2(body.left(), anchor_y), pos2(cx - r * 0.76, anchor_y)], lead);
    p.line_segment([pos2(body.right(), anchor_y), pos2(cx + r * 0.76, anchor_y)], lead);

    if on {
        for i in (1..=4u8).rev() {
            let rr = r + (5.0 * i as f32) * z;
            let a = 20u8.saturating_sub(i * 3);
            p.circle_filled(
                pos2(cx, cy),
                rr,
                Color32::from_rgba_unmultiplied(col[0], col[1], col[2], a),
            );
        }
    }
    let fill = if on {
        rgb(col)
    } else {
        blend(col, [212, 216, 222], 0.76)
    };
    let stroke = if on {
        darken(col, 0.65)
    } else {
        Color32::from_rgb(0x8F, 0x97, 0xA3)
    };
    p.circle(pos2(cx, cy), r, fill, Stroke::new((1.6 * z).clamp(1.0, 2.2), stroke));
    // Блик.
    p.circle_filled(
        pos2(cx - r * 0.32, cy - r * 0.36),
        r * 0.24,
        Color32::from_white_alpha(if on { 120 } else { 175 }),
    );
    if on {
        p.circle_filled(
            pos2(cx, cy),
            r * 0.5,
            Color32::from_rgba_unmultiplied(255, 255, 255, 28),
        );
    }
}

fn draw_button(p: &Painter, d: &DrawCtx, c: &Component, body: Rect, latching: bool) {
    let z = d.view.zoom;
    let pressed = d.sim.pressed.contains(&c.id) || d.sim.latched.contains(&c.id);
    let round = Rounding::same((7.0 * z).clamp(3.0, 8.0));
    let fill = if pressed {
        c_accent_soft()
    } else {
        c_card()
    };
    let edge = if pressed {
        c_accent()
    } else {
        Color32::from_rgb(0x9F, 0xA7, 0xB2)
    };
    p.rect(body, round, fill, Stroke::new((1.5 * z).clamp(1.0, 2.0), edge));

    let anchor_y = body.top() + 20.0 * z;
    let x1 = body.left() + 16.0 * z;
    let x2 = body.right() - 16.0 * z;
    let cx = body.center().x;
    let metal = Color32::from_rgb(0x8D, 0x95, 0x9F);
    let lead = Stroke::new((2.2 * z).clamp(1.4, 2.8), metal);
    p.line_segment([pos2(body.left(), anchor_y), pos2(x1, anchor_y)], lead);
    p.line_segment([pos2(x2, anchor_y), pos2(body.right(), anchor_y)], lead);
    let cr = (2.7 * z).clamp(1.6, 3.6);
    p.circle_filled(pos2(x1, anchor_y), cr, c_text_dim());
    p.circle_filled(pos2(x2, anchor_y), cr, c_text_dim());

    let bar_y = anchor_y - if pressed { 0.0 } else { 6.0 * z };
    let bar_col = if pressed {
        c_accent()
    } else {
        c_text_dim()
    };
    p.line_segment(
        [pos2(x1, bar_y), pos2(x2, bar_y)],
        Stroke::new((3.0 * z).clamp(1.8, 4.0), bar_col),
    );
    let cap_y = bar_y - 8.0 * z;
    let cap_r = (6.0 * z).clamp(3.4, 8.0);
    p.line_segment(
        [pos2(cx, bar_y), pos2(cx, cap_y)],
        Stroke::new((2.2 * z).clamp(1.4, 3.0), bar_col),
    );
    p.circle(
        pos2(cx, cap_y),
        cap_r,
        if pressed {
            c_accent()
        } else {
            c_control_open()
        },
        Stroke::new(
            (1.4 * z).clamp(1.0, 2.0),
            if pressed {
                c_accent_dark()
            } else {
                Color32::from_rgb(0x8F, 0x97, 0xA3)
            },
        ),
    );

    let caption = if latching {
        "фиксатор"
    } else if pressed {
        "нажата"
    } else {
        "кнопка"
    };
    p.text(
        pos2(cx, body.bottom() - 10.0 * z),
        Align2::CENTER_CENTER,
        caption,
        FontId::proportional((9.2 * z).clamp(7.4, 11.0)),
        if pressed { c_accent_dark() } else { c_text_dim() },
    );
}

fn draw_relay(p: &Painter, d: &DrawCtx, c: &Component, body: Rect) {
    let z = d.view.zoom;
    let on = d.sim.relay_on.get(&c.id).copied().unwrap_or(false);
    let round = Rounding::same((7.0 * z).clamp(3.0, 8.0));
    p.rect(body, round, c_card(), Stroke::new(1.5, c_border_strong()));

    // Катушка слева.
    let in_y = body.top() + 20.0 * z;
    let gnd_y = body.top() + 60.0 * z;
    let cx = body.left() + 24.0 * z;
    let top = body.top() + 28.0 * z;
    let bot = body.top() + 52.0 * z;
    let lead = Stroke::new(
        (1.8 * z).clamp(1.2, 2.4),
        c_text_dim(),
    );
    p.line_segment([pos2(body.left(), in_y), pos2(cx, in_y)], lead);
    p.line_segment([pos2(cx, in_y), pos2(cx, top)], lead);
    p.line_segment([pos2(body.left(), gnd_y), pos2(cx, gnd_y)], lead);
    p.line_segment([pos2(cx, gnd_y), pos2(cx, bot)], lead);

    let coil = Rect::from_min_max(pos2(cx - 10.0 * z, top), pos2(cx + 10.0 * z, bot));
    p.rect(
        coil,
        Rounding::same((2.5 * z).clamp(1.0, 4.0)),
        if on {
            c_accent_soft()
        } else {
            c_neutral_bg()
        },
        Stroke::new(
            (1.5 * z).clamp(1.0, 2.0),
            if on {
                c_accent()
            } else {
                Color32::from_rgb(0x7B, 0x85, 0x93)
            },
        ),
    );
    if on {
        for k in 1..4 {
            let y = top + (bot - top) * k as f32 / 4.0;
            p.line_segment(
                [pos2(coil.left() + 2.0 * z, y), pos2(coil.right() - 2.0 * z, y)],
                Stroke::new(1.1, c_accent()),
            );
        }
    }

    // Переключающая группа контактов справа: COM, NO, NC.
    let com_y = body.top() + 20.0 * z;
    let no_y = body.top() + 40.0 * z;
    let nc_y = body.top() + 60.0 * z;
    let pivot = pos2(body.left() + 47.0 * z, com_y);
    let contact_x = body.right() - 14.0 * z;
    let wire_col = c_text_dim();
    p.line_segment(
        [pos2(body.right(), com_y), pivot],
        Stroke::new((1.8 * z).clamp(1.2, 2.4), wire_col),
    );
    p.line_segment(
        [pos2(body.right(), no_y), pos2(contact_x, no_y)],
        Stroke::new((1.8 * z).clamp(1.2, 2.4), wire_col),
    );
    p.line_segment(
        [pos2(body.right(), nc_y), pos2(contact_x, nc_y)],
        Stroke::new((1.8 * z).clamp(1.2, 2.4), wire_col),
    );
    let dot_r = (3.0 * z).clamp(1.6, 4.0);
    p.circle_filled(pos2(contact_x, no_y), dot_r, if on { c_accent() } else { Color32::from_rgb(0x8D, 0x95, 0x9F) });
    p.circle_filled(pos2(contact_x, nc_y), dot_r, if on { Color32::from_rgb(0x8D, 0x95, 0x9F) } else { c_accent() });
    p.circle_filled(pivot, (3.4 * z).clamp(1.8, 4.2), c_text_dim());
    let target = if on {
        pos2(contact_x, no_y)
    } else {
        pos2(contact_x, nc_y)
    };
    p.line_segment(
        [pivot, target],
        Stroke::new((2.8 * z).clamp(1.6, 3.6), if on { c_accent() } else { c_text_dim() }),
    );
}

fn hseg(p: &Painter, cx: f32, cy: f32, hl: f32, th: f32, color: Color32) {
    if hl <= 0.2 {
        return;
    }
    let t = th * 0.5;
    let pts = vec![
        pos2(cx - hl, cy),
        pos2(cx - hl + t, cy - t),
        pos2(cx + hl - t, cy - t),
        pos2(cx + hl, cy),
        pos2(cx + hl - t, cy + t),
        pos2(cx - hl + t, cy + t),
    ];
    p.add(Shape::convex_polygon(pts, color, Stroke::NONE));
}

fn vseg(p: &Painter, cx: f32, cy: f32, vl: f32, th: f32, color: Color32) {
    if vl <= 0.2 {
        return;
    }
    let t = th * 0.5;
    let pts = vec![
        pos2(cx, cy - vl),
        pos2(cx + t, cy - vl + t),
        pos2(cx + t, cy + vl - t),
        pos2(cx, cy + vl),
        pos2(cx - t, cy + vl - t),
        pos2(cx - t, cy - vl + t),
    ];
    p.add(Shape::convex_polygon(pts, color, Stroke::NONE));
}

fn draw_digit(p: &Painter, seg: u8, x0: f32, y0: f32, x1: f32, y1: f32, th: f32, lit: Color32, ghost: Color32) {
    let cx = (x0 + x1) * 0.5;
    let ym = (y0 + y1) * 0.5;
    let hl = ((x1 - x0) - th) * 0.5;
    let vl = ((ym - y0) - th) * 0.5;
    let c = |bit: u8| if seg & (1 << bit) != 0 { lit } else { ghost };
    hseg(p, cx, y0, hl, th, c(0)); // a
    vseg(p, x1, (y0 + ym) * 0.5, vl, th, c(1)); // b
    vseg(p, x1, (ym + y1) * 0.5, vl, th, c(2)); // c
    hseg(p, cx, y1, hl, th, c(3)); // d
    vseg(p, x0, (ym + y1) * 0.5, vl, th, c(4)); // e
    vseg(p, x0, (y0 + ym) * 0.5, vl, th, c(5)); // f
    hseg(p, cx, ym, hl, th, c(6)); // g
}

fn draw_tm(p: &Painter, d: &DrawCtx, c: &Component, body: Rect) {
    let z = d.view.zoom;
    let round = Rounding::same((7.0 * z).clamp(3.0, 8.0));
    p.rect(body, round, Color32::from_rgb(0x23, 0x27, 0x2E), Stroke::new((1.5 * z).clamp(1.0, 2.0), Color32::from_rgb(0x0F, 0x12, 0x16)));

    let panel = Rect::from_min_max(
        pos2(body.left() + 7.0 * z, body.top() + 8.0 * z),
        pos2(body.right() - 7.0 * z, body.bottom() - 8.0 * z),
    );
    p.rect(panel, Rounding::same((3.0 * z).clamp(1.5, 5.0)), Color32::from_rgb(0x08, 0x0A, 0x0C), Stroke::NONE);

    let tm = d.sim.tm.get(&c.id);
    let on = tm.map_or(false, |t| t.on);
    let bright = tm.map(|t| t.brightness).unwrap_or(0);
    let segs = tm.map(|t| t.ram).unwrap_or([0u8; 6]);
    let f = 0.38 + 0.62 * (bright.min(7) as f32 / 7.0);
    let lit = if on {
        Color32::from_rgb((255.0 * f) as u8, (88.0 * f) as u8, (52.0 * f) as u8)
    } else {
        Color32::from_rgb(0x1B, 0x15, 0x16)
    };
    let ghost = if on {
        Color32::from_rgb(0x32, 0x1B, 0x19)
    } else {
        Color32::from_rgb(0x13, 0x10, 0x11)
    };

    let cell_w = panel.width() / 4.0;
    let pad_x = cell_w * 0.17;
    let pad_y = panel.height() * 0.11;
    let th = (2.3 * z).clamp(1.3, 3.2);
    for i in 0..4usize {
        let x0 = panel.left() + i as f32 * cell_w + pad_x;
        let x1 = panel.left() + (i + 1) as f32 * cell_w - pad_x;
        let y0 = panel.top() + pad_y;
        let y1 = panel.bottom() - pad_y;
        let raw = segs[i];
        draw_digit(p, raw & 0x7F, x0, y0, x1, y1, th, lit, ghost);
        // Десятичная точка у знакомест 0, 2, 3 (бит 7).
        if i != 1 && raw & 0x80 != 0 {
            p.circle_filled(
                pos2(x1 + pad_x * 0.35, y1 + th * 0.2),
                (1.6 * z).clamp(1.0, 2.2),
                if on { lit } else { ghost },
            );
        }
    }
    // Двоеточие: бит 7 второго знакоместа.
    if segs[1] & 0x80 != 0 {
        let cx = panel.left() + 2.0 * cell_w;
        let cy = panel.center().y;
        let r = (1.9 * z).clamp(1.2, 2.6);
        let c = if on { lit } else { ghost };
        p.circle_filled(pos2(cx, cy - 7.0 * z), r, c);
        p.circle_filled(pos2(cx, cy + 7.0 * z), r, c);
    }
}

fn draw_ds(p: &Painter, d: &DrawCtx, c: &Component, body: Rect) {
    let z = d.view.zoom;
    let round = Rounding::same((7.0 * z).clamp(3.0, 8.0));
    p.rect(body, round, c_card(), Stroke::new(1.5, Color32::from_rgb(0x8F, 0x9A, 0xA8)));
    // Синяя полоса корпуса датчика.
    let stripe = Rect::from_min_max(
        pos2(body.left() + 1.0, body.top() + 7.0 * z),
        pos2(body.left() + 1.0 + (4.0 * z).clamp(2.5, 5.0), body.bottom() - 7.0 * z),
    );
    p.rect_filled(stripe, Rounding::same(1.5), c_accent());

    let ds = d.sim.ds.get(&c.id);
    let temp = ds.map(|x| x.temp_c).unwrap_or(25.0);
    let cx = body.center().x + 2.0 * z;
    p.text(
        pos2(cx, body.top() + 18.0 * z),
        Align2::CENTER_CENTER,
        "DS18B20",
        bold_font((10.5 * z).clamp(7.4, 11.6)),
        c_text_dim(),
    );
    p.text(
        pos2(cx, body.top() + 41.0 * z),
        Align2::CENTER_CENTER,
        format!("{:.1} °C", temp),
        bold_font((17.0 * z).clamp(10.5, 18.0)),
        c_accent_dark(),
    );
    p.text(
        pos2(cx, body.top() + 64.0 * z),
        Align2::CENTER_CENTER,
        "1-Wire",
        FontId::proportional((9.0 * z).clamp(7.0, 10.5)),
        c_text_faint(),
    );
}

fn draw_ds1307(p: &Painter, d: &DrawCtx, c: &Component, body: Rect) {
    let z = d.view.zoom;
    let round = Rounding::same((7.0 * z).clamp(3.0, 8.0));
    // Тёмный корпус микросхемы часов с янтарными цифрами.
    p.rect(
        body,
        round,
        Color32::from_rgb(0x1E, 0x26, 0x33),
        Stroke::new((1.5 * z).clamp(1.0, 2.0), Color32::from_rgb(0x0D, 0x12, 0x1A)),
    );
    let rtc = d.sim.ds1307.get(&c.id);
    let halted = rtc.map_or(true, |r| r.halted);
    let time = rtc
        .map(|r| r.time_string())
        .unwrap_or_else(|| "--:--:--".to_string());
    let date = rtc
        .map(|r| format!("{} {}", r.date_string(), r.weekday_ru()))
        .unwrap_or_default();
    let cx = body.center().x;
    p.text(
        pos2(cx, body.top() + 11.0 * z),
        Align2::CENTER_CENTER,
        "DS1307 · I2C RTC",
        FontId::proportional((8.2 * z).clamp(6.6, 9.6)),
        Color32::from_rgb(0x93, 0xA9, 0xC2),
    );
    let lit = if halted {
        Color32::from_rgb(0x86, 0x72, 0x55)
    } else {
        Color32::from_rgb(0xFF, 0xB4, 0x54)
    };
    p.text(
        pos2(cx, body.top() + 32.0 * z),
        Align2::CENTER_CENTER,
        &time,
        bold_font((17.5 * z).clamp(10.5, 19.0)),
        lit,
    );
    p.text(
        pos2(cx, body.top() + 50.0 * z),
        Align2::CENTER_CENTER,
        &date,
        FontId::proportional((9.6 * z).clamp(7.6, 11.2)),
        Color32::from_rgb(0xC9, 0xD6, 0xE4),
    );
    let (status, scol) = if halted {
        ("CH=1 · остановлены".to_string(), Color32::from_rgb(0xE8, 0x9B, 0x4A))
    } else if let Some(f) = rtc.and_then(|r| r.sqw_freq_hz()) {
        (format!("SQW {} Гц", f), Color32::from_rgb(0x7E, 0xD3, 0x8E))
    } else {
        ("часы идут · 0x68".to_string(), Color32::from_rgb(0x7E, 0xD3, 0x8E))
    };
    p.text(
        pos2(cx, body.top() + 66.0 * z),
        Align2::CENTER_CENTER,
        status,
        FontId::proportional((8.2 * z).clamp(6.6, 9.6)),
        scol,
    );
}

fn draw_pot(p: &Painter, body: Rect, pos: f32, z: f32) {
    let round = Rounding::same((7.0 * z).clamp(3.0, 8.0));
    p.rect(body, round, c_card(), Stroke::new(1.5, c_border_strong()));
    let cy = body.top() + 46.0 * z;
    let x0 = body.left() + 12.0 * z;
    let x1 = body.right() - 12.0 * z;
    p.text(
        pos2(body.center().x, body.top() + 16.0 * z),
        Align2::CENTER_CENTER,
        format!("{:.0}%", pos * 100.0),
        bold_font((13.0 * z).clamp(9.0, 14.5)),
        c_text(),
    );
    p.text(
        pos2(body.center().x, body.top() + 30.0 * z),
        Align2::CENTER_CENTER,
        format!("{:.2} В", pos * 5.0),
        FontId::proportional((9.5 * z).clamp(7.5, 11.0)),
        c_text_dim(),
    );
    let track = Stroke::new((4.0 * z).clamp(2.0, 5.0), c_neutral_bg());
    p.line_segment([pos2(x0, cy), pos2(x1, cy)], track);
    let kx = x0 + (x1 - x0) * pos.clamp(0.0, 1.0);
    p.line_segment(
        [pos2(x0, cy), pos2(kx, cy)],
        Stroke::new((4.0 * z).clamp(2.0, 5.0), c_accent()),
    );
    p.circle(
        pos2(kx, cy),
        (7.0 * z).clamp(4.0, 8.5),
        c_card(),
        Stroke::new((2.2 * z).clamp(1.5, 2.6), c_accent()),
    );
    p.text(
        pos2(body.center().x, body.bottom() - 10.0 * z),
        Align2::CENTER_CENTER,
        "ручка",
        FontId::proportional((9.0 * z).clamp(7.0, 10.5)),
        c_text_faint(),
    );
}

fn draw_connector(p: &Painter, body: Rect, pins: u8, z: f32) {
    let round = Rounding::same((7.0 * z).clamp(3.0, 8.0));
    p.rect(body, round, c_card(), Stroke::new(1.5, c_border_strong()));
    for i in 0..pins as usize {
        let y = body.top() + (20.0 + 20.0 * i as f32) * z;
        let cx = body.left() + 15.0 * z;
        p.circle_filled(
            pos2(cx, y),
            (3.0 * z).clamp(1.6, 4.0),
            Color32::from_rgb(0x8D, 0x95, 0x9F),
        );
        p.text(
            pos2(cx + 9.0 * z, y),
            Align2::LEFT_CENTER,
            format!("{}", i + 1),
            FontId::proportional((9.5 * z).clamp(7.4, 11.0)),
            c_text_dim(),
        );
    }
    p.text(
        pos2(body.center().x, body.bottom() - 10.0 * z),
        Align2::CENTER_CENTER,
        "клеммник",
        FontId::proportional((8.8 * z).clamp(7.0, 10.0)),
        c_text_faint(),
    );
}

// ---------------------------------------------------------------------------
// 7-сегментные индикаторы, TM1650 и матричная клавиатура
// ---------------------------------------------------------------------------

/// Четыре 7-сегментных разряда с десятичными точками в прямоугольнике panel
/// (seg — биты 0…6 = A…G, бит 7 = DP).
fn draw_digits4(
    p: &Painter,
    panel: Rect,
    segs: [u8; 4],
    lit: Color32,
    ghost: Color32,
    th: f32,
    z: f32,
) {
    let cell_w = panel.width() / 4.0;
    let pad_x = cell_w * 0.15;
    let pad_y = panel.height() * 0.12;
    for i in 0..4usize {
        let x0 = panel.left() + i as f32 * cell_w + pad_x;
        let x1 = panel.left() + (i + 1) as f32 * cell_w - pad_x - cell_w * 0.14;
        let y0 = panel.top() + pad_y;
        let y1 = panel.bottom() - pad_y;
        let raw = segs[i];
        draw_digit(p, raw & 0x7F, x0, y0, x1, y1, th, lit, ghost);
        // Десятичная точка справа внизу разряда.
        let dot_x = x1 + (pad_x + cell_w * 0.14) * 0.6;
        let dot_y = y1 - th * 0.2;
        let r = (th * 0.72).clamp(0.9, 2.6) * (0.9 + 0.1 * z);
        p.circle_filled(
            pos2(dot_x, dot_y),
            r,
            if raw & 0x80 != 0 { lit } else { ghost },
        );
    }
}

fn draw_seg_display(p: &Painter, d: &DrawCtx, c: &Component, body: Rect, common_anode: bool) {
    let z = d.view.zoom;
    let round = Rounding::same((7.0 * z).clamp(3.0, 8.0));
    p.rect(
        body,
        round,
        Color32::from_rgb(0x23, 0x27, 0x2E),
        Stroke::new((1.5 * z).clamp(1.0, 2.0), Color32::from_rgb(0x0F, 0x12, 0x16)),
    );
    let panel = Rect::from_min_max(
        pos2(body.left() + 8.0 * z, body.top() + 24.0 * z),
        pos2(body.right() - 8.0 * z, body.top() + 118.0 * z),
    );
    p.rect(
        panel,
        Rounding::same((3.0 * z).clamp(1.5, 5.0)),
        Color32::from_rgb(0x08, 0x0A, 0x0C),
        Stroke::NONE,
    );
    let segs = d.sim.seg_display.get(&c.id).copied().unwrap_or([0; 4]);
    let lit = Color32::from_rgb(0xFF, 0x58, 0x34);
    let ghost = Color32::from_rgb(0x2E, 0x1A, 0x18);
    let th = (2.4 * z).clamp(1.3, 3.2);
    draw_digits4(p, panel, segs, lit, ghost, th, z);
    p.text(
        pos2(body.center().x, body.bottom() - 26.0 * z),
        Align2::CENTER_CENTER,
        "7-сегм. индикатор",
        FontId::proportional((8.8 * z).clamp(7.0, 10.5)),
        Color32::from_rgb(0x93, 0xA9, 0xC2),
    );
    p.text(
        pos2(body.center().x, body.bottom() - 12.0 * z),
        Align2::CENTER_CENTER,
        if common_anode {
            "общий анод (ОА)"
        } else {
            "общий катод (ОК)"
        },
        FontId::proportional((8.8 * z).clamp(7.0, 10.5)),
        Color32::from_rgb(0xFF, 0xC0, 0x70),
    );
}

fn draw_tm1650(p: &Painter, d: &DrawCtx, c: &Component, body: Rect, keyboard: bool) {
    let z = d.view.zoom;
    let round = Rounding::same((7.0 * z).clamp(3.0, 8.0));
    p.rect(
        body,
        round,
        Color32::from_rgb(0x23, 0x27, 0x2E),
        Stroke::new((1.5 * z).clamp(1.0, 2.0), Color32::from_rgb(0x0F, 0x12, 0x16)),
    );
    let panel = Rect::from_min_max(
        pos2(body.left() + 7.0 * z, body.top() + 7.0 * z),
        pos2(body.right() - 7.0 * z, body.top() + 53.0 * z),
    );
    p.rect(
        panel,
        Rounding::same((3.0 * z).clamp(1.5, 5.0)),
        Color32::from_rgb(0x08, 0x0A, 0x0C),
        Stroke::NONE,
    );
    let dev = d.sim.tm1650.get(&c.id);
    let on = dev.map_or(false, |t| t.display_on());
    let level = dev.map(|t| t.bright_level()).unwrap_or(0);
    let segs = d.sim.seg_display.get(&c.id).copied().unwrap_or([0; 4]);
    let f = 0.38 + 0.62 * (level.min(8) as f32 / 8.0);
    let lit = if on {
        Color32::from_rgb((255.0 * f) as u8, (88.0 * f) as u8, (52.0 * f) as u8)
    } else {
        Color32::from_rgb(0x1B, 0x15, 0x16)
    };
    let ghost = if on {
        Color32::from_rgb(0x32, 0x1B, 0x19)
    } else {
        Color32::from_rgb(0x13, 0x10, 0x11)
    };
    let th = (2.2 * z).clamp(1.2, 3.0);
    draw_digits4(p, panel, segs, lit, ghost, th, z);
    if keyboard {
        let lay = d.sch.layout(c);
        let down = dev.and_then(|t| t.key_down);
        let fs = (8.4 * z).clamp(6.6, 9.8);
        for row in 0..TM_KEY_ROWS {
            for col in 0..TM_KEY_COLS {
                let wr = tm_key_rect(c.pos, lay.w, lay.h, row, col);
                let rc = d.view.rect([wr[0], wr[1]], wr[2], wr[3]);
                let active = down == Some((row as u8, col as u8));
                let fill = if active {
                    c_accent()
                } else {
                    Color32::from_rgb(0x2E, 0x34, 0x40)
                };
                let stroke = Stroke::new(
                    (1.0 * z).clamp(0.8, 1.4),
                    if active {
                        c_accent_dark()
                    } else {
                        Color32::from_rgb(0x45, 0x4D, 0x5C)
                    },
                );
                p.rect(rc, Rounding::same((2.0 * z).clamp(1.0, 3.0)), fill, stroke);
                let code = 0x44 | ((row as u8) << 3) | col as u8;
                p.text(
                    rc.center(),
                    Align2::CENTER_CENTER,
                    format!("{:02X}", code),
                    FontId::proportional(fs),
                    if active {
                        c_on_accent()
                    } else {
                        Color32::from_rgb(0xB8, 0xC2, 0xD0)
                    },
                );
            }
        }
    }
}

fn draw_keyboard(p: &Painter, d: &DrawCtx, c: &Component, body: Rect, rows: u8, cols: u8) {
    let z = d.view.zoom;
    let round = Rounding::same((7.0 * z).clamp(3.0, 8.0));
    p.rect(
        body,
        round,
        c_card(),
        Stroke::new((1.5 * z).clamp(1.0, 2.0), c_border_strong()),
    );
    let rows_n = rows.clamp(1, KB_ROWS_MAX) as usize;
    let cols_n = cols.clamp(1, KB_COLS_MAX) as usize;
    let lay = d.sch.layout(c);
    let fs = (9.2 * z).clamp(7.0, 11.0);
    for r in 0..rows_n {
        for col in 0..cols_n {
            let wr = kb_key_rect(c.pos, lay.w, lay.h, rows_n, cols_n, r, col);
            let rc = d.view.rect([wr[0], wr[1]], wr[2], wr[3]);
            let active = d.sim.kb_pressed.contains(&(c.id, r as u8, col as u8));
            let fill = if active { c_accent() } else { c_neutral_bg() };
            let stroke = Stroke::new(
                (1.2 * z).clamp(0.9, 1.8),
                if active { c_accent_dark() } else { c_border_strong() },
            );
            p.rect(rc, Rounding::same((3.0 * z).clamp(1.5, 4.5)), fill, stroke);
            p.text(
                rc.center(),
                Align2::CENTER_CENTER,
                format!("{}.{}", r + 1, col + 1),
                FontId::proportional(fs),
                if active { c_on_accent() } else { c_text_dim() },
            );
        }
    }
}

// ---- Геометрия клавиш (общая для отрисовки и попадания мышью; мировые координаты) ----

const TM_KEY_PAD_X: f32 = 12.0;
const TM_KEY_TOP: f32 = 64.0;
const TM_KEY_GAP: f32 = 3.0;
const TM_KEY_BOTTOM: f32 = 5.0;
const TM_KEY_ROWS: usize = 7;
const TM_KEY_COLS: usize = 4;

/// Прямоугольник клавиши TM1650 [x, y, w, h] в мировых координатах.
pub fn tm_key_rect(pos: [f32; 2], w: f32, h: f32, row: usize, col: usize) -> [f32; 4] {
    let area_w = w - TM_KEY_PAD_X * 2.0;
    let cell_w = (area_w - TM_KEY_GAP * (TM_KEY_COLS as f32 - 1.0)) / TM_KEY_COLS as f32;
    let area_h = (h - TM_KEY_BOTTOM - TM_KEY_TOP).max(1.0);
    let cell_h = (area_h - TM_KEY_GAP * (TM_KEY_ROWS as f32 - 1.0)) / TM_KEY_ROWS as f32;
    let x = pos[0] + TM_KEY_PAD_X + col as f32 * (cell_w + TM_KEY_GAP);
    let y = pos[1] + TM_KEY_TOP + row as f32 * (cell_h + TM_KEY_GAP);
    [x, y, cell_w, cell_h]
}

const KB_PAD: f32 = 10.0;
const KB_GAP: f32 = 4.0;

/// Прямоугольник клавиши матричной клавиатуры [x, y, w, h] в мировых координатах.
pub fn kb_key_rect(
    pos: [f32; 2],
    w: f32,
    h: f32,
    rows: usize,
    cols: usize,
    row: usize,
    col: usize,
) -> [f32; 4] {
    let cell_w = (w - 2.0 * KB_PAD - KB_GAP * (cols as f32 - 1.0)) / cols as f32;
    let cell_h = (h - 2.0 * KB_PAD - KB_GAP * (rows as f32 - 1.0)) / rows as f32;
    let x = pos[0] + KB_PAD + col as f32 * (cell_w + KB_GAP);
    let y = pos[1] + KB_PAD + row as f32 * (cell_h + KB_GAP);
    [x, y, cell_w, cell_h]
}

fn rect_contains(r: [f32; 4], p: [f32; 2]) -> bool {
    p[0] >= r[0] && p[0] <= r[0] + r[2] && p[1] >= r[1] && p[1] <= r[1] + r[3]
}

/// Клавиша под курсором (мировые координаты): для матричной клавиатуры и для TM1650
/// с включённой клавиатурой. Возвращает (строка, столбец) или None.
pub fn key_at(sch: &Schematic, c: &Component, world: [f32; 2]) -> Option<(u8, u8)> {
    let lay = sch.layout(c);
    match &c.kind {
        CompKind::Keyboard { rows, cols } => {
            let rows_n = (*rows).clamp(1, KB_ROWS_MAX) as usize;
            let cols_n = (*cols).clamp(1, KB_COLS_MAX) as usize;
            for r in 0..rows_n {
                for col in 0..cols_n {
                    let rc = kb_key_rect(c.pos, lay.w, lay.h, rows_n, cols_n, r, col);
                    if rect_contains(rc, world) {
                        return Some((r as u8, col as u8));
                    }
                }
            }
            None
        }
        CompKind::Tm1650 { keyboard: true } => {
            for row in 0..TM_KEY_ROWS {
                for col in 0..TM_KEY_COLS {
                    let rc = tm_key_rect(c.pos, lay.w, lay.h, row, col);
                    if rect_contains(rc, world) {
                        return Some((row as u8, col as u8));
                    }
                }
            }
            None
        }
        _ => None,
    }
}

/// Экранная точка вывода компонента.
pub fn pin_screen(view: &View, c: &Component, pg: &PinGeom) -> Pos2 {
    view.to_screen([c.pos[0] + pg.x, c.pos[1] + pg.y])
}
