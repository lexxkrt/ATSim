//! Оболочка приложения: строка меню, панель инструментов, библиотека, правая панель, вкладки.

use super::{Action, App, Modal};
use crate::avr::Chip;
use crate::schematic::{CompKind, CustomKind, CustomDef};
use crate::ui::theme::*;
use crate::ui::{canvas, debug, props};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, Context, CursorIcon, FontId, Frame, Label, Layout,
    Margin, Rect, RichText, Rounding, ScrollArea, Sense, Shape, Stroke, Ui,
};

pub(crate) const SPEEDS: [(f32, &str); 6] = [
    (0.25, "0,25×"),
    (0.5, "0,5×"),
    (1.0, "1×"),
    (2.0, "2×"),
    (4.0, "4×"),
    (8.0, "8×"),
];

pub(crate) const CLOCKS: [(u32, &str); 4] = [
    (1_000_000, "1 МГц"),
    (1_200_000, "1,2 МГц"),
    (8_000_000, "8 МГц"),
    (16_000_000, "16 МГц"),
];

fn speed_label(v: f32) -> &'static str {
    SPEEDS
        .iter()
        .find(|(s, _)| (*s - v).abs() < 1e-3)
        .map(|(_, n)| *n)
        .unwrap_or("1×")
}

fn truncate_chars(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

fn menu_item(ui: &mut Ui, text: &str, shortcut: &str, enabled: bool) -> bool {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(256.0, 25.0), sense);
    let hovered = enabled && resp.hovered();
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if hovered {
            p.rect_filled(rect, Rounding::same(4.0), c_accent_soft());
        }
        let (fg, sc) = if !enabled {
            (c_text_faint(), c_text_faint())
        } else if hovered {
            (c_accent_dark(), c_accent_dark())
        } else {
            (c_text(), c_text_faint())
        };
        p.text(
            pos2(rect.left() + 9.0, rect.center().y),
            Align2::LEFT_CENTER,
            text,
            FontId::proportional(13.0),
            fg,
        );
        if !shortcut.is_empty() {
            p.text(
                pos2(rect.right() - 9.0, rect.center().y),
                Align2::RIGHT_CENTER,
                shortcut,
                FontId::proportional(11.5),
                sc,
            );
        }
    }
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    enabled && resp.clicked()
}

fn kind_name(k: &CompKind) -> &'static str {
    match k {
        CompKind::Mcu { .. } => "Микроконтроллер",
        CompKind::Led { .. } => "Светодиод",
        CompKind::Button { latching: true } => "Кнопка с фиксацией",
        CompKind::Button { .. } => "Кнопка",
        CompKind::Relay => "Реле",
        CompKind::Tm1637 => "TM1637",
        CompKind::Ds18b20 => "DS18B20",
        CompKind::Ds1307 => "DS1307",
        CompKind::Pot { .. } => "Потенциометр",
        CompKind::SegDisplay { .. } => "7-сегментный индикатор",
        CompKind::Tm1650 { .. } => "TM1650",
        CompKind::Keyboard { .. } => "Клавиатура",
        CompKind::Custom { .. } => "Модуль",
    }
}

// ---------------------------------------------------------------------------
// Строка меню
// ---------------------------------------------------------------------------

