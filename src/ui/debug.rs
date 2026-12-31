//! Панели отладки: консоль UART, память, данные модулей, регистры и дизассемблер.

use super::theme::*;
use crate::app::Session;
use crate::avr::cpu::{FLAG_C, FLAG_H, FLAG_I, FLAG_N, FLAG_S, FLAG_T, FLAG_V, FLAG_Z};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CursorIcon, FontId, Frame, Key, Label, Layout,
    Margin, RichText, Rounding, ScrollArea, Sense, Stroke, TextEdit, Ui,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BottomTab {
    Uart,
    Memory,
    Modules,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MemoryTab {
    Flash,
    Ram,
    Eeprom,
    Io,
}

pub struct DebugUi {
    pub bottom_tab: BottomTab,
    pub memory_tab: MemoryTab,
    pub follow_pc: bool,
    pub uart_input: String,
    /// Строки, отправленные пользователем в МК (для отображения в консоли).
    pub uart_sent: String,
    pub last_pc: usize,
}

impl Default for DebugUi {
    fn default() -> Self {
        DebugUi {
            bottom_tab: BottomTab::Uart,
            memory_tab: MemoryTab::Flash,
            follow_pc: true,
            uart_input: String::new(),
            uart_sent: String::new(),
            last_pc: usize::MAX,
        }
    }
}

fn tab_button(ui: &mut Ui, text: &str, active: bool) -> bool {
    let font = if active {
        bold_font(13.0)
    } else {
        FontId::proportional(13.0)
    };
    let color = if active { c_accent() } else { c_text_dim() };
    let fill = if active { c_card() } else { Color32::TRANSPARENT };
    let stroke = if active {
        Stroke::new(1.0, c_border_strong())
    } else {
        Stroke::NONE
    };
    ui.add(
        egui::Button::new(RichText::new(text).font(font).color(color))
            .fill(fill)
            .stroke(stroke)
            .rounding(Rounding::same(5.0))
            .min_size(vec2(0.0, 26.0)),
    )
    .clicked()
}

fn small_tab(ui: &mut Ui, text: &str, active: bool) -> bool {
    let font = if active {
        bold_font(12.0)
    } else {
        FontId::proportional(12.0)
    };
    let color = if active { c_accent_dark() } else { c_text_dim() };
    let fill = if active { c_accent_soft() } else { Color32::TRANSPARENT };
    let stroke = if active {
        Stroke::new(1.0, c_accent())
    } else {
        Stroke::new(1.0, c_border())
    };
    ui.add(
        egui::Button::new(RichText::new(text).font(font).color(color))
            .fill(fill)
            .stroke(stroke)
            .rounding(Rounding::same(4.0))
            .min_size(vec2(0.0, 23.0)),
    )
    .clicked()
}

/// Нижняя панель с вкладками «Консоль UART», «Память», «Данные модулей».
pub fn bottom_panel(ui: &mut Ui, s: &mut Session, d: &mut DebugUi) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if tab_button(ui, "Консоль UART", d.bottom_tab == BottomTab::Uart) {
            d.bottom_tab = BottomTab::Uart;
        }
        if tab_button(ui, "Память", d.bottom_tab == BottomTab::Memory) {
            d.bottom_tab = BottomTab::Memory;
        }
        if tab_button(ui, "Данные модулей", d.bottom_tab == BottomTab::Modules) {
            d.bottom_tab = BottomTab::Modules;
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let info = match d.bottom_tab {
                BottomTab::Uart => format!(
                    "USART · принято {} байт",
                    s.sim.uart_tx.len()
                ),
                BottomTab::Memory => match d.memory_tab {
                    MemoryTab::Flash => format!("FLASH {} Б", s.sim.cpu.info.flash_bytes),
                    MemoryTab::Ram => format!("data space {} Б", s.sim.cpu.data.len()),
                    MemoryTab::Eeprom => format!("EEPROM {} Б", s.sim.cpu.eeprom.len()),
                    MemoryTab::Io => "I/O 0x20–0x5F".into(),
                },
                BottomTab::Modules => {
                    let n = s.sim.module_rows(&s.sch).len();
                    format!("модулей: {}", n)
                }
            };
            ui.label(RichText::new(info).size(11.5).color(c_text_faint()));
        });
    });
    ui.add_space(2.0);
    match d.bottom_tab {
        BottomTab::Uart => uart_tab(ui, s, d),
        BottomTab::Memory => memory_tab(ui, s, d),
        BottomTab::Modules => modules_tab(ui, s, d),
    }
}

