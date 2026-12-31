//! Правая панель свойств выделенного компонента / провода и обзор схемы.

use super::canvas::end_title;
use super::theme::*;
use crate::app::{Action, Session};
use crate::avr::Chip;
use crate::schematic::*;
use eframe::egui::{
    self, pos2, vec2, Button, Color32, DragValue, Frame, Margin, RichText, Rounding, Stroke,
    TextEdit, Ui,
};

const PRESET_COLORS: [(&str, [u8; 3]); 6] = [
    ("Красный", [220, 50, 47]),
    ("Зелёный", [40, 167, 69]),
    ("Жёлтый", [245, 193, 7]),
    ("Синий", [35, 110, 230]),
    ("Оранжевый", [255, 120, 20]),
    ("Белый", [240, 240, 240]),
];

fn type_title(s: &Schematic, k: &CompKind) -> String {
    match k {
        CompKind::Mcu { chip } => format!("Микроконтроллер {}", chip.name()),
        CompKind::Led { .. } => "Светодиод".into(),
        CompKind::Button { latching: true } => "Кнопка с фиксацией".into(),
        CompKind::Button { latching: false } => "Кнопка".into(),
        CompKind::Relay => "Реле".into(),
        CompKind::Tm1637 => "Индикатор TM1637".into(),
        CompKind::Ds18b20 => "Датчик температуры DS18B20".into(),
        CompKind::Ds1307 => "Часы реального времени DS1307".into(),
        CompKind::Pot { .. } => "Потенциометр".into(),
        CompKind::SegDisplay { .. } => "Семисегментный индикатор 4 разряда".into(),
        CompKind::Tm1650 { .. } => "TM1650 — драйвер индикатора и клавиатуры".into(),
        CompKind::Keyboard { .. } => "Матричная клавиатура".into(),
        CompKind::Custom { def } => match s.custom_def(def) {
            Some(d) => format!("Модуль «{}» · {}", d.name, d.behavior_name()),
            None => "Пользовательский модуль".into(),
        },
    }
}

fn info_row(ui: &mut Ui, name: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(name).size(12.0).color(c_text_dim()));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(value).font(bold_font(12.0)).color(c_text()));
        });
    });
}

fn hint_box(ui: &mut Ui, text: &str) {
    Frame::none()
        .fill(c_code_bg())
        .rounding(Rounding::same(5.0))
        .inner_margin(Margin::symmetric(8.0, 6.0))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.8).color(c_text_dim()));
        });
}

/// Горизонтальный ползунок в стиле Windows 11: серая направляющая, акцентная заливка,
/// белый круглый бегунок с акцентной обводкой.
fn win_slider(ui: &mut Ui, value: &mut f32, min: f32, max: f32, step: f32) -> bool {
    let w = ui.available_width().max(140.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 26.0), egui::Sense::click_and_drag());
    let pad = 9.0;
    let x0 = rect.left() + pad;
    let x1 = (rect.right() - pad).max(x0 + 10.0);
    let mut v = *value;
    if (resp.dragged() || resp.clicked()) && (max - min).abs() > 1e-6 {
        if let Some(pos) = resp.interact_pointer_pos() {
            let t = ((pos.x - x0) / (x1 - x0)).clamp(0.0, 1.0);
            v = min + t * (max - min);
            if step > 0.0 {
                v = ((v - min) / step).round() * step + min;
            }
            v = v.clamp(min, max);
        }
    }
    let changed = (v - *value).abs() > 1e-6;
    if changed {
        *value = v;
    }
    let t = ((*value - min) / (max - min)).clamp(0.0, 1.0);
    let tx = x0 + (x1 - x0) * t;
    let cy = rect.center().y;
    let p = ui.painter();
    let rail = egui::Rect::from_min_max(pos2(x0, cy - 2.5), pos2(x1, cy + 2.5));
    p.rect_filled(rail, Rounding::same(2.5), c_slider_rail());
    let fill = egui::Rect::from_min_max(pos2(x0, cy - 2.5), pos2(tx.max(x0 + 2.5), cy + 2.5));
    p.rect_filled(fill, Rounding::same(2.5), if resp.hovered() || resp.dragged() { c_accent_hover() } else { c_accent() });
    let r = if resp.dragged() { 9.5 } else { 8.5 };
    p.circle(
        pos2(tx, cy),
        r,
        Color32::WHITE,
        Stroke::new(2.2, if resp.hovered() || resp.dragged() { c_accent_hover() } else { c_accent() }),
    );
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    changed
}

fn swatch_button(ui: &mut Ui, c: [u8; 3], selected: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(25.0, 23.0), egui::Sense::click());
    let p = ui.painter();
    let r = Rounding::same(5.0);
    let col = Color32::from_rgb(c[0], c[1], c[2]);
    p.rect(rect, r, col, Stroke::new(1.0, Color32::from_rgb(0x8A, 0x8F, 0x94)));
    if selected {
        p.rect_stroke(rect.expand(2.0), r, Stroke::new(2.0, c_accent()));
    } else if resp.hovered() {
        p.rect_stroke(rect.expand(1.0), r, Stroke::new(1.5, c_accent()));
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}

fn led_color_row(ui: &mut Ui, id: u32, s: &mut Session, cur: [u8; 3]) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
        for (_, col) in PRESET_COLORS {
            if swatch_button(ui, col, cur == col) {
                set_led_color(s, id, col);
            }
        }
        let mut rgb = cur;
        if ui.color_edit_button_srgb(&mut rgb).changed() {
            set_led_color(s, id, rgb);
        }
    });
}