impl App {
    pub(super) fn menu_bar(&mut self, ctx: &Context, actions: &mut Vec<Action>) {
        egui::TopBottomPanel::top("menu_bar")
            .frame(Frame::none().fill(c_panel_bg()).inner_margin(Margin::symmetric(6.0, 2.0)))
            .show(ctx, |ui| {
                egui::menu::bar(ui, |ui| {
                    ui.menu_button("Файл", |ui| {
                        ui.style_mut().spacing.button_padding = vec2(4.0, 3.0);
                        if menu_item(ui, "Новый проект", "Ctrl+N", true) {
                            actions.push(Action::NewProject);
                            ui.close_menu();
                        }
                        if menu_item(ui, "Открыть…", "Ctrl+O", true) {
                            actions.push(Action::OpenProject);
                            ui.close_menu();
                        }
                        ui.separator();
                        if menu_item(ui, "Сохранить", "Ctrl+S", true) {
                            actions.push(Action::SaveProject);
                            ui.close_menu();
                        }
                        if menu_item(ui, "Сохранить как…", "Ctrl+Shift+S", true) {
                            actions.push(Action::SaveProjectAs);
                            ui.close_menu();
                        }
                        ui.separator();
                        if menu_item(ui, "Загрузить прошивку…", "Ctrl+L", true) {
                            actions.push(Action::LoadFirmware);
                            ui.close_menu();
                        }
                        if menu_item(ui, "Прошить в МК (USBasp)…", "", true) {
                            actions.push(Action::FlashMcu);
                            ui.close_menu();
                        }
                        ui.separator();
                        if menu_item(ui, "Закрыть вкладку", "Ctrl+W", true) {
                            actions.push(Action::CloseActive);
                            ui.close_menu();
                        }
                        if menu_item(ui, "Выход", "", true) {
                            actions.push(Action::Quit);
                            ui.close_menu();
                        }
                    });
                    ui.menu_button("Правка", |ui| {
                        let has_sel = self.sessions.get(self.active).map_or(false, |s| {
                            s.sel_comp.is_some()
                                || s.sel_wire.is_some()
                                || s.sel_junction.is_some()
                        });
                        if menu_item(ui, "Удалить выделенное", "Delete", has_sel) {
                            actions.push(Action::DeleteSelected);
                            ui.close_menu();
                        }
                        ui.separator();
                        if menu_item(ui, "Создать модуль…", "", true) {
                            actions.push(Action::NewModule);
                            ui.close_menu();
                        }
                    });
                    ui.menu_button("Вид", |ui| {
                        if let Some(s) = self.sessions.get_mut(self.active) {
                            let mut g = s.canvas.show_grid;
                            if ui.checkbox(&mut g, "Показать сетку").changed() {
                                s.canvas.show_grid = g;
                            }
                        }
                        let mut dark = self.dark;
                        if ui.checkbox(&mut dark, "Тёмная тема").changed() {
                            actions.push(Action::SetTheme(dark));
                            ui.close_menu();
                        }
                        ui.separator();
                        if menu_item(ui, "Вписать схему в окно", "Ctrl+0", true) {
                            actions.push(Action::FitView);
                            ui.close_menu();
                        }
                    });
                    ui.menu_button("Симуляция", |ui| {
                        let (running, has_prog) = match self.sessions.get(self.active) {
                            Some(s) => (s.sim.running, s.sim.cpu.has_program()),
                            None => (false, false),
                        };
                        if menu_item(ui, if running { "Пауза" } else { "Запуск" }, "F5", true) {
                            if running {
                                self.pause_run_inner();
                            } else {
                                self.start_run_inner();
                            }
                            ui.close_menu();
                        }
                        if menu_item(ui, "Шаг (одна команда)", "F10", has_prog) {
                            if let Some(s) = self.sessions.get_mut(self.active) {
                                s.step_one();
                            }
                            ui.close_menu();
                        }
                        if menu_item(ui, "Сброс микроконтроллера", "F8", has_prog) {
                            if let Some(s) = self.sessions.get_mut(self.active) {
                                s.reset_mcu();
                            }
                            ui.close_menu();
                        }
                        ui.separator();
                        ui.menu_button("Скорость симуляции", |ui| {
                            let cur = self
                                .sessions
                                .get(self.active)
                                .map(|s| s.sim.speed)
                                .unwrap_or(1.0);
                            for (v, name) in SPEEDS {
                                let mark = if (cur - v).abs() < 1e-3 { "● " } else { "   " };
                                if menu_item(ui, &format!("{}{}", mark, name), "", true) {
                                    if let Some(s) = self.sessions.get_mut(self.active) {
                                        s.sim.speed = v;
                                        s.status = format!("Скорость симуляции: {}", name);
                                    }
                                    ui.close_menu();
                                }
                            }
                        });
                        ui.menu_button("Тактовая частота МК", |ui| {
                            let cur = self
                                .sessions
                                .get(self.active)
                                .map(|s| s.sch.clock_hz)
                                .unwrap_or(8_000_000);
                            for (hz, name) in CLOCKS {
                                let mark = if (cur as i64 - hz as i64).abs() < 1000 { "● " } else { "   " };
                                if menu_item(ui, &format!("{}{}", mark, name), "", true) {
                                    if let Some(s) = self.sessions.get_mut(self.active) {
                                        s.set_clock(hz);
                                    }
                                    ui.close_menu();
                                }
                            }
                        });
                        ui.separator();
                        if menu_item(ui, "Очистить консоль UART", "", true) {
                            actions.push(Action::ClearUart);
                            ui.close_menu();
                        }
                    });
                    ui.menu_button("Примеры", |ui| {
                        for (i, (name, _desc)) in super::examples::EXAMPLES.iter().enumerate() {
                            if menu_item(ui, name, "", true) {
                                actions.push(Action::LoadExample(i));
                                ui.close_menu();
                            }
                        }
                    });
                    ui.menu_button("Справка", |ui| {
                        if menu_item(ui, "Справка и горячие клавиши", "F1", true) {
                            actions.push(Action::ShowHelp);
                            ui.close_menu();
                        }
                        ui.separator();
                        let checking = matches!(self.update.phase, super::update::UpdatePhase::Checking);
                        let check_label = if checking {
                            "Проверка обновлений…"
                        } else {
                            "Проверить обновления…"
                        };
                        if menu_item(ui, check_label, "", true) {
                            actions.push(Action::CheckUpdates);
                            ui.close_menu();
                        }
                        let mut auto = self.settings.auto_update;
                        if ui
                            .checkbox(&mut auto, "Проверять обновления автоматически")
                            .on_hover_text(
                                "ATSim проверяет новые сборки в GitHub Releases при запуске (не чаще раза в 5 минут) и раз в час, пока открыт, и предлагает установить обновление",
                            )
                            .changed()
                        {
                            actions.push(Action::SetAutoUpdate(auto));
                        }
                        ui.separator();
                        if menu_item(ui, "О программе", "", true) {
                            actions.push(Action::ShowAbout);
                            ui.close_menu();
                        }
                    });
                    // Переключатель темы в правой части строки меню.
                    let dark = self.dark;
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if theme_switch(ui, dark) {
                            actions.push(Action::ToggleTheme);
                        }
                    });
                });
            });
    }
}

/// Переключатель «Тёмная тема» в стиле Windows 11: подпись и тумблер.
fn theme_switch(ui: &mut Ui, dark: bool) -> bool {
    let font = FontId::proportional(12.0);
    let label = "Тёмная тема";
    let text_w = ui
        .fonts(|f| f.layout_no_wrap(label.to_string(), font.clone(), c_text()).size().x);
    let (rect, resp) = ui.allocate_exact_size(vec2(text_w + 9.0 + 34.0 + 14.0, 23.0), Sense::click());
    let hovered = resp.hovered();
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if hovered {
            p.rect(rect, Rounding::same(5.0), c_control_hover(), Stroke::NONE);
        }
        p.text(
            pos2(rect.left() + 8.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            font,
            c_text_dim(),
        );
        let track = Rect::from_center_size(
            pos2(rect.right() - 7.0 - 17.0, rect.center().y),
            vec2(32.0, 17.0),
        );
        let (track_bg, track_stroke) = if dark {
            (c_accent_fill(), Stroke::new(1.0, c_accent_fill()))
        } else {
            (c_neutral_bg(), Stroke::new(1.0, c_border_hover()))
        };
        p.rect(track, Rounding::same(8.5), track_bg, track_stroke);
        let kx = if dark {
            track.right() - 9.0
        } else {
            track.left() + 9.0
        };
        p.circle_filled(
            pos2(kx, track.center().y),
            5.8,
            if dark { c_on_accent() } else { c_text_dim() },
        );
    }
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp.on_hover_text("Переключить светлую / тёмную тему (Ctrl+T)").clicked()
}