fn uart_tab(ui: &mut Ui, s: &mut Session, d: &mut DebugUi) {
    let mut clear = false;
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("USART 9600 8N1 · PD1 (TXD) → ПК, PD0 (RXD) ← ПК")
                .size(11.5)
                .color(c_text_dim()),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.add(egui::Button::new("Очистить").min_size(vec2(0.0, 22.0))).clicked() {
                clear = true;
            }
        });
    });
    if clear {
        s.sim.clear_uart();
        d.uart_sent.clear();
    }

    // Высота терминала: всё оставшееся место за вычетом строки ввода (не даём панели расти).
    let bottom_row_h = 34.0;
    let console_h = (ui.available_height() - bottom_row_h).max(44.0);
    let inner_h = (console_h - 12.0).max(24.0);
    let mut out = s.sim.uart_text().replace("\r\n", "\n").replace('\r', "\n");
    if !d.uart_sent.is_empty() {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(&d.uart_sent);
    }
    let empty = out.is_empty();
    let shown = if empty {
        "Нет данных. Нажмите «Запуск» (F5) — вывод прошивки в USART появится здесь.".to_owned()
    } else {
        out
    };
    Frame::none()
        .fill(Color32::from_rgb(0x0C, 0x0C, 0x0C))
        .rounding(Rounding::same(5.0))
        .inner_margin(Margin::symmetric(10.0, 6.0))
        .show(ui, |ui| {
            ui.set_min_height(inner_h);
            ui.set_max_height(inner_h);
            ScrollArea::vertical()
                .id_salt("uart_console_scroll")
                .stick_to_bottom(true)
                .auto_shrink([false, false])
                .max_height(inner_h)
                .show(ui, |ui| {
                    let color = if empty {
                        Color32::from_rgb(0x8C, 0x93, 0x9A)
                    } else {
                        Color32::from_rgb(0xE6, 0xE6, 0xE6)
                    };
                    ui.add(
                        Label::new(RichText::new(shown).font(mono_font(12.2)).color(color)).wrap(),
                    );
                });
        });

    ui.add_space(2.0);
    // USART есть у ATmega8 (PD1/TXD, PD0/RXD) и ATtiny2313 (PD1/TXD, PD0/RXD).
    let has_usart = matches!(
        s.sim.chip,
        crate::avr::Chip::Atmega8 | crate::avr::Chip::Attiny2313
    );
    ui.horizontal(|ui| {
        ui.label(RichText::new("→ МК:").size(12.0).color(c_text_dim()));
        let edit = ui.add_enabled(
            has_usart,
            TextEdit::singleline(&mut d.uart_input)
                .hint_text("например, ++++++ (порог термометра)")
                .desired_width(260.0),
        );
        let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let mut send = false;
        if ui
            .add_enabled(
                has_usart && !d.uart_input.trim().is_empty(),
                egui::Button::new("Отправить"),
            )
            .clicked()
        {
            send = true;
        }
        if enter && has_usart && !d.uart_input.trim().is_empty() {
            send = true;
        }
        if send {
            let bytes = d.uart_input.as_bytes().to_vec();
            s.sim.send_uart(&bytes);
            d.uart_sent.push_str(&format!("> {}\n", d.uart_input));
            d.uart_input.clear();
            edit.request_focus();
        }
        if !has_usart {
            ui.label(
                RichText::new("USART есть у ATmega8 и ATtiny2313")
                    .size(11.5)
                    .color(c_text_faint()),
            );
        } else {
            ui.label(
                RichText::new("байты уйдут в приёмник USART сразу")
                    .size(11.5)
                    .color(c_text_faint()),
            );
        }
    });
}