fn set_led_color(s: &mut Session, id: u32, col: [u8; 3]) {
    let Some(c) = s.sch.comp(id).cloned() else { return };
    match &c.kind {
        CompKind::Led { .. } => {
            if let Some(cc) = s.sch.comp_mut(id) {
                if let CompKind::Led { color } = &mut cc.kind {
                    *color = col;
                }
            }
        }
        CompKind::Custom { def } => {
            let name = def.clone();
            if let Some(d) = s.sch.custom_defs.iter_mut().find(|d| d.name == name) {
                if let CustomKind::Indicator { color } = &mut d.kind {
                    *color = col;
                }
            }
        }
        _ => {}
    }
    s.sch.touch();
    s.status = "Цвет индикатора изменён".into();
}

pub fn show(ui: &mut Ui, s: &mut Session, actions: &mut Vec<Action>) {
    if !s.sim.warnings.is_empty() {
        for w in s.sim.warnings.iter().take(4) {
            Frame::none()
                .fill(c_danger_bg())
                .stroke(Stroke::new(1.0, c_danger_btn_border()))
                .rounding(Rounding::same(5.0))
                .inner_margin(Margin::symmetric(8.0, 5.0))
                .show(ui, |ui| {
                    ui.label(RichText::new(format!("⚠ {}", w)).size(12.0).color(c_danger()));
                });
        }
        ui.add_space(4.0);
    }

    let sel_comp = s.sel_comp.filter(|id| s.sch.comp(*id).is_some());
    if sel_comp.is_none() {
        s.sel_comp = None;
    }
    if let Some(id) = sel_comp {
        component_props(ui, s, id, actions);
        return;
    }
    let sel_wire = s.sel_wire.filter(|i| *i < s.sch.wires.len());
    if sel_wire.is_none() {
        s.sel_wire = None;
    }
    let sel_junction = s.sel_junction.filter(|id| s.sch.junction(*id).is_some());
    if sel_junction.is_none() {
        s.sel_junction = None;
    }
    if let Some(wi) = sel_wire {
        wire_props(ui, s, wi, actions);
    } else if let Some(nid) = sel_junction {
        junction_props(ui, s, nid);
    } else {
        overview(ui, s, actions);
    }
}