// ---------------------------------------------------------------------------
// Панель инструментов
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum TbIcon {
    Play,
    Pause,
    Step,
    Reset,
}

fn tb_button(ui: &mut Ui, icon: TbIcon, label: &str, primary: bool, enabled: bool) -> bool {
    let font = if primary {
        bold_font(13.0)
    } else {
        FontId::proportional(13.0)
    };
    let text_w = ui
        .fonts(|f| f.layout_no_wrap(label.to_string(), font.clone(), Color32::WHITE).size().x);
    let w = 12.0 + 13.0 + 7.0 + text_w + 12.0;
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 30.0), sense);
    let hovered = enabled && resp.hovered();
    let pressed = enabled && resp.is_pointer_button_down_on();
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let r = Rounding::same(5.0);
        let (bg, border, fg, ic) = if !enabled {
            (
                c_control_disabled_bg(),
                Stroke::new(1.0, c_border()),
                c_text_faint(),
                c_control_disabled_fg(),
            )
        } else if primary {
            (
                if pressed {
                    c_accent_pressed()
                } else if hovered {
                    c_accent_hover()
                } else {
                    c_accent_fill()
                },
                Stroke::NONE,
                c_on_accent(),
                c_on_accent(),
            )
        } else {
            (
                if pressed {
                    c_control_pressed()
                } else if hovered {
                    c_control_hover()
                } else {
                    c_card()
                },
                Stroke::new(1.0, c_border_strong()),
                c_text(),
                c_accent(),
            )
        };
        p.rect(rect, r, bg, border);
        let cx = rect.left() + 18.5;
        let cy = rect.center().y;
        match icon {
            TbIcon::Play => {
                p.add(Shape::convex_polygon(
                    vec![
                        pos2(cx - 4.2, cy - 5.6),
                        pos2(cx + 5.6, cy),
                        pos2(cx - 4.2, cy + 5.6),
                    ],
                    ic,
                    Stroke::NONE,
                ));
            }
            TbIcon::Pause => {
                p.rect_filled(
                    Rect::from_min_size(pos2(cx - 5.4, cy - 5.6), vec2(3.6, 11.2)),
                    Rounding::same(1.0),
                    ic,
                );
                p.rect_filled(
                    Rect::from_min_size(pos2(cx + 1.8, cy - 5.6), vec2(3.6, 11.2)),
                    Rounding::same(1.0),
                    ic,
                );
            }
            TbIcon::Step => {
                p.add(Shape::convex_polygon(
                    vec![
                        pos2(cx - 5.8, cy - 5.6),
                        pos2(cx + 2.4, cy),
                        pos2(cx - 5.8, cy + 5.6),
                    ],
                    ic,
                    Stroke::NONE,
                ));
                p.rect_filled(
                    Rect::from_min_size(pos2(cx + 4.0, cy - 5.6), vec2(2.4, 11.2)),
                    Rounding::same(1.0),
                    ic,
                );
            }
            TbIcon::Reset => {
                let rr = 4.9f32;
                let a0 = -0.55f32;
                let a1 = 4.80f32;
                let mut pts: Vec<egui::Pos2> = Vec::with_capacity(24);
                for i in 0..=22 {
                    let a = a0 + (a1 - a0) * i as f32 / 22.0;
                    pts.push(pos2(cx + rr * a.cos(), cy + rr * a.sin()));
                }
                p.add(Shape::line(pts, Stroke::new(1.9, ic)));
                let p0 = pos2(cx + rr * a0.cos(), cy + rr * a0.sin());
                let tang = vec2(a0.sin(), -a0.cos());
                let rad = vec2(a0.cos(), a0.sin());
                p.add(Shape::convex_polygon(
                    vec![p0 + tang * 4.6, p0 + rad * 3.0, p0 - rad * 3.0],
                    ic,
                    Stroke::NONE,
                ));
            }
        }
        p.text(pos2(rect.left() + 32.5, cy), Align2::LEFT_CENTER, label, font, fg);
    }
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    enabled && resp.clicked()
}