fn memory_tab(ui: &mut Ui, s: &mut Session, d: &mut DebugUi) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if small_tab(ui, "FLASH", d.memory_tab == MemoryTab::Flash) {
            d.memory_tab = MemoryTab::Flash;
        }
        if small_tab(ui, "ОЗУ", d.memory_tab == MemoryTab::Ram) {
            d.memory_tab = MemoryTab::Ram;
        }
        if small_tab(ui, "EEPROM", d.memory_tab == MemoryTab::Eeprom) {
            d.memory_tab = MemoryTab::Eeprom;
        }
        if small_tab(ui, "I/O", d.memory_tab == MemoryTab::Io) {
            d.memory_tab = MemoryTab::Io;
        }
        let desc = match d.memory_tab {
            MemoryTab::Flash => "FLASH · адреса байтовые (как в avr-objdump); подсвечена строка с PC",
            MemoryTab::Ram => "ОЗУ · пространство данных: R0–R31, I/O, SRAM",
            MemoryTab::Eeprom => "EEPROM · энергонезависимая память данных",
            MemoryTab::Io => "РЕГИСТРЫ ВВОДА-ВЫВОДА · 0x20–0x5F",
        };
        ui.add_space(6.0);
        ui.label(RichText::new(desc).size(11.2).color(c_text_faint()));
    });
    ui.add_space(2.0);

    let cpu = &s.sim.cpu;
    let (bytes, base, marker): (&[u8], usize, Option<usize>) = match d.memory_tab {
        MemoryTab::Flash => (&cpu.flash_bytes, 0, Some(cpu.pc * 2)),
        MemoryTab::Ram => (&cpu.data, 0, None),
        MemoryTab::Eeprom => (&cpu.eeprom, 0, None),
        MemoryTab::Io => (&cpu.data[0x20..0x60], 0x20, None),
    };
    let rows = bytes.len().div_ceil(16);
    let h = ui.available_height().max(60.0);
    let row_h = 17.5;
    ui.spacing_mut().item_spacing.y = 0.0;
    ScrollArea::vertical()
        .id_salt("memory_scroll")
        .auto_shrink([false, false])
        .max_height(h)
        .show_rows(ui, row_h, rows, |ui, range| {
            for r in range {
                let start = r * 16;
                let end = (start + 16).min(bytes.len());
                let mut line = format!("{:04X}  ", base + start);
                for i in 0..16 {
                    if i == 8 {
                        line.push(' ');
                    }
                    if start + i < end {
                        line.push_str(&format!("{:02X} ", bytes[start + i]));
                    } else {
                        line.push_str("   ");
                    }
                }
                line.push(' ');
                let mut ascii = String::new();
                for &b in &bytes[start..end] {
                    ascii.push(if (0x20..=0x7E).contains(&b) { b as char } else { '.' });
                }
                line.push_str(&ascii);
                let is_pc_row = marker.map_or(false, |m| m >= base + start && m < base + end);
                let (rect, _) =
                    ui.allocate_exact_size(vec2(ui.available_width().max(200.0), row_h), Sense::hover());
                let p = ui.painter();
                if is_pc_row {
                    p.rect_filled(rect, Rounding::same(2.0), c_accent_soft());
                }
                p.text(
                    pos2(rect.left() + 3.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    line,
                    mono_font(12.0),
                    if is_pc_row { c_accent_dark() } else { c_text() },
                );
            }
        });
}

fn modules_tab(ui: &mut Ui, s: &mut Session, _d: &mut DebugUi) {
    if !s.sim.warnings.is_empty() {
        for w in &s.sim.warnings {
            Frame::none()
                .fill(c_danger_bg())
                .rounding(Rounding::same(5.0))
                .inner_margin(Margin::symmetric(8.0, 4.0))
                .show(ui, |ui| {
                    ui.label(RichText::new(format!("⚠ {}", w)).size(12.0).color(c_danger()));
                });
        }
        ui.add_space(2.0);
    }
    let rows = s.sim.module_rows(&s.sch);
    if rows.is_empty() {
        ui.label(
            RichText::new("На схеме пока нет модулей. Добавьте их из библиотеки слева.")
                .size(12.5)
                .color(c_text_dim()),
        );
        return;
    }
    let h = ui.available_height().max(60.0);
    ScrollArea::vertical()
        .id_salt("modules_scroll")
        .auto_shrink([false, false])
        .max_height(h)
        .show(ui, |ui| {
            egui::Grid::new("modules_table")
                .num_columns(3)
                .spacing([16.0, 4.0])
                .striped(true)
                .show(ui, |ui| {
                    ui.label(RichText::new("Модуль").font(bold_font(12.0)).color(c_text_dim()));
                    ui.label(RichText::new("Значение").font(bold_font(12.0)).color(c_text_dim()));
                    ui.label(RichText::new("Подробности").font(bold_font(12.0)).color(c_text_dim()));
                    ui.end_row();
                    for (name, val, det) in rows {
                        ui.label(RichText::new(name).font(bold_font(12.5)).color(c_text()));
                        ui.label(RichText::new(val).font(mono_font(12.0)).color(c_accent_dark()));
                        ui.label(RichText::new(det).size(12.0).color(c_text_dim()));
                        ui.end_row();
                    }
                });
        });
}