fn component_props(ui: &mut Ui, s: &mut Session, id: u32, actions: &mut Vec<Action>) {
    let Some(c) = s.sch.comp(id).cloned() else { return };
    let title = type_title(&s.sch, &c.kind);
    ui.horizontal(|ui| {
        section_title(ui, "Свойства компонента");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            pill(ui, &format!("ID {}", id), c_text_dim(), c_neutral_bg());
        });
    });
    ui.label(RichText::new(title).size(12.0).color(c_text_dim()));

    ui.add_space(2.0);
    ui.label(RichText::new("Обозначение на схеме").size(11.5).color(c_text_faint()));
    let mut label = c.label.clone();
    let resp = ui.add(
        TextEdit::singleline(&mut label)
            .desired_width(f32::INFINITY)
            .hint_text("например, DD1"),
    );
    if resp.changed() {
        if let Some(cc) = s.sch.comp_mut(id) {
            cc.label = label;
        }
        s.sch.touch();
    }

    ui.add_space(4.0);
    hline(ui);
    ui.add_space(2.0);

    match &c.kind {
        CompKind::Mcu { chip } => {
            let info = chip.info();
            // Сначала — самые нужные элементы управления: модель, частота, прошивка.
            ui.label(RichText::new("Модель микроконтроллера").font(bold_font(11.8)).color(c_text_dim()));
            ui.horizontal(|ui| {
                for other in [Chip::Attiny13, Chip::Attiny2313, Chip::Atmega8] {
                    if ui
                        .selectable_label(*chip == other, format!("{}", other.name()))
                        .on_hover_text(match other {
                            Chip::Attiny13 => "ATtiny13: 1 КБ Flash, 64 Б SRAM, 64 Б EEPROM, 8 выводов",
                            Chip::Attiny2313 => "ATtiny2313: 2 КБ Flash, 128 Б SRAM, 128 Б EEPROM, 20 выводов, Timer0/Timer1, USART",
                            Chip::Atmega8 => "ATmega8: 8 КБ Flash, 1 КБ SRAM, 512 Б EEPROM, 28 выводов, USART",
                        })
                        .clicked()
                        && *chip != other
                    {
                        if let Err(e) = s.change_chip(other) {
                            actions.push(Action::ShowMessage("Смена микроконтроллера".into(), e));
                        }
                    }
                }
                ui.label(RichText::new("· схема и провода сохраняются").size(11.0).color(c_text_faint()));
            });

            ui.add_space(2.0);
            ui.label(RichText::new("Тактовая частота").font(bold_font(11.8)).color(c_text_dim()));
            ui.horizontal_wrapped(|ui| {
                for (hz, name) in [
                    (1_000_000u32, "1 МГц"),
                    (1_200_000, "1,2 МГц"),
                    (8_000_000, "8 МГц"),
                    (16_000_000, "16 МГц"),
                ] {
                    if ui
                        .selectable_label((s.sch.clock_hz as i64 - hz as i64).abs() < 1000, name)
                        .clicked()
                    {
                        s.set_clock(hz);
                    }
                }
                let mut mhz = s.sch.clock_hz as f64 / 1_000_000.0;
                let r = ui.add(
                    DragValue::new(&mut mhz)
                        .range(0.1..=20.0)
                        .speed(0.05)
                        .fixed_decimals(2)
                        .suffix(" МГц"),
                );
                if r.changed() {
                    s.set_clock((mhz * 1_000_000.0).round() as u32);
                }
            });

            ui.add_space(4.0);
            ui.label(RichText::new("Прошивка").font(bold_font(11.8)).color(c_text_dim()));
            if s.sim.cpu.has_program() {
                let used = s.sim.cpu.flash_bytes.iter().filter(|b| **b != 0xFF).count();
                ui.label(
                    RichText::new(format!(
                        "{} · использовано {} из {} байт",
                        if s.firmware_name.is_empty() { "—" } else { &s.firmware_name },
                        used,
                        info.flash_bytes
                    ))
                    .size(12.0)
                    .color(c_text()),
                );
            } else {
                ui.label(RichText::new("Прошивка не загружена").size(12.0).color(c_warn()));
            }
            ui.horizontal(|ui| {
                if accent_button(ui, "Загрузить прошивку…").clicked() {
                    actions.push(Action::LoadFirmware);
                }
                if ui
                    .add_enabled(s.sim.cpu.has_program(), Button::new("Сбросить МК"))
                    .on_hover_text("Сброс процессора (F8)")
                    .clicked()
                {
                    s.reset_mcu();
                }
            });

            ui.add_space(4.0);
            Frame::none()
                .fill(c_code_bg())
                .rounding(Rounding::same(5.0))
                .inner_margin(Margin::symmetric(8.0, 5.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(format!(
                            "{}: Flash {} байт ({} слов) · ОЗУ {} Б · EEPROM {} Б · {} выводов DIP · сейчас {}",
                            chip.name(),
                            info.flash_bytes,
                            info.flash_words,
                            info.sram_size,
                            info.eeprom_size,
                            mcu_pin_names(*chip).len(),
                            fmt_hz(s.sch.clock_hz),
                        ))
                        .size(11.5)
                        .color(c_text_dim()),
                    );
                });
        }
        CompKind::Led { color } => {
            let on = s.sim.led_on.get(&id).copied().unwrap_or(false);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Состояние:").size(12.0).color(c_text_dim()));
                if on {
                    pill(ui, "горит", c_success(), c_success_bg());
                } else {
                    pill(ui, "погашен", c_text_dim(), c_neutral_bg());
                }
            });
            ui.add_space(4.0);
            ui.label(RichText::new("Цвет свечения").font(bold_font(11.8)).color(c_text_dim()));
            led_color_row(ui, id, s, *color);
            ui.add_space(4.0);
            hint_box(
                ui,
                "Светодиод загорается, когда на аноде (A) высокий уровень, а на катоде (K) — низкий. Последовательно резистор не требуется: ток ограничен моделью.",
            );
        }
        CompKind::Button { latching } => {
            let pressed = s.sim.pressed.contains(&id) || s.sim.latched.contains(&id);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Состояние:").size(12.0).color(c_text_dim()));
                if pressed {
                    pill(ui, "нажата / замкнута", c_accent_dark(), c_accent_soft());
                } else {
                    pill(ui, "отпущена", c_text_dim(), c_neutral_bg());
                }
            });
            if matches!(c.kind, CompKind::Button { .. }) {
                let mut lat = *latching;
                if ui.checkbox(&mut lat, "С фиксацией (переключатель)").changed() {
                    if let Some(cc) = s.sch.comp_mut(id) {
                        if let CompKind::Button { latching } = &mut cc.kind {
                            *latching = lat;
                        }
                    }
                    s.sim.latched.remove(&id);
                    s.sch.touch();
                    s.sim.release_all_buttons(&s.sch);
                    s.sim.sync(&s.sch);
                    s.status = if lat {
                        "Кнопка переведена в режим фиксации".into()
                    } else {
                        "Кнопка переведена в обычный режим".into()
                    };
                }
            }
            hint_box(
                ui,
                if *latching {
                    "Во время выполнения (F5) щелчок по кнопке на схеме переключает и фиксирует состояние контактов; повторный щелчок размыкает. На паузе компонент можно перетаскивать мышью."
                } else {
                    "Во время выполнения (F5) нажмите и удерживайте кнопку мышью на схеме — контакты 1 и 2 замыкаются, пока кнопка нажата. На паузе компонент можно перетаскивать мышью."
                },
            );
        }
        CompKind::Relay => {
            relay_live(ui, s, id, true);
        }
        CompKind::Tm1637 => {
            if let Some(tm) = s.sim.tm.get(&id) {
                info_row(ui, "На дисплее", &format!("«{}»", tm.text()));
                info_row(ui, "Индикация", if tm.on { "включена" } else { "выключена" });
                info_row(ui, "Яркость", &format!("{} / 7", tm.brightness));
                info_row(ui, "Байт принято", &format!("{}", tm.bytes_rx));
                info_row(ui, "Транзакций", &format!("{}", tm.transactions));
                if tm.ack_errors > 0 {
                    info_row(ui, "Ошибок ACK", &format!("{}", tm.ack_errors));
                }
            }
            hint_box(
                ui,
                "Двухпроводная шина: CLK и DIO с подтяжкой к питанию. Нарисуйте на схеме реальные семисегментные знаки; двоеточие — бит 7 второго разряда.",
            );
        }
        CompKind::Ds18b20 => {
            let temp = s.sim.ds.get(&id).map(|d| d.temp_c).unwrap_or(25.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Заданная температура среды").font(bold_font(11.8)).color(c_text_dim()));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(format!("{:.1} °C", temp)).font(bold_font(12.3)).color(c_accent_dark()));
                });
            });
            let mut t = temp;
            if win_slider(ui, &mut t, -55.0, 125.0, 0.5) {
                s.sim.set_ds_temp(id, t);
                s.status = format!("DS18B20: задано {:.1} °C (применится при следующем Convert T)", t);
            }
            ui.horizontal_wrapped(|ui| {
                for (name, v) in [("0 °C", 0.0f32), ("25 °C", 25.0), ("31,5 °C", 31.5), ("85 °C", 85.0)] {
                    if ui.selectable_label((temp - v).abs() < 0.01, name).clicked() {
                        s.sim.set_ds_temp(id, v);
                        s.status = format!("DS18B20: задано {:.1} °C", v);
                    }
                }
            });
            if let Some(ds) = s.sim.ds.get(&id) {
                info_row(ui, "Измерено (scratchpad)", &format!("{:.2} °C", ds.scratch_temp_c()));
                info_row(ui, "Сбросов шины", &format!("{}", ds.reset_count));
                info_row(ui, "Преобразований", &format!("{}", ds.convert_count));
                info_row(ui, "Чтений", &format!("{}", ds.read_count));
                info_row(
                    ui,
                    "CRC чтения",
                    if ds.read_count == 0 {
                        "—"
                    } else if ds.last_error_read {
                        "ошибка"
                    } else {
                        "ок"
                    },
                );
            }
            hint_box(
                ui,
                "1-Wire на выводе DQ (подтяжка к питанию). Новое значение температуры применяется после команды Convert T; преобразование при 12 битах занимает 750 мс.",
            );
        }
        CompKind::Ds1307 => {
            if let Some(rtc) = s.sim.ds1307.get(&id).cloned() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Состояние:").size(12.0).color(c_text_dim()));
                    if rtc.halted {
                        pill(ui, "часы остановлены (CH=1)", c_warn(), c_warn_bg());
                    } else {
                        pill(ui, "часы идут", c_success(), c_success_bg());
                    }
                });
                ui.add_space(3.0);
                // Табло часов в стиле корпуса DS1307 на схеме.
                Frame::none()
                    .fill(Color32::from_rgb(0x1B, 0x23, 0x30))
                    .rounding(Rounding::same(6.0))
                    .inner_margin(Margin::symmetric(10.0, 7.0))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let tcol = if rtc.halted {
                                Color32::from_rgb(0xA8, 0x8A, 0x5A)
                            } else {
                                Color32::from_rgb(0xFF, 0xB4, 0x54)
                            };
                            ui.label(RichText::new(rtc.time_string()).font(bold_font(21.0)).color(tcol));
                            ui.add_space(10.0);
                            ui.vertical(|ui| {
                                ui.add_space(1.0);
                                ui.label(
                                    RichText::new(rtc.date_string())
                                        .font(bold_font(13.5))
                                        .color(Color32::from_rgb(0xD5, 0xDF, 0xEA)),
                                );
                                ui.label(
                                    RichText::new(format!("{} · день недели {}", rtc.weekday_ru(), rtc.day))
                                        .size(11.0)
                                        .color(Color32::from_rgb(0x93, 0xA6, 0xBC)),
                                );
                            });
                        });
                    });

                ui.add_space(4.0);
                ui.label(RichText::new("Установить время и дату").font(bold_font(11.8)).color(c_text_dim()));
                let mut hh = rtc.hour as i32;
                let mut mm = rtc.min as i32;
                let mut ss = rtc.sec as i32;
                let mut dd = rtc.date as i32;
                let mut mo = rtc.month as i32;
                let mut yy = rtc.year as i32;
                let mut changed = false;
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Время").size(11.5).color(c_text_faint()));
                    changed |= ui.add(DragValue::new(&mut hh).range(0..=23).speed(0.2).suffix(" ч")).changed();
                    changed |= ui.add(DragValue::new(&mut mm).range(0..=59).speed(0.2).suffix(" мин")).changed();
                    changed |= ui.add(DragValue::new(&mut ss).range(0..=59).speed(0.2).suffix(" с")).changed();
                });
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Дата  ").size(11.5).color(c_text_faint()));
                    changed |= ui.add(DragValue::new(&mut dd).range(1..=31).suffix(" д")).changed();
                    changed |= ui.add(DragValue::new(&mut mo).range(1..=12).suffix(" мес")).changed();
                    changed |= ui.add(DragValue::new(&mut yy).range(2000..=2099).suffix(" г")).changed();
                });
                if changed {
                    if let Some(rtc) = s.sim.ds1307.get_mut(&id) {
                        rtc.set_datetime(yy as u16, mo as u8, dd as u8, hh as u8, mm as u8, ss as u8);
                        rtc.day = crate::devices::ds1307::weekday_from_date(yy as u16, mo as u8, dd as u8);
                    }
                    s.status = format!(
                        "DS1307: установлено {:02}:{:02}:{:02} {:02}.{:02}.{:04}",
                        hh, mm, ss, dd, mo, yy
                    );
                }
                ui.horizontal(|ui| {
                    if ui
                        .add(Button::new("Время ПК").min_size(vec2(0.0, 25.0)))
                        .on_hover_text("Взять локальное время Windows и запустить часы")
                        .clicked()
                    {
                        if let Some(rtc) = s.sim.ds1307.get_mut(&id) {
                            rtc.set_pc_time();
                        }
                        s.status = "DS1307: установлено локальное время ПК, часы запущены".into();
                    }
                    let label = if rtc.halted {
                        "Запустить часы (CH=0)"
                    } else {
                        "Остановить часы (CH=1)"
                    };
                    if ui.add(Button::new(label).min_size(vec2(0.0, 25.0))).clicked() {
                        let mut now_halted = false;
                        if let Some(rtc) = s.sim.ds1307.get_mut(&id) {
                            rtc.set_halted(!rtc.halted);
                            now_halted = rtc.halted;
                        }
                        s.status = if now_halted {
                            "DS1307: часы остановлены (CH=1)".into()
                        } else {
                            "DS1307: часы запущены (CH=0)".into()
                        };
                    }
                });

                ui.add_space(4.0);
                info_row(ui, "Адрес I2C", "0x68 (0xD0 / 0xD1)");
                info_row(
                    ui,
                    "Обмен по TWI",
                    &format!(
                        "зап. {} · чт. {} · тр. {}",
                        rtc.writes, rtc.reads, rtc.transactions
                    ),
                );
                let sqw_desc = match rtc.sqw_freq_hz() {
                    Some(1) => "меандр 1 Гц".to_string(),
                    Some(f) => format!("меандр {} Гц", f),
                    None => format!(
                        "ур. {} (SQWE=0)",
                        if rtc.control & 0x80 != 0 { "1" } else { "0" }
                    ),
                };
                info_row(ui, "Выход SQW/OUT", &sqw_desc);
                hint_box(
                    ui,
                    "DS1307 (адрес 0x68) подключается к ATmega8 по аппаратному TWI: SDA — PC4 (вывод 27), SCL — PC5 (вывод 28), либо к любым выводам МК для программного I2C (бит-бэнг). Часы идут по тактам симуляции; при CH=1 (бит 7 регистра секунд) генератор остановлен. Регистры 0x00–0x06 — время и календарь в BCD, 0x07 — управление, 0x08–0x3F — ОЗУ 56 байт.",
                );
            } else {
                ui.label(
                    RichText::new("Модель DS1307 ещё не инициализирована — запустите симуляцию или перетащите компонент.")
                        .size(12.0)
                        .color(c_text_dim()),
                );
            }
        }
        CompKind::SegDisplay { common_anode } => {
            let mut ca = *common_anode;
            ui.label(
                RichText::new("Тип включения")
                    .font(bold_font(11.8))
                    .color(c_text_dim()),
            );
            ui.horizontal(|ui| {
                if ui.selectable_label(!ca, "Общий катод (ОК)").clicked() {
                    ca = false;
                }
                if ui.selectable_label(ca, "Общий анод (ОА)").clicked() {
                    ca = true;
                }
            });
            if ca != *common_anode {
                if let Some(cc) = s.sch.comp_mut(id) {
                    if let CompKind::SegDisplay { common_anode } = &mut cc.kind {
                        *common_anode = ca;
                    }
                }
                s.sch.touch();
                s.sim.sync(&s.sch);
                s.status = format!(
                    "{}: {}",
                    c.label,
                    if ca {
                        "общий анод (ОА)"
                    } else {
                        "общий катод (ОК)"
                    }
                );
            }
            let segs = s.sim.seg_display.get(&id).copied().unwrap_or([0; 4]);
            let lit: u32 = segs.iter().map(|b| b.count_ones()).sum();
            let txt = crate::sim::segs_text(segs);
            let shown = if txt.is_empty() {
                "—".to_string()
            } else {
                format!("«{}»", txt)
            };
            info_row(ui, "На индикаторе", &shown);
            info_row(ui, "Горит сегментов", &format!("{} из 32", lit));
            hint_box(
                ui,
                "Прямое управление: A–G и DP — сегменты (DP — десятичная точка), DIG1–DIG4 — общие выводы разрядов. Общий катод: на DIG низкий уровень, на сегменте высокий; общий анод: на DIG высокий, на сегменте низкий. Индикатор динамический — включайте разряды по очереди (мультиплексирование).",
            );
        }
        CompKind::Tm1650 { keyboard } => {
            let mut kb = *keyboard;
            if ui
                .checkbox(&mut kb, "Клавиатура 4×7 (28 клавиш, DIG×KI)")
                .changed()
            {
                if let Some(cc) = s.sch.comp_mut(id) {
                    if let CompKind::Tm1650 { keyboard } = &mut cc.kind {
                        *keyboard = kb;
                    }
                }
                s.sch.touch();
                s.sim.release_all_buttons(&s.sch);
                s.sim.sync(&s.sch);
                s.status = if kb {
                    format!(
                        "{}: клавиатура 4×7 включена — нажимайте клавиши на схеме",
                        c.label
                    )
                } else {
                    format!("{}: клавиатура выключена", c.label)
                };
            }
            if let Some(t) = s.sim.tm1650.get(&id) {
                info_row(ui, "На дисплее", &format!("«{}»", t.text()));
                info_row(
                    ui,
                    "Индикация",
                    if t.display_on() {
                        "включена"
                    } else if t.standby() {
                        "ожидание (standby)"
                    } else {
                        "выключена"
                    },
                );
                info_row(ui, "Яркость", &format!("{} / 8", t.bright_level()));
                info_row(
                    ui,
                    "Режим",
                    if t.seg7() {
                        "7 сегментов (точки всегда горят)"
                    } else {
                        "8 сегментов (точки управляются)"
                    },
                );
                info_row(ui, "Байт принято", &format!("{}", t.bytes_rx));
                info_row(ui, "Транзакций", &format!("{}", t.transactions));
                if t.ack_errors > 0 {
                    info_row(ui, "Ошибок ACK", &format!("{}", t.ack_errors));
                }
                if *keyboard {
                    let pressed = t.pressed_code();
                    info_row(
                        ui,
                        "Клавиатура",
                        &match pressed {
                            Some(code) => format!("нажата 0x{:02X}", code),
                            None => format!("последний код 0x{:02X}", t.key_data()),
                        },
                    );
                }
            }
            hint_box(
                ui,
                "TM1650: SCL/SDA с подтяжкой (программный бит-бэнг на любых выводах МК), байты MSB-first с ACK. Команда 0x48 — управление: B6…B4 яркость (код 0 — максимум, 8-й уровень), B3=1 режим 7 сегментов, B2=1 ожидание, B0=1 включить. Адреса 0x68/0x6A/0x6C/0x6E — сегменты DIG1…DIG4 (бит 7 — точка). Чтение клавиши командой 0x4F: код 0x44 + 8·(строка KI−1) + (столбец DIG−1), бит 6 = 1 при нажатии.",
            );
        }
        CompKind::Keyboard { rows, cols } => {
            let mut r = *rows as i32;
            let mut ccols = *cols as i32;
            ui.label(
                RichText::new("Размер матрицы")
                    .font(bold_font(11.8))
                    .color(c_text_dim()),
            );
            ui.horizontal(|ui| {
                ui.label(RichText::new("Строк").size(11.5).color(c_text_faint()));
                ui.add(
                    DragValue::new(&mut r)
                        .range(1..=KB_ROWS_MAX as i32)
                        .speed(0.05),
                );
                ui.add_space(6.0);
                ui.label(RichText::new("Столбцов").size(11.5).color(c_text_faint()));
                ui.add(
                    DragValue::new(&mut ccols)
                        .range(1..=KB_COLS_MAX as i32)
                        .speed(0.05),
                );
            });
            let rn = (r as u8).clamp(1, KB_ROWS_MAX);
            let cn = (ccols as u8).clamp(1, KB_COLS_MAX);
            if rn != *rows || cn != *cols {
                if let Some(cc) = s.sch.comp_mut(id) {
                    if let CompKind::Keyboard { rows, cols } = &mut cc.kind {
                        *rows = rn;
                        *cols = cn;
                    }
                }
                s.sch.drop_invalid_wires();
                s.sch.touch();
                s.canvas.pending_wire = None;
                s.sim.release_all_buttons(&s.sch);
                s.sim.sync(&s.sch);
                s.status = format!(
                    "{}: клавиатура {}×{} ({} клавиш)",
                    c.label,
                    rn,
                    cn,
                    rn as u16 * cn as u16
                );
            }
            info_row(
                ui,
                "Клавиш",
                &format!("{} ({}×{})", rn as u16 * cn as u16, rn, cn),
            );
            let mut down: Vec<String> = s
                .sim
                .kb_pressed
                .iter()
                .filter(|(cid, _, _)| *cid == id)
                .map(|(_, rr, cc)| format!("R{}–C{}", rr + 1, cc + 1))
                .collect();
            down.sort();
            let pressed = if down.is_empty() {
                "нет".to_string()
            } else {
                down.join(", ")
            };
            info_row(ui, "Нажато", &pressed);
            hint_box(
                ui,
                "Матричная клавиатура: клавиша r.c на схеме (подписана «строка.столбец») замыкает вывод Rr (слева) и Cc (справа). Нажимайте клавиши мышью на схеме; сканируйте матрицу выводами МК — например, поочерёдно притягивая строки к земле и читая столбцы с подтяжкой к питанию.",
            );
        }
        CompKind::Pot { pos } => {
            let mut pct = *pos * 100.0;
            ui.horizontal(|ui| {
                ui.label(RichText::new("Положение движка").font(bold_font(11.8)).color(c_text_dim()));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(format!("{:.0} %", pct)).font(bold_font(12.3)).color(c_accent_dark()));
                });
            });
            if win_slider(ui, &mut pct, 0.0, 100.0, 1.0) {
                if let Some(cc) = s.sch.comp_mut(id) {
                    if let CompKind::Pot { pos } = &mut cc.kind {
                        *pos = (pct / 100.0).clamp(0.0, 1.0);
                    }
                }
                s.sch.touch();
            }
            info_row(ui, "Напряжение на W", &format!("{:.2} В", pct / 100.0 * 5.0));
            hint_box(
                ui,
                "Потенциометр делит питание 5 В: VCC — верхний вывод, GND — нижний, W — движок (0…5 В). АЦП МК читает напряжение на W. На схеме потенциометр можно вращать перетаскиванием.",
            );
        }
        CompKind::Custom { def } => match s.sch.custom_def(def).map(|d| d.kind.clone()) {
            Some(CustomKind::Indicator { color }) => {
                let on = s.sim.led_on.get(&id).copied().unwrap_or(false);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Состояние:").size(12.0).color(c_text_dim()));
                    if on {
                        pill(ui, "горит", c_success(), c_success_bg());
                    } else {
                        pill(ui, "погашен", c_text_dim(), c_neutral_bg());
                    }
                });
                ui.add_space(4.0);
                ui.label(RichText::new("Цвет индикатора (для всех экземпляров)").font(bold_font(11.8)).color(c_text_dim()));
                led_color_row(ui, id, s, color);
                ui.add_space(4.0);
                hint_box(ui, "Пользовательский индикатор: выводы A (анод) и K (катод).");
            }
            Some(CustomKind::Button) => {
                let pressed = s.sim.pressed.contains(&id);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Состояние:").size(12.0).color(c_text_dim()));
                    if pressed {
                        pill(ui, "нажата", c_accent_dark(), c_accent_soft());
                    } else {
                        pill(ui, "отпущена", c_text_dim(), c_neutral_bg());
                    }
                });
                hint_box(ui, "Пользовательская кнопка: выводы 1 и 2 замыкаются, пока кнопка нажата мышью.");
            }
            Some(CustomKind::Relay) => relay_live(ui, s, id, true),
            Some(CustomKind::Connector { pins }) => {
                info_row(ui, "Выводов", &format!("{}", pins));
                info_row(ui, "Тип", "пассивный клеммник");
                hint_box(
                    ui,
                    "Клеммник просто соединяет провода: несколько проводов на одном его выводе образуют одну цепь. Удобно для разводки питания и земли.",
                );
            }
            None => {
                hint_box(ui, "Определение модуля не найдено. Удалите компонент или создайте модуль с тем же именем.");
            }
        },
    }

    ui.add_space(8.0);
    hline(ui);
    ui.add_space(2.0);
    if ui
        .add(
            Button::new(RichText::new("Удалить компонент").color(c_danger()))
                .fill(c_danger_btn_bg())
                .stroke(Stroke::new(1.0, c_danger_btn_border()))
                .min_size(vec2(0.0, 27.0)),
        )
        .clicked()
    {
        actions.push(Action::DeleteSelected);
    }
    ui.label(
        RichText::new("Клавиша Delete удаляет выделенный компонент вместе с его проводами.")
            .size(11.0)
            .color(c_text_faint()),
    );
}