impl App {
    pub(super) fn toolbar(&mut self, ctx: &Context, actions: &mut Vec<Action>) {
        egui::TopBottomPanel::top("toolbar")
            .frame(
                Frame::none()
                    .fill(c_card())
                    .inner_margin(Margin::symmetric(10.0, 6.0))
                    .stroke(Stroke::new(1.0, c_border())),
            )
            .show(ctx, |ui| {
                let (running, has_prog, speed, clock, fw_name) = match self.sessions.get(self.active) {
                    Some(s) => (
                        s.sim.running,
                        s.sim.cpu.has_program(),
                        s.sim.speed,
                        s.sch.clock_hz,
                        s.firmware_name.clone(),
                    ),
                    None => (false, false, 1.0, 8_000_000, String::new()),
                };
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if running {
                        if tb_button(ui, TbIcon::Pause, "Пауза", true, true) {
                            self.pause_run_inner();
                        }
                    } else if tb_button(ui, TbIcon::Play, "Запуск", true, true) {
                        self.start_run_inner();
                    }
                    if tb_button(ui, TbIcon::Step, "Шаг", false, true) {
                        if let Some(s) = self.sessions.get_mut(self.active) {
                            s.step_one();
                        }
                    }
                    if tb_button(ui, TbIcon::Reset, "Сброс", false, has_prog) {
                        if let Some(s) = self.sessions.get_mut(self.active) {
                            s.reset_mcu();
                        }
                    }
                    vsep(ui);
                    let mut cur_speed = speed;
                    egui::ComboBox::from_id_salt("toolbar_speed")
                        .selected_text(RichText::new(speed_label(speed)).size(12.5))
                        .width(64.0)
                        .show_ui(ui, |ui| {
                            for (v, name) in SPEEDS {
                                ui.selectable_value(&mut cur_speed, v, name);
                            }
                        });
                    if (cur_speed - speed).abs() > 1e-4 {
                        if let Some(s) = self.sessions.get_mut(self.active) {
                            s.sim.speed = cur_speed;
                            s.status = format!("Скорость симуляции: {}", speed_label(cur_speed));
                        }
                    }
                    ui.label(RichText::new("скорость").size(11.5).color(c_text_faint()));
                    let mut cur_clock = clock;
                    egui::ComboBox::from_id_salt("toolbar_clock")
                        .selected_text(RichText::new(fmt_hz(clock)).size(12.5))
                        .width(84.0)
                        .show_ui(ui, |ui| {
                            for (hz, name) in CLOCKS {
                                ui.selectable_value(&mut cur_clock, hz, name);
                            }
                        })
                        .response
                        .on_hover_text("Тактовая частота микроконтроллера");
                    if cur_clock != clock {
                        if let Some(s) = self.sessions.get_mut(self.active) {
                            s.set_clock(cur_clock);
                        }
                    }
                    vsep(ui);
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Прошивка…").size(12.8))
                                .min_size(vec2(0.0, 28.0)),
                        )
                        .on_hover_text("Загрузить прошивку Intel HEX или BIN (Ctrl+L)")
                        .clicked()
                    {
                        actions.push(Action::LoadFirmware);
                    }
                    if has_prog {
                        ui.label(
                            RichText::new(truncate_chars(&fw_name, 24))
                                .size(12.0)
                                .color(c_text_dim()),
                        )
                        .on_hover_text(format!("Загружена прошивка: {}", fw_name));
                    } else {
                        ui.label(RichText::new("прошивка не загружена").size(12.0).color(c_text_faint()));
                    }
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Прошить в МК…").size(12.8))
                                .min_size(vec2(0.0, 28.0)),
                        )
                        .on_hover_text(
                            "Прошить загруженную прошивку в реальный микроконтроллер через программатор USBasp (avrdude)",
                        )
                        .clicked()
                    {
                        actions.push(Action::FlashMcu);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if accent_button(ui, "+ Создать модуль")
                            .on_hover_text("Конструктор пользовательских модулей")
                            .clicked()
                        {
                            actions.push(Action::NewModule);
                        }
                    });
                });
            });
    }

    pub(super) fn status_bar(&mut self, ctx: &Context) {
        egui::TopBottomPanel::bottom("status_bar")
            .exact_height(27.0)
            .frame(
                Frame::none()
                    .fill(c_status_bg())
                    .inner_margin(Margin::symmetric(10.0, 3.0))
                    .stroke(Stroke::new(1.0, c_border())),
            )
            .show(ctx, |ui| {
                let Some(s) = self.sessions.get(self.active) else {
                    return;
                };
                let running = s.sim.running;
                let status = s.status.clone();
                let chip = s.sim.chip.name();
                let clock = s.sch.clock_hz;
                let cycles = s.sim.cpu.cycles;
                let zoom = s.canvas.zoom;
                let has_prog = s.sim.cpu.has_program();
                ui.horizontal(|ui| {
                    let right_w = 440.0;
                    let left_w = (ui.available_width() - right_w).max(140.0);
                    ui.allocate_ui_with_layout(
                        vec2(left_w, 20.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            let (rect, _) = ui.allocate_exact_size(vec2(10.0, 18.0), Sense::hover());
                            let dot = if running {
                                c_success()
                            } else if has_prog {
                                c_sig_float()
                            } else {
                                c_warn()
                            };
                            ui.painter().circle_filled(rect.center(), 4.0, dot);
                            ui.add(
                                Label::new(RichText::new(status).size(12.0).color(c_text_dim()))
                                    .truncate(),
                            );
                        },
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        ui.label(
                            RichText::new(format!("масштаб {:.0}%", zoom * 100.0))
                                .size(11.5)
                                .color(c_text_faint()),
                        );
                        ui.label(RichText::new("·").size(11.5).color(c_text_faint()));
                        ui.label(
                            RichText::new(format!("{} тактов", fmt_int(cycles)))
                                .size(11.5)
                                .color(c_text_dim()),
                        );
                        ui.label(RichText::new("·").size(11.5).color(c_text_faint()));
                        ui.label(RichText::new(fmt_hz(clock)).size(11.5).color(c_text_dim()));
                        ui.label(RichText::new("·").size(11.5).color(c_text_faint()));
                        ui.label(
                            RichText::new(chip)
                                .font(bold_font(11.5))
                                .color(c_text_dim()),
                        );
                        ui.label(RichText::new("·").size(11.5).color(c_text_faint()));
                        ui.label(
                            RichText::new(format!("ATSim {}", crate::updater::VERSION))
                                .size(11.5)
                                .color(c_text_faint()),
                        )
                        .on_hover_text("Версия ATSim: «Справка → Проверить обновления…»");
                    });
                });
            });
    }
}

// ---------------------------------------------------------------------------
// Левая панель: библиотека
// ---------------------------------------------------------------------------