fn flag_badge(ui: &mut Ui, letter: &str, set: bool, tip: &str) {
    let (rect, resp) = ui.allocate_exact_size(vec2(25.0, 21.0), Sense::hover());
    let p = ui.painter();
    p.rect(
        rect,
        Rounding::same(4.0),
        if set { c_accent_fill() } else { c_neutral_bg() },
        Stroke::new(
            1.0,
            if set { c_accent_fill() } else { c_neutral_border() },
        ),
    );
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        letter,
        bold_font(11.5),
        if set { c_on_accent() } else { c_text_faint() },
    );
    resp.on_hover_text(format!("{}: {}", letter, tip));
}

/// Правая панель отладчика: состояние процессора, регистры, дизассемблер.
pub fn debug_panel(ui: &mut Ui, s: &mut Session, d: &mut DebugUi) {
    let cpu = &s.sim.cpu;
    let pc = cpu.pc;
    let byte_pc = pc * 2;

    ui.horizontal(|ui| {
        section_title(ui, "Отладка");
        if s.sim.running {
            pill(ui, "выполняется", c_success(), c_success_bg());
        } else if cpu.has_program() {
            pill(ui, "пауза", c_text_dim(), c_neutral_bg());
        } else {
            pill(ui, "нет прошивки", c_warn(), c_warn_bg());
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(format!("{} тактов", fmt_int(cpu.cycles)))
                    .size(11.0)
                    .color(c_text_faint()),
            );
        });
    });

    Frame::none()
        .fill(c_card())
        .stroke(Stroke::new(1.0, c_border()))
        .rounding(Rounding::same(6.0))
        .inner_margin(Margin::symmetric(8.0, 6.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(RichText::new("PC").size(10.5).color(c_text_faint()));
                ui.label(
                    RichText::new(format!("0x{:04X}", byte_pc))
                        .font(mono_font(12.2))
                        .color(c_accent_dark()),
                );
                ui.label(
                    RichText::new(format!("(слово 0x{:04X})", pc))
                        .size(10.5)
                        .color(c_text_faint()),
                );
                ui.add_space(4.0);
                ui.label(RichText::new("SP").size(10.5).color(c_text_faint()));
                ui.label(
                    RichText::new(format!("0x{:04X}", cpu.sp))
                        .font(mono_font(12.2))
                        .color(c_text()),
                );
            });
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(RichText::new("Тактов:").size(10.8).color(c_text_faint()));
                ui.label(
                    RichText::new(fmt_int(cpu.cycles))
                        .font(mono_font(11.5))
                        .color(c_text()),
                );
                ui.label(
                    RichText::new(format!(
                        "({})",
                        fmt_secs(cpu.cycles as f64 / s.sim.clock_hz.max(1) as f64)
                    ))
                    .size(10.8)
                    .color(c_text_dim()),
                );
                ui.add_space(4.0);
                ui.label(RichText::new("Команд:").size(10.8).color(c_text_faint()));
                ui.label(
                    RichText::new(fmt_int(cpu.total_instructions))
                        .font(mono_font(11.5))
                        .color(c_text()),
                );
            });
        });

    ui.add_space(3.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        ui.label(RichText::new("SREG").size(10.5).color(c_text_faint()));
        let sreg = cpu.sreg;
        let flags: [(u8, &str, &str); 8] = [
            (FLAG_I, "I", "глобальное разрешение прерываний"),
            (FLAG_T, "T", "флаг для инструкции BLD/BST"),
            (FLAG_H, "H", "полуперенос (перенос из младшей тетрады)"),
            (FLAG_S, "S", "знак: N xor V"),
            (FLAG_V, "V", "переполнение в дополнительном коде"),
            (FLAG_N, "N", "отрицательный результат"),
            (FLAG_Z, "Z", "нулевой результат"),
            (FLAG_C, "C", "перенос"),
        ];
        for (bit, letter, tip) in flags {
            flag_badge(ui, letter, sreg & bit != 0, tip);
        }
    });

    ui.add_space(4.0);
    ui.label(RichText::new("Регистры R0–R31").font(bold_font(11.8)).color(c_text_dim()));
    egui::Grid::new("debug_regs_grid")
        .num_columns(8)
        .spacing([7.0, 2.0])
        .show(ui, |ui| {
            for r in 0..4 {
                for c in 0..8 {
                    let i = r * 8 + c;
                    let v = cpu.data.get(i).copied().unwrap_or(0);
                    let resp = ui
                        .horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            ui.label(
                                RichText::new(format!("R{:<2}", i))
                                    .font(mono_font(9.6))
                                    .color(c_text_faint()),
                            );
                            ui.label(
                                RichText::new(format!("{:02X}", v))
                                    .font(mono_font(11.4))
                                    .color(c_text()),
                            );
                        })
                        .response;
                    resp.on_hover_text(format!(
                        "R{} = {} (0x{:02X}, 0b{:08b})",
                        i, v, v, v
                    ));
                }
                ui.end_row();
            }
        });

    ui.add_space(4.0);
    hline(ui);
    ui.horizontal(|ui| {
        section_title(ui, "Дизассемблер");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let before = d.follow_pc;
            ui.checkbox(&mut d.follow_pc, RichText::new("следовать за PC").size(11.5));
            if d.follow_pc && !before {
                d.last_pc = usize::MAX;
            }
        });
    });
    ui.label(
        RichText::new("● — точка останова (клик), двойной щелчок по строке — перейти на адрес")
            .size(10.5)
            .color(c_text_faint()),
    );

    if !cpu.has_program() {
        ui.add_space(6.0);
        Frame::none()
            .fill(c_card())
            .stroke(Stroke::new(1.0, c_border()))
            .rounding(Rounding::same(6.0))
            .inner_margin(Margin::same(10.0))
            .show(ui, |ui| {
                ui.label(
                    RichText::new("Прошивка не загружена. Загрузите HEX/BIN или откройте пример через меню «Файл» / «Примеры».")
                        .size(12.0)
                        .color(c_text_dim()),
                );
            });
        return;
    }

    let row_h = 19.5;
    let h = (ui.available_height() - 4.0).max(96.0);
    let pc_changed = d.last_pc != pc;
    let forced = if d.follow_pc && pc_changed {
        let view_h = h;
        Some((pc as f32 * row_h - (view_h - row_h) * 0.5).max(0.0))
    } else {
        None
    };
    // Показываем команды до конца загруженной программы плюс небольшой запас.
    let words_len = s.disasm_lines.len();
    let last_used = s
        .disasm_lines
        .iter()
        .rposition(|l| !l.is_empty())
        .map(|i| i + 1)
        .unwrap_or(0);
    let total = (last_used + 8).min(words_len);
    let mut toggle_bp: Option<usize> = None;
    let mut jump_pc: Option<usize> = None;
    let bps = &s.breakpoints;
    let lines = &s.disasm_lines;
    let flash = &s.sim.cpu.flash;

    let mut area = ScrollArea::vertical()
        .id_salt("disasm_scroll")
        .auto_shrink([false, false])
        .max_height(h);
    if let Some(off) = forced {
        area = area.vertical_scroll_offset(off);
    }
    // show_rows прибавляет к высоте строки item_spacing.y — обнуляем его, чтобы шаг строк
    // точно совпадал с row_h (иначе прокрутка к PC «уезжает»).
    ui.spacing_mut().item_spacing.y = 0.0;
    area.show_rows(ui, row_h, total, |ui, range| {
        for word in range {
            let text = lines.get(word).map(|x| x.as_str()).unwrap_or("");
            let is_pc = word == pc;
            let is_bp = bps.contains(&word);
            let (rect, resp) = ui.allocate_exact_size(
                vec2(ui.available_width().max(180.0), row_h),
                Sense::click(),
            );
            let gutter = egui::Rect::from_min_max(rect.min, pos2(rect.left() + 42.0, rect.bottom()));
            let on_gutter = resp
                .hover_pos()
                .map_or(false, |p| gutter.contains(p) && !text.is_empty());
            {
                let p = ui.painter();
                let bg = if is_pc {
                    Some(c_accent_soft())
                } else if is_bp {
                    Some(c_bp_bg())
                } else if resp.hovered() {
                    Some(c_row_hover())
                } else {
                    None
                };
                if let Some(bg) = bg {
                    p.rect_filled(rect.shrink2(vec2(0.0, 0.5)), Rounding::same(3.0), bg);
                }
                let cy = rect.center().y;
                // Указатель текущей команды.
                if is_pc {
                    let c = pos2(rect.left() + 8.0, cy);
                    p.add(egui::Shape::convex_polygon(
                        vec![
                            pos2(c.x - 3.4, c.y - 4.4),
                            pos2(c.x + 4.0, c.y),
                            pos2(c.x - 3.4, c.y + 4.4),
                        ],
                        c_accent(),
                        Stroke::NONE,
                    ));
                }
                // Гуттер точек останова.
                let gc = pos2(rect.left() + 27.0, cy);
                if !text.is_empty() {
                    if is_bp {
                        p.circle_filled(gc, 4.5, c_danger());
                    } else if on_gutter {
                        p.circle_stroke(gc, 4.1, Stroke::new(1.4, c_danger()));
                    } else {
                        p.circle_filled(gc, 2.1, c_gutter_dot());
                    }
                }
                let addr_col = if is_pc { c_accent_dark() } else { c_text_faint() };
                p.text(
                    pos2(rect.left() + 44.0, cy),
                    Align2::LEFT_CENTER,
                    format!("{:04X}", word * 2),
                    mono_font(11.0),
                    addr_col,
                );
                p.text(
                    pos2(rect.left() + 90.0, cy),
                    Align2::LEFT_CENTER,
                    format!("{:04X}", flash.get(word).copied().unwrap_or(0xFFFF)),
                    mono_font(11.0),
                    c_text_faint(),
                );
                if text.is_empty() {
                    p.text(
                        pos2(rect.left() + 126.0, cy),
                        Align2::LEFT_CENTER,
                        "·",
                        mono_font(11.5),
                        c_blank_dot(),
                    );
                } else {
                    let color = if is_pc {
                        c_accent_dark()
                    } else if is_bp {
                        c_bp_text()
                    } else {
                        c_text()
                    };
                    p.text(
                        pos2(rect.left() + 126.0, cy),
                        Align2::LEFT_CENTER,
                        text,
                        mono_font(11.8),
                        color,
                    );
                }
            }
            if resp.clicked() && !text.is_empty() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    if gutter.contains(pos) {
                        toggle_bp = Some(word);
                    }
                }
            }
            if resp.double_clicked() && !text.is_empty() {
                let in_gutter = resp
                    .interact_pointer_pos()
                    .map_or(false, |pos| gutter.contains(pos));
                if !in_gutter {
                    jump_pc = Some(word);
                }
            }
            if on_gutter {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
        }
    });

    if let Some(word) = toggle_bp {
        if !s.breakpoints.remove(&word) {
            s.breakpoints.insert(word);
        }
        s.status = format!(
            "Точка останова {} на адресе 0x{:04X}",
            if s.breakpoints.contains(&word) { "установлена" } else { "снята" },
            word * 2
        );
    }
    if let Some(word) = jump_pc {
        s.sim.running = false;
        s.sim.cpu.pc = word;
        s.sim.cpu.pin_dirty = true;
        s.status = format!("PC установлен на 0x{:04X} (байт)", word * 2);
        d.last_pc = usize::MAX;
    }
    d.last_pc = pc;
}