fn relay_live(ui: &mut Ui, s: &Session, id: u32, coil: bool) {
    let on = s.sim.relay_on.get(&id).copied().unwrap_or(false);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Состояние:").size(12.0).color(c_text_dim()));
        if on {
            pill(ui, "включено", c_success(), c_success_bg());
        } else {
            pill(ui, "выключено", c_text_dim(), c_neutral_bg());
        }
    });
    info_row(ui, "COM–NO", if on { "замкнуты" } else { "разомкнуты" });
    info_row(ui, "COM–NC", if on { "разомкнуты" } else { "замкнуты" });
    if coil {
        hint_box(
            ui,
            "Катушка подключена между IN и GND. Реле срабатывает при высоком уровне на IN (выше ~2,5 В); контактная группа COM–NO–NC коммутирует внешние цепи на схеме.",
        );
    }
}

/// Сигнальная плашка для цепи: (текст, цвет текста, цвет фона).
fn signal_pill(sig: crate::sim::PinSignal) -> (&'static str, Color32, Color32) {
    if sig.conflict {
        ("конфликт уровней (короткое замыкание)", c_danger(), c_danger_bg())
    } else if sig.high_drive {
        ("высокий уровень (+5 В)", c_sig_high(), c_danger_bg())
    } else if sig.pull_up {
        ("слабая подтяжка к питанию", c_warn(), c_warn_bg())
    } else if sig.low_drive {
        ("низкий уровень (GND)", c_accent_dark(), c_accent_soft())
    } else {
        ("высокий импеданс (обрыв)", c_text_dim(), c_neutral_bg())
    }
}