fn custom_library_item(ui: &mut Ui, title: &str, subtitle: &str, color: Color32) -> (bool, bool) {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 43.0), Sense::click());
    let hover = resp.hovered();
    let pos = resp.hover_pos().or_else(|| resp.interact_pointer_pos());
    let del_zone = Rect::from_min_max(
        pos2(rect.right() - 28.0, rect.top() + 7.0),
        pos2(rect.right() - 5.0, rect.bottom() - 7.0),
    );
    let on_del = pos.map_or(false, |p| del_zone.contains(p));
    let mut add = false;
    let mut del = false;
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let r = rect.shrink2(vec2(0.0, 1.0));
        let bg = if hover && !on_del { c_accent_soft() } else { c_card() };
        let stroke = if hover && !on_del {
            Stroke::new(1.0, c_accent())
        } else {
            Stroke::new(1.0, c_border())
        };
        p.rect(r, Rounding::same(6.0), bg, stroke);
        let x = r.left() + 10.0;
        p.circle_filled(pos2(x + 5.0, r.center().y), 4.2, color);
        let tx = x + 17.0;
        p.text(
            pos2(tx, r.top() + 13.0),
            Align2::LEFT_CENTER,
            truncate_chars(title, 20),
            bold_font(12.8),
            c_text(),
        );
        p.text(
            pos2(tx, r.top() + 29.0),
            Align2::LEFT_CENTER,
            truncate_chars(subtitle, 27),
            FontId::proportional(10.4),
            c_text_dim(),
        );
        if on_del {
            p.rect_filled(del_zone, Rounding::same(4.0), c_danger_bg());
        }
        let dc = if on_del { c_danger() } else { c_text_faint() };
        let c = del_zone.center();
        let k = 3.8;
        p.line_segment(
            [pos2(c.x - k, c.y - k), pos2(c.x + k, c.y + k)],
            Stroke::new(1.6, dc),
        );
        p.line_segment(
            [pos2(c.x + k, c.y - k), pos2(c.x - k, c.y + k)],
            Stroke::new(1.6, dc),
        );
    }
    if hover {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if resp.clicked() && on_del {
        del = true;
    } else if resp.double_clicked() && !on_del {
        add = true;
    }
    let _ = resp.on_hover_text(if on_del {
        "Удалить модуль из библиотеки"
    } else {
        "Двойной щелчок — добавить экземпляр модуля на схему"
    });
    (add, del)
}

/// Заголовок сворачиваемой группы библиотеки. Возвращает true, если группа открыта;
/// щелчок по заголовку сворачивает или разворачивает её.
fn library_group(ui: &mut Ui, title: &str, count: usize, open: &mut bool) -> bool {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 26.0), Sense::click());
    let hovered = resp.hovered();
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if hovered {
            p.rect(
                rect.shrink2(vec2(0.0, 1.0)),
                Rounding::same(5.0),
                c_control_hover(),
                Stroke::NONE,
            );
        }
        // Шеврон: вниз у открытой группы, вправо у свёрнутой.
        let c = pos2(rect.left() + 10.0, rect.center().y);
        let chev = Stroke::new(1.8, c_text_dim());
        if *open {
            p.line_segment([pos2(c.x - 4.0, c.y - 2.2), pos2(c.x, c.y + 2.4)], chev);
            p.line_segment([pos2(c.x, c.y + 2.4), pos2(c.x + 4.0, c.y - 2.2)], chev);
        } else {
            p.line_segment([pos2(c.x - 2.2, c.y - 4.0), pos2(c.x + 2.4, c.y)], chev);
            p.line_segment([pos2(c.x + 2.4, c.y), pos2(c.x - 2.2, c.y + 4.0)], chev);
        }
        p.text(
            pos2(rect.left() + 21.0, rect.center().y),
            Align2::LEFT_CENTER,
            title.to_uppercase(),
            bold_font(10.8),
            if *open { c_text_dim() } else { c_text_faint() },
        );
        p.text(
            pos2(rect.right() - 4.0, rect.center().y),
            Align2::RIGHT_CENTER,
            format!("{}", count),
            FontId::proportional(10.2),
            c_text_faint(),
        );
    }
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if resp.clicked() {
        *open = !*open;
    }
    *open
}