/// Найти сигнал любого вывода, входящего в цепь узла (обход по проводам и узлам).
fn junction_signal(s: &Session, node_id: u32) -> Option<crate::sim::PinSignal> {
    let signals = s.sim.pin_signals(&s.sch);
    let mut seen = std::collections::HashSet::new();
    let mut stack = vec![node_id];
    while let Some(nid) = stack.pop() {
        if !seen.insert(nid) {
            continue;
        }
        for w in &s.sch.wires {
            let other = if w.a == WireEnd::Node(nid) {
                Some(&w.b)
            } else if w.b == WireEnd::Node(nid) {
                Some(&w.a)
            } else {
                None
            };
            if let Some(o) = other {
                match o {
                    WireEnd::Pin(p) => return signals.get(&(p.comp, p.pin)).copied(),
                    WireEnd::Node(o2) => stack.push(*o2),
                }
            }
        }
    }
    None
}

fn wire_props(ui: &mut Ui, s: &mut Session, wi: usize, _actions: &mut [Action]) {
    let w = s.sch.wires[wi].clone();
    let a = end_title(&s.sch, &w.a);
    let b = end_title(&s.sch, &w.b);
    section_title(ui, "Свойства провода");
    ui.label(RichText::new(format!("{}  —  {}", a, b)).font(bold_font(13.0)).color(c_text()));
    ui.add_space(4.0);
    let sigs = s.sim.pin_signals(&s.sch);
    let mut sig = w
        .a
        .pin()
        .and_then(|p| sigs.get(&(p.comp, p.pin)).copied())
        .or_else(|| w.b.pin().and_then(|p| sigs.get(&(p.comp, p.pin)).copied()));
    if sig.is_none() {
        if let WireEnd::Node(nid) = w.a {
            sig = junction_signal(s, nid);
        } else if let WireEnd::Node(nid) = w.b {
            sig = junction_signal(s, nid);
        }
    }
    let sig = sig.unwrap_or_default();
    let (txt, fg, bg) = signal_pill(sig);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Сигнал в цепи:").size(12.0).color(c_text_dim()));
        pill(ui, txt, fg, bg);
    });
    ui.add_space(3.0);
    info_row(ui, "Трасса", if w.route.is_empty() { "автоматическая" } else { "задана вручную" });
    if !w.route.is_empty() {
        info_row(ui, "Точек трассы", &format!("{}", w.route.len()));
    }
    ui.add_space(4.0);
    hint_box(
        ui,
        "Провод можно перетаскивать: тяните любой его сегмент в сторону (шаг сетки 10). Щелчок по проводу выделяет его; если при прокладке другого провода щёлкнуть по этому проводу, на нём появится узел соединения. Кнопка ниже возвращает автоматическую трассу.",
    );
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if ui
            .add_enabled(
                !w.route.is_empty(),
                Button::new("Автоматическая трасса").min_size(vec2(0.0, 26.0)),
            )
            .on_hover_text("Сбросить ручные изломы и вернуть автоматическую трассировку")
            .clicked()
        {
            s.sch.reset_wire_route(wi);
            s.status = format!("Провод {} — {}: восстановлена автоматическая трасса", a, b);
        }
        if ui
            .add(
                Button::new(RichText::new("Удалить провод").color(c_danger()))
                    .fill(c_danger_btn_bg())
                    .stroke(Stroke::new(1.0, c_danger_btn_border()))
                    .min_size(vec2(0.0, 26.0)),
            )
            .clicked()
        {
            s.sch.remove_wire(wi);
            s.sel_wire = None;
            s.sim.sync(&s.sch);
            s.status = format!("Провод {} — {} удалён", a, b);
        }
    });
}

fn junction_props(ui: &mut Ui, s: &mut Session, nid: u32) {
    let Some(j) = s.sch.junction(nid).cloned() else {
        return;
    };
    let deg = s.sch.node_degree(nid);
    section_title(ui, "Узел соединения");
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!("Узел {}", j.id))
                .font(bold_font(13.5))
                .color(c_text()),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            pill(ui, &format!("проводов: {}", deg), c_text_dim(), c_neutral_bg());
        });
    });
    info_row(ui, "Координаты", &format!("({:.0}; {:.0})", j.pos[0], j.pos[1]));
    if let Some(sig) = junction_signal(s, nid) {
        let (txt, fg, bg) = signal_pill(sig);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Сигнал:").size(12.0).color(c_text_dim()));
            pill(ui, txt, fg, bg);
        });
    }
    ui.add_space(4.0);
    info_row(ui, "Тип", if deg >= 2 { "точка соединения проводов" } else { "свободный конец провода" });
    ui.add_space(4.0);
    hint_box(
        ui,
        "Узел — это стык проводов: он появляется, когда провод присоединяют к другому проводу, и соединяет все подключённые к нему провода в одну цепь. Перетаскивайте узел мышью, чтобы менять трассу проводов. Щелчок по узлу начинает от него новый провод. Удаление узла с двумя проводами объединяет их в один; с большим числом проводов — удаляет подключённые провода.",
    );
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if accent_button(ui, "Провод от узла").clicked() {
            s.canvas.pending_wire = Some(WireEnd::Node(nid));
            s.status = format!(
                "Провод от узла {}: выберите вывод, узел или существующий провод (Esc — отмена)",
                nid
            );
        }
        if ui
            .add(
                Button::new(RichText::new("Удалить узел").color(c_danger()))
                    .fill(c_danger_btn_bg())
                    .stroke(Stroke::new(1.0, c_danger_btn_border()))
                    .min_size(vec2(0.0, 28.0)),
            )
            .clicked()
        {
            s.sel_junction = None;
            s.sch.remove_junction(nid);
            s.canvas.pending_wire = None;
            s.sim.sync(&s.sch);
            s.status = if deg == 2 {
                format!("Узел {} удалён — два провода объединены в один", nid)
            } else {
                format!("Узел {} удалён (отсоединено проводов: {})", nid, deg)
            };
        }
    });
}