impl App {
    pub(super) fn library_panel(&mut self, ctx: &Context, actions: &mut Vec<Action>) {
        egui::SidePanel::left("library_panel")
            .resizable(false)
            .exact_width(238.0)
            .frame(
                Frame::none()
                    .fill(c_panel_bg())
                    .inner_margin(Margin::symmetric(9.0, 9.0))
                    .stroke(Stroke::new(1.0, c_border())),
            )
            .show(ctx, |ui| {
                ScrollArea::vertical()
                    .id_salt("library_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.label(RichText::new("Библиотека").font(bold_font(18.0)).color(c_text()));
                        ui.label(
                            RichText::new(
                                "Дважды щёлкните по карточке — элемент появится на схеме в центре видимой области. Щелчок по заголовку группы сворачивает или разворачивает её.",
                            )
                            .size(11.3)
                            .color(c_text_faint()),
                        );
                        ui.add_space(4.0);
                        let mut to_add: Option<CompKind> = None;
                        let mut open = self.library_open;

                        if library_group(ui, "Микроконтроллеры", 3, &mut open[0]) {
                            if library_item(
                                ui,
                                "ATtiny13",
                                "1 КБ Flash · 64 Б ОЗУ · 8 выводов",
                                Some(c_accent()),
                                "ATtiny13: 8 выводов DIP, Timer0/Timer1, АЦП, компаратор (без USART)",
                            ) {
                                to_add = Some(CompKind::Mcu { chip: Chip::Attiny13 });
                            }
                            if library_item(
                                ui,
                                "ATtiny2313",
                                "2 КБ Flash · 128 Б ОЗУ · 20 выводов",
                                Some(c_accent()),
                                "ATtiny2313: 20 выводов DIP, Timer0/Timer1, USART, PCINT, компаратор (без АЦП)",
                            ) {
                                to_add = Some(CompKind::Mcu { chip: Chip::Attiny2313 });
                            }
                            if library_item(
                                ui,
                                "ATmega8",
                                "8 КБ Flash · 1 КБ ОЗУ · 28 выводов",
                                Some(c_accent()),
                                "ATmega8: 28 выводов DIP, три таймера, АЦП, USART",
                            ) {
                                to_add = Some(CompKind::Mcu { chip: Chip::Atmega8 });
                            }
                            ui.add_space(4.0);
                        }

                        if library_group(ui, "Индикаторы", 3, &mut open[1]) {
                            if library_item(
                                ui,
                                "TM1637",
                                "Индикатор 4 разряда · CLK/DIO",
                                Some(Color32::from_rgb(230, 60, 50)),
                                "TM1637: 4-разрядный семисегментный индикатор с двухпроводной шиной",
                            ) {
                                to_add = Some(CompKind::Tm1637);
                            }
                            if library_item(
                                ui,
                                "7-сегм. индикатор",
                                "4 разряда · точки · ОК/ОА",
                                Some(Color32::from_rgb(230, 60, 50)),
                                "7-сегментный индикатор 4 разряда с десятичными точками: прямое управление сегментами A–G, DP и разрядами DIG1–DIG4; в свойствах выбирается общий катод или общий анод",
                            ) {
                                to_add = Some(CompKind::SegDisplay { common_anode: false });
                            }
                            if library_item(
                                ui,
                                "TM1650",
                                "Дисплей 4×8 + клавиатура · SCL/SDA",
                                Some(Color32::from_rgb(240, 110, 50)),
                                "TM1650: драйвер 4-разрядного индикатора с точками (8 сегментов) и клавиатуры 4×7 по двухпроводной шине SCL/SDA; клавиатура включается в свойствах",
                            ) {
                                to_add = Some(CompKind::Tm1650 { keyboard: false });
                            }
                            ui.add_space(4.0);
                        }

                        if library_group(ui, "Датчики и часы", 2, &mut open[2]) {
                            if library_item(
                                ui,
                                "DS18B20",
                                "Датчик температуры · 1-Wire",
                                Some(Color32::from_rgb(0, 103, 192)),
                                "DS18B20: цифровой датчик температуры, шина 1-Wire, 9–12 бит",
                            ) {
                                to_add = Some(CompKind::Ds18b20);
                            }
                            if library_item(
                                ui,
                                "DS1307",
                                "Часы реального времени · I2C",
                                Some(Color32::from_rgb(255, 180, 84)),
                                "DS1307: часы реального времени с календарём, ОЗУ 56 байт и выходом SQW; шина I2C (адрес 0x68), аппаратный TWI ATmega8 или программный I2C",
                            ) {
                                to_add = Some(CompKind::Ds1307);
                            }
                            ui.add_space(4.0);
                        }

                        if library_group(ui, "Устройства и ввод", 6, &mut open[3]) {
                            if library_item(
                                ui,
                                "Реле",
                                "IN, GND · COM, NO, NC",
                                Some(Color32::from_rgb(70, 84, 104)),
                                "Реле: срабатывает при высоком уровне на IN, переключает COM на NO/NC",
                            ) {
                                to_add = Some(CompKind::Relay);
                            }
                            if library_item(
                                ui,
                                "Светодиод",
                                "Анод A · катод K",
                                Some(Color32::from_rgb(230, 60, 50)),
                                "Светодиод: горит при высоком уровне на A и низком на K",
                            ) {
                                to_add = Some(CompKind::Led { color: [230, 60, 50] });
                            }
                            if library_item(
                                ui,
                                "Кнопка",
                                "Замыкает контакты при нажатии",
                                Some(Color32::from_rgb(110, 120, 135)),
                                "Кнопка без фиксации: контакты 1–2 замкнуты, пока кнопка нажата",
                            ) {
                                to_add = Some(CompKind::Button { latching: false });
                            }
                            if library_item(
                                ui,
                                "Кнопка с фиксацией",
                                "Переключатель-защёлка",
                                Some(Color32::from_rgb(110, 120, 135)),
                                "Кнопка с фиксацией: щелчок переключает состояние контактов",
                            ) {
                                to_add = Some(CompKind::Button { latching: true });
                            }
                            if library_item(
                                ui,
                                "Клавиатура",
                                "Матрица клавиш · R×C",
                                Some(Color32::from_rgb(110, 120, 135)),
                                "Матричная клавиатура: настраиваемое число строк и столбцов; нажатая клавиша замыкает выводы строки R и столбца C",
                            ) {
                                to_add = Some(CompKind::Keyboard { rows: 4, cols: 4 });
                            }
                            if library_item(
                                ui,
                                "Потенциометр",
                                "Делитель 0…5 В · вывод W",
                                Some(Color32::from_rgb(180, 140, 60)),
                                "Потенциометр: напряжение на движке W пропорционально положению (0…5 В)",
                            ) {
                                to_add = Some(CompKind::Pot { pos: 0.5 });
                            }
                            ui.add_space(4.0);
                        }

                        let defs: Vec<CustomDef> = self
                            .sessions
                            .get(self.active)
                            .map(|s| s.sch.custom_defs.clone())
                            .unwrap_or_default();
                        if library_group(ui, "Пользовательские модули", defs.len(), &mut open[4]) {
                            if defs.is_empty() {
                                ui.label(
                                    RichText::new(
                                        "Пока нет своих модулей. Создайте индикатор, кнопку, реле или клеммник со своим названием и выводами.",
                                    )
                                    .size(11.3)
                                    .color(c_text_faint()),
                                );
                            }
                            let mut del_request: Option<String> = None;
                            for d in &defs {
                                let pins = match &d.kind {
                                    CustomKind::Connector { pins } => format!("{} выводов", pins),
                                    CustomKind::Button => "2 вывода · кнопка".into(),
                                    CustomKind::Relay => "5 выводов · реле".into(),
                                    CustomKind::Indicator { .. } => "2 вывода · индикатор".into(),
                                };
                                let col = match &d.kind {
                                    CustomKind::Indicator { color } => {
                                        Color32::from_rgb(color[0], color[1], color[2])
                                    }
                                    CustomKind::Relay => Color32::from_rgb(70, 84, 104),
                                    CustomKind::Connector { .. } => c_accent(),
                                    CustomKind::Button => Color32::from_rgb(110, 120, 135),
                                };
                                let (add, del) = custom_library_item(
                                    ui,
                                    &d.name,
                                    &format!("{} · {}", d.behavior_name(), pins),
                                    col,
                                );
                                if add {
                                    to_add = Some(CompKind::Custom { def: d.name.clone() });
                                }
                                if del {
                                    del_request = Some(d.name.clone());
                                }
                            }
                            if let Some(name) = del_request {
                                self.modal = Modal::ConfirmDeleteDef { name };
                            }
                            ui.add_space(4.0);
                        }
                        self.library_open = open;

                        ui.add_space(4.0);
                        if accent_button(ui, "+ Создать модуль…").clicked() {
                            actions.push(Action::NewModule);
                        }
                        ui.add_space(3.0);
                        ui.label(
                            RichText::new("Новый модуль сразу появится в библиотеке и на схеме.")
                                .size(11.0)
                                .color(c_text_faint()),
                        );
                        if let Some(kind) = to_add {
                            if let Some(s) = self.sessions.get_mut(self.active) {
                                let center = s.canvas.world_center();
                                let name = kind_name(&kind);
                                let is_rtc = matches!(kind, CompKind::Ds1307);
                                let (id, created) = s.add_component_smart(kind, center);
                                if created {
                                    let label = s
                                        .sch
                                        .comp(id)
                                        .map(|c| c.label.clone())
                                        .unwrap_or_default();
                                    let extra = match s.sch.comp(id).map(|c| &c.kind) {
                                        Some(CompKind::Mcu { chip }) => format!(" ({})", chip.name()),
                                        _ => String::new(),
                                    };
                                    if is_rtc {
                                        // Новый DS1307 в интерфейсе сразу ставим на локальное время ПК и запускаем.
                                        if let Some(rtc) = s.sim.ds1307.get_mut(&id) {
                                            rtc.set_pc_time();
                                        }
                                        s.status = format!(
                                            "DS1307 {} добавлен на схему — часы установлены по времени ПК и идут; подключите SDA/SCL и питание",
                                            label
                                        );
                                    } else {
                                        s.status = format!(
                                            "{} {}{} добавлен на схему — перетащите его мышью и подключите выводы",
                                            name, label, extra
                                        );
                                    }
                                }
                            }
                        }
                    });
            });
    }

    // -----------------------------------------------------------------------
    // Правая панель: свойства + отладчик
    // -----------------------------------------------------------------------

    pub(super) fn right_panel(&mut self, ctx: &Context, actions: &mut Vec<Action>) {
        egui::SidePanel::right("right_panel")
            .resizable(true)
            .default_width(482.0)
            .min_width(404.0)
            .max_width(660.0)
            .frame(
                Frame::none()
                    .fill(c_panel_bg())
                    .inner_margin(Margin::symmetric(8.0, 6.0))
                    .stroke(Stroke::new(1.0, c_border())),
            )
            .show(ctx, |ui| {
                egui::TopBottomPanel::top("props_panel")
                    .resizable(true)
                    .default_height(268.0)
                    .min_height(96.0)
                    .max_height(640.0)
                    .frame(Frame::none().fill(c_panel_bg()).inner_margin(Margin::same(0.0)))
                    .show_inside(ui, |ui| {
                        ScrollArea::vertical()
                            .id_salt("props_scroll")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                // Паддинг справа: значения свойств не прилипают к краю панели
                                // и не перекрываются всплывающей полосой прокрутки.
                                let w = (ui.available_width() - 16.0).max(60.0);
                                ui.set_width(w);
                                if let Some(s) = self.sessions.get_mut(self.active) {
                                    props::show(ui, s, actions);
                                }
                                ui.add_space(6.0);
                            });
                    });
                egui::CentralPanel::default()
                    .frame(Frame::none().fill(c_panel_bg()).inner_margin(Margin::same(0.0)))
                    .show_inside(ui, |ui| {
                        if let Some(s) = self.sessions.get_mut(self.active) {
                            debug::debug_panel(ui, s, &mut self.ui);
                        }
                    });
            });
    }

    // -----------------------------------------------------------------------
    // Центральная область: вкладки проектов, полотно схемы, нижние вкладки
    // -----------------------------------------------------------------------

    fn tab_strip(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let mut switch_to: Option<usize> = None;
        let active = self.active;
        let n = self.sessions.len();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            for i in 0..n {
                let (title, dirty) = {
                    let s = &self.sessions[i];
                    (s.title.clone(), s.is_dirty())
                };
                let shown = format!("{}{}", title, if dirty { " *" } else { "" });
                let shown = truncate_chars(&shown, 26);
                let font = if i == active {
                    bold_font(12.8)
                } else {
                    FontId::proportional(12.8)
                };
                let color = if i == active { c_text() } else { c_text_dim() };
                let text_w = ui.fonts(|f| {
                    f.layout_no_wrap(shown.clone(), font.clone(), color).size().x
                });
                let w = (text_w + 14.0 + 26.0).clamp(96.0, 248.0);
                let (rect, resp) = ui.allocate_exact_size(vec2(w, 27.0), Sense::click());
                let hovered = resp.hovered();
                let close_rect = Rect::from_center_size(
                    pos2(rect.right() - 14.0, rect.center().y),
                    vec2(18.0, 18.0),
                );
                let on_close = resp
                    .hover_pos()
                    .map_or(false, |p| close_rect.contains(p));
                {
                    let p = ui.painter();
                    let r = Rounding {
                        nw: 6.0,
                        ne: 6.0,
                        sw: 0.0,
                        se: 0.0,
                    };
                    if i == active {
                        p.rect(rect, r, c_card(), Stroke::new(1.0, c_border_strong()));
                        p.line_segment(
                            [
                                pos2(rect.left() + 1.0, rect.bottom()),
                                pos2(rect.right() - 1.0, rect.bottom()),
                            ],
                            Stroke::new(2.5, c_accent()),
                        );
                    } else if hovered {
                        p.rect(rect, r, c_control_hover(), Stroke::new(1.0, c_border()));
                    }
                    p.text(
                        pos2(rect.left() + 9.0, rect.center().y),
                        Align2::LEFT_CENTER,
                        &shown,
                        font,
                        color,
                    );
                    if on_close {
                        p.circle_filled(close_rect.center(), 8.5, c_control_pressed());
                    }
                    let xc = if on_close { c_text() } else { c_text_faint() };
                    let c = close_rect.center();
                    let k = 3.5;
                    p.line_segment(
                        [pos2(c.x - k, c.y - k), pos2(c.x + k, c.y + k)],
                        Stroke::new(1.5, xc),
                    );
                    p.line_segment(
                        [pos2(c.x + k, c.y - k), pos2(c.x - k, c.y + k)],
                        Stroke::new(1.5, xc),
                    );
                }
                if resp.clicked() {
                    if let Some(pos) = resp.interact_pointer_pos() {
                        if close_rect.contains(pos) {
                            actions.push(Action::CloseTab(i));
                        } else {
                            switch_to = Some(i);
                        }
                    }
                }
                if resp.middle_clicked() {
                    actions.push(Action::CloseTab(i));
                }
                if hovered {
                    ui.ctx().set_cursor_icon(if on_close && resp.clicked() {
                        CursorIcon::PointingHand
                    } else if on_close {
                        CursorIcon::PointingHand
                    } else {
                        CursorIcon::Default
                    });
                }
                let _ = resp.on_hover_text(title);
            }
            let (rect, resp) = ui.allocate_exact_size(vec2(27.0, 27.0), Sense::click());
            {
                let p = ui.painter();
                let c = rect.center();
                if resp.hovered() {
                    p.rect(
                        rect,
                        Rounding::same(5.0),
                        c_control_hover(),
                        Stroke::new(1.0, c_border()),
                    );
                }
                let col = if resp.hovered() { c_accent() } else { c_text_dim() };
                p.line_segment(
                    [pos2(c.x - 5.0, c.y), pos2(c.x + 5.0, c.y)],
                    Stroke::new(1.8, col),
                );
                p.line_segment(
                    [pos2(c.x, c.y - 5.0), pos2(c.x, c.y + 5.0)],
                    Stroke::new(1.8, col),
                );
            }
            if resp.clicked() {
                actions.push(Action::NewProject);
            }
            let _ = resp.on_hover_text("Новый проект (Ctrl+N)");
        });
        if let Some(i) = switch_to {
            if i != self.active && i < self.sessions.len() {
                self.active = i;
                self.clear_ui_state();
            }
        }
    }

    pub(super) fn central_panel(&mut self, ctx: &Context, actions: &mut Vec<Action>) {
        egui::CentralPanel::default()
            .frame(Frame::none().fill(c_canvas_bg()))
            .show(ctx, |ui| {
                egui::TopBottomPanel::top("tab_strip")
                    .exact_height(35.0)
                    .frame(
                        Frame::none()
                            .fill(c_panel_bg())
                            .inner_margin(Margin::symmetric(6.0, 4.0)),
                    )
                    .show_inside(ui, |ui| {
                        self.tab_strip(ui, actions);
                    });

                if self.sessions.is_empty() {
                    return;
                }
                egui::TopBottomPanel::bottom("bottom_tabs")
                    .resizable(true)
                    .default_height(198.0)
                    .min_height(84.0)
                    .max_height(470.0)
                    .frame(
                        Frame::none()
                            .fill(c_card())
                            .inner_margin(Margin::symmetric(8.0, 6.0))
                            .stroke(Stroke::new(1.0, c_border())),
                    )
                    .show_inside(ui, |ui| {
                        let ui_state = &mut self.ui;
                        if let Some(s) = self.sessions.get_mut(self.active) {
                            debug::bottom_panel(ui, s, ui_state);
                        }
                    });
                egui::CentralPanel::default()
                    .frame(Frame::none().fill(c_canvas_bg()))
                    .show_inside(ui, |ui| {
                        if let Some(s) = self.sessions.get_mut(self.active) {
                            let status = canvas::show(
                                ui,
                                &mut s.sch,
                                &mut s.sim,
                                &mut s.canvas,
                                &mut s.sel_comp,
                                &mut s.sel_wire,
                                &mut s.sel_junction,
                            );
                            if let Some(st) = status {
                                s.status = st;
                            }
                        }
                    });
            });
    }
}