fn overview(ui: &mut Ui, s: &mut Session, actions: &mut Vec<Action>) {
    section_title(ui, "Обзор проекта");
    let mcu = s.sch.mcu();
    if let Some(m) = mcu {
        if let CompKind::Mcu { chip } = m.kind {
            ui.label(
                RichText::new(format!("{} — {}", m.label, chip.name()))
                    .font(bold_font(13.5))
                    .color(c_text()),
            );
            let info = chip.info();
            ui.label(
                RichText::new(format!(
                    "Flash {} Б · ОЗУ {} Б · EEPROM {} Б · {}",
                    info.flash_bytes, info.sram_size, info.eeprom_size, fmt_hz(s.sch.clock_hz)
                ))
                .size(11.8)
                .color(c_text_dim()),
            );
        }
    } else {
        Frame::none()
            .fill(c_warn_bg())
            .rounding(Rounding::same(5.0))
            .inner_margin(Margin::symmetric(8.0, 6.0))
            .show(ui, |ui| {
                ui.label(
                    RichText::new("На схеме нет микроконтроллера. Добавьте ATtiny13, ATtiny2313 или ATmega8 из библиотеки слева.")
                        .size(12.0)
                        .color(c_warn()),
                );
            });
    }
    ui.add_space(4.0);
    let used = s.sim.cpu.flash_bytes.iter().filter(|b| **b != 0xFF).count();
    let fw_desc = if s.sim.cpu.has_program() {
        format!("{} ({} Б)", s.firmware_name, used)
    } else {
        "не загружена".to_string()
    };
    info_row(ui, "Прошивка", &fw_desc);
    info_row(ui, "Компонентов", &format!("{}", s.sch.components.len()));
    info_row(ui, "Проводов", &format!("{}", s.sch.wires.len()));
    info_row(
        ui,
        "Цепей",
        &format!("{}", s.sim.netlist.as_ref().map(|n| n.num_nets).unwrap_or(0)),
    );
    info_row(ui, "Пользовательских модулей", &format!("{}", s.sch.custom_defs.len()));
    ui.add_space(6.0);

    if !s.sim.cpu.has_program() && mcu.is_some() {
        if accent_button(ui, "Загрузить прошивку…").clicked() {
            actions.push(Action::LoadFirmware);
        }
        ui.add_space(4.0);
    }

    Frame::none()
        .fill(c_card())
        .stroke(Stroke::new(1.0, c_border()))
        .rounding(Rounding::same(6.0))
        .inner_margin(Margin::same(9.0))
        .show(ui, |ui| {
            ui.label(RichText::new("Подсказки").font(bold_font(12.0)).color(c_text()));
            ui.add_space(2.0);
            for line in [
                "• Выберите компонент на схеме, чтобы изменить его свойства.",
                "• Щёлкните по выводу, затем по другому выводу — протянется провод.",
                "• Тяните пустое место мышью — панорама; колесо мыши — масштаб.",
                "• Кнопки нажимаются мышью прямо на схеме, температура DS18B20 меняется здесь.",
                "• Клик по строке дизассемблера слева от команды ставит точку останова.",
                "• Примеры готовых схем — в меню «Примеры».",
            ] {
                ui.label(RichText::new(line).size(12.0).color(c_text_dim()));
            }
        });
}
