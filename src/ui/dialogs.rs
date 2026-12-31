//! Диалоговые окна: подтверждения, сообщения, справка, «О программе» и конструктор модулей.

use super::theme::*;
use crate::schematic::{CustomDef, CustomKind};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, Context, Frame, Key, Layout, Margin, Rect, RichText,
    Rounding, ScrollArea, Stroke, TextEdit, Ui,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ConfirmChoice {
    Primary,
    Secondary,
    Cancel,
    None,
}

fn modal_window<'a>(_ctx: &'a Context, title: &str, open: &'a mut bool) -> egui::Window<'a> {
    egui::Window::new(title)
        .id(egui::Id::new(("atsim_modal", title)))
        .open(open)
        .collapsible(false)
        .resizable(false)
        .order(egui::Order::Middle)
        .anchor(Align2::CENTER_CENTER, [0.0, -10.0])
        .title_bar(true)
}

/// Затемняющая подложка-«модалка»: перехватывает все клики и прокрутку мыши,
/// чтобы они не доходили до интерфейса под диалоговым окном.
fn modal_backdrop(ctx: &Context) {
    let screen = ctx.screen_rect();
    egui::Area::new(egui::Id::new("atsim_modal_backdrop"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(screen.size(), egui::Sense::click_and_drag());
            ui.painter().rect_filled(rect, 0.0, Color32::from_black_alpha(if is_dark() { 110 } else { 46 }));
        });
}

/// Показать модальное окно поверх подложки и поднять его слой на самый верх.
pub(crate) fn show_modal<R>(
    ctx: &Context,
    title: &str,
    open: &mut bool,
    add_contents: impl FnOnce(&mut Ui) -> R,
) {
    modal_backdrop(ctx);
    if let Some(resp) = modal_window(ctx, title, open).show(ctx, add_contents) {
        ctx.move_to_top(resp.response.layer_id);
    }
}

/// Модальное подтверждение с одной-тремя кнопками.
pub fn confirm(
    ctx: &Context,
    title: &str,
    text: &str,
    primary: &str,
    primary_danger: bool,
    secondary: Option<&str>,
) -> ConfirmChoice {
    let mut open = true;
    let mut closed = false;
    let mut choice = ConfirmChoice::None;
    show_modal(ctx, title, &mut open, |ui| {
        ui.set_width(430.0);
        ui.add_space(4.0);
        ui.label(RichText::new(text).size(13.0).color(c_text()));
        ui.add_space(14.0);
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 32.0), Layout::right_to_left(Align::Center), |ui| {
            if ui.add(egui::Button::new("Отмена").min_size(vec2(86.0, 28.0))).clicked() {
                choice = ConfirmChoice::Cancel;
                closed = true;
            }
            if let Some(sec) = secondary {
                if ui
                    .add(
                        egui::Button::new(RichText::new(sec).color(c_danger()))
                            .fill(c_danger_btn_bg())
                            .stroke(Stroke::new(1.0, c_danger_btn_border()))
                            .min_size(vec2(120.0, 28.0)),
                    )
                    .clicked()
                {
                    choice = ConfirmChoice::Secondary;
                }
            }
            let r = if primary_danger {
                danger_button(ui, primary)
            } else {
                accent_button(ui, primary)
            };
            if r.clicked() {
                choice = ConfirmChoice::Primary;
            }
        });
    });
    if !open || closed {
        return ConfirmChoice::Cancel;
    }
    if ctx.input(|i| i.key_pressed(Key::Escape)) && choice == ConfirmChoice::None {
        return ConfirmChoice::Cancel;
    }
    choice
}

/// Информационное окно с кнопкой «Понятно». Возвращает true, когда закрыто.
pub fn message(ctx: &Context, title: &str, text: &str) -> bool {
    let mut open = true;
    let mut closed = false;
    show_modal(ctx, title, &mut open, |ui| {
        ui.set_width(430.0);
        ui.add_space(4.0);
        ui.label(RichText::new(text).size(13.0).color(c_text()));
        ui.add_space(14.0);
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 32.0), Layout::right_to_left(Align::Center), |ui| {
            if accent_button(ui, "Понятно").clicked() {
                closed = true;
            }
        });
    });
    if ctx.input(|i| i.key_pressed(Key::Escape) || i.key_pressed(Key::Enter)) {
        closed = true;
    }
    !open || closed
}

/// Цвет провода ISP для сигнала (одинаково читается в светлой и тёмной темах).
fn isp_color(signal: &str) -> Color32 {
    match signal {
        "MOSI" => Color32::from_rgb(230, 126, 34),
        "MISO" => Color32::from_rgb(39, 174, 96),
        "SCK" => Color32::from_rgb(48, 132, 214),
        "RESET" => Color32::from_rgb(203, 67, 53),
        "VCC" => Color32::from_rgb(142, 68, 173),
        _ => Color32::from_rgb(120, 128, 138), // GND
    }
}

/// Схема подключения программатора USBasp (10-контактный разъём ISP) к выводам
/// выбранного микроконтроллера: цветные провода, контакты программатора и номера
/// выводов корпуса DIP, распиновка разъёма и подсказки по питанию и скорости ISP.
pub(crate) fn usbasp_wiring(ui: &mut Ui, chip: crate::avr::Chip) {
    let wires = crate::flash::isp_wires(chip);
    let pin_count = crate::schematic::mcu_pin_names(chip).len();
    let width = ui.available_width().max(420.0);
    let row_h = 25.0;
    let pad = 9.0;
    let header_h = 22.0;
    let box_h = row_h * wires.len() as f32 + pad * 2.0;
    let (rect, _) = ui.allocate_exact_size(vec2(width, box_h + header_h), egui::Sense::hover());
    let left_w = 152.0;
    let gap = 108.0_f32.min((width * 0.26).max(70.0));
    let right_w = (width - left_w - gap).max(150.0);
    let top = rect.top() + header_h;
    let left_rect = Rect::from_min_size(pos2(rect.left(), top), vec2(left_w, box_h));
    let right_rect =
        Rect::from_min_size(pos2(rect.left() + left_w + gap, top), vec2(right_w, box_h));
    let p = ui.painter();
    for r in [left_rect, right_rect] {
        p.rect_filled(r, Rounding::same(8.0), c_code_bg());
        p.rect_stroke(r, Rounding::same(8.0), Stroke::new(1.0, c_border()));
    }
    p.text(
        pos2(left_rect.center().x, rect.top() + 5.0),
        Align2::CENTER_TOP,
        "USBasp · разъём ISP",
        bold_font(12.0),
        c_text(),
    );
    p.text(
        pos2(right_rect.center().x, rect.top() + 5.0),
        Align2::CENTER_TOP,
        format!("{} · корпус DIP-{}", chip.name(), pin_count),
        bold_font(12.0),
        c_text(),
    );
    for (i, w) in wires.iter().enumerate() {
        let cy = top + pad + row_h * (i as f32 + 0.5);
        let color = isp_color(w.signal);
        let left_text = format!("{}  {}", w.usbasp_pins, w.signal);
        p.text(
            pos2(left_rect.left() + 9.0, cy),
            Align2::LEFT_CENTER,
            left_text,
            mono_font(11.0),
            c_text(),
        );
        let right_text = if w.mcu_note.is_empty() {
            format!("{} (вывод {})", w.mcu_name, w.mcu_pin)
        } else if w.signal == "VCC" || w.signal == "GND" {
            format!("{} (вывод {}) + {}", w.mcu_name, w.mcu_pin, w.mcu_note)
        } else {
            format!("{} (вывод {}) — {}", w.mcu_name, w.mcu_pin, w.mcu_note)
        };
        p.text(
            pos2(right_rect.left() + 9.0, cy),
            Align2::LEFT_CENTER,
            right_text,
            mono_font(10.8),
            c_text(),
        );
        let x1 = left_rect.right();
        let x2 = right_rect.left();
        p.line_segment([pos2(x1, cy), pos2(x2, cy)], Stroke::new(2.0, color));
        p.circle_filled(pos2(x1, cy), 3.2, color);
        p.circle_filled(pos2(x2, cy), 3.2, color);
    }
    ui.add_space(4.0);
    ui.label(
        RichText::new(
            "Распиновка разъёма USBasp (2×5, ключ — у контакта 1): 1 MOSI · 2 VCC · 3 NC · 4 GND · 5 RESET · 6 GND · 7 SCK · 8 GND · 9 MISO · 10 GND. Ориентируйтесь на ключ разъёма и подписи на плате программатора.",
        )
        .size(11.3)
        .color(c_text_dim()),
    );
    for hint in crate::flash::isp_hints(chip) {
        ui.label(
            RichText::new(format!("• {}", hint))
                .size(11.5)
                .color(c_text_dim()),
        );
    }
}

fn help_section(ui: &mut Ui, title: &str, lines: &[&str]) {
    ui.label(RichText::new(title).font(bold_font(13.5)).color(c_text()));
    ui.add_space(2.0);
    for l in lines {
        ui.label(RichText::new(*l).size(12.3).color(c_text_dim()));
    }
    ui.add_space(9.0);
}

/// Окно справки «Горячие клавиши». Возвращает true, когда закрыто.
pub fn help(ctx: &Context) -> bool {
    let mut open = true;
    let mut closed = false;
    show_modal(ctx, "Справка — ATSim", &mut open, |ui| {
        ui.set_width(560.0);
        ScrollArea::vertical().max_height(520.0).show(ui, |ui| {
            help_section(
                ui,
                "Работа со схемой",
                &[
                    "• Модули и микроконтроллер добавляются двойным щелчком по карточке в библиотеке слева. Разделы библиотеки сгруппированы (микроконтроллеры, индикаторы, датчики и часы, устройства и ввод, пользовательские модули) и сворачиваются щелчком по заголовку группы.",
                    "• Перетаскивайте корпуса мышью; пустое место — панорама, колесо мыши — масштаб.",
                    "• Провод: щёлкните по первому выводу, затем по второму (или ведите протяжкой мыши от вывода к цели). Трасса предпросмотра следует за курсором; над пустым местом она пунктирная, щелчок там отменяет прокладку. В точке начала трасса не рисуется, а сама трасса никогда не совпадает с существующими проводами и не идёт по границе корпусов модулей — она обходит их с зазором, равным зазору между линиями трассировки. Esc — отмена.",
                    "• Провода можно перетаскивать: тяните сегмент провода в сторону (шаг сетки 10); в свойствах провода есть кнопка «Автоматическая трасса».",
                    "• Узлы — это стыки проводов: чтобы присоединить провод к другому проводу, при прокладке щёлкните по этому проводу — в месте стыка появится узел (жирная точка), провод разрежется и подключится к новой цепи. Если щёлкнуть по выводу, к которому уже подключён провод, новый провод автоматически стыкуется с существующим узлом, а не накладывается на него. Пересечение проводов без узла — не соединение. Узлы перетаскиваются мышью; щелчок по узлу начинает от него новый провод.",
                    "• Кнопки и клавиши работают только во время выполнения (F5): обычная кнопка нажата, пока зажата мышь, с фиксацией — переключается щелчком; клавиши TM1650 и матричной клавиатуры нажимаются и удерживаются мышью так же. На паузе кнопки, клавиши и клавиатуры можно выделять и перетаскивать, как остальные компоненты.",
                    "• 7-сегментный индикатор 4 разряда: выводы A–G, DP (точка) и DIG1–DIG4; общий катод или общий анод переключается в свойствах. Разряды динамические — МК включает их по очереди.",
                    "• TM1650 (SCL/SDA, байты MSB-first с ACK): 4-разрядный индикатор (8 сегментов, включая точку) и клавиатура 4×7, которая включается флажком в свойствах. Команда 0x48 — яркость/режим/включение, 0x68/0x6A/0x6C/0x6E — сегменты DIG1…DIG4, чтение клавиши командой 0x4F возвращает код 0x44 + 8·(KI−1) + (DIG−1).",
                    "• Матричная клавиатура: размер rows×cols (от 1×1 до 6×6) задаётся в свойствах; нажатая клавиша r.c (подписана «строка.столбец») замыкает вывод строки Rr и столбца Cc.",
                    "• Потенциометр вращается перетаскиванием по корпусу; температуру DS18B20 задают в свойствах справа.",
                    "• Цвет провода показывает уровень: красный — высокий, синий — низкий, жёлтый — подтяжка, серый — обрыв, малиновый — КЗ.",
                    "• DS1307 (часы реального времени, I2C 0x68): к ATmega8 по аппаратному TWI — SDA к PC4 (вывод 27), SCL к PC5 (вывод 28); либо к любым выводам МК для программного I2C. Время и дату можно задать в свойствах справа.",
                ],
            );
            help_section(
                ui,
                "Отладка прошивки",
                &[
                    "• F5 — запуск/пауза реального времени, F10 — один шаг, F8 — сброс МК.",
                    "• Точка останова: щелчок по кружку слева от команды в дизассемблере.",
                    "• Двойной щелчок по строке дизассемблера устанавливает PC на этот адрес (на паузе).",
                    "• Адреса PC и дизассемблера — байтовые, как в avr-objdump; в скобках показан номер слова.",
                    "• Вкладки внизу: консоль UART (ATmega8 и ATtiny2313), память (FLASH/ОЗУ/EEPROM/I/O), данные модулей.",
                    "• Скорость симуляции — от 0,25× до 8× от реального времени; тактовая частота — в свойствах МК или на панели.",
                ],
            );
            help_section(
                ui,
                "Прошивка и проекты",
                &[
                    "• Поддерживаются Intel HEX и «сырой» двоичный BIN (BIN преобразуется в HEX при загрузке).",
                    "• Прошивка реального МК: «Файл → Прошить в МК (USBasp)…» или кнопка «Прошить в МК…» на панели. Загруженная прошивка записывается через программатор USBasp с помощью avrdude (путь к avrdude.exe можно указать в окне; по умолчанию ищется в PATH, Arduino IDE и т. п.). Скорость ISP по умолчанию 125 кГц — она подходит для ATtiny13 на 1,2 МГц, ATtiny2313 на 1 МГц и для ATmega8; при ошибках связи задайте скорость медленнее (например, 10 мкс).",
                    "• Проект (.atsim.json) хранит схему, пользовательские модули, прошивку и тактовую частоту.",
                    "• Примеры скомпилированы avr-gcc: мигание LED, кнопка+реле (ATtiny13), UART и мигание (ATtiny2313), термометр и часы на DS1307 (ATmega8).",
                ],
            );
            ui.label(
                RichText::new("Подключение программатора USBasp (ISP)")
                    .font(bold_font(13.5))
                    .color(c_text()),
            );
            ui.add_space(2.0);
            ui.label(
                RichText::new("Выберите микроконтроллер — на схеме показаны контакты разъёма USBasp и соответствующие выводы МК в корпусе DIP.")
                    .size(12.3)
                    .color(c_text_dim()),
            );
            ui.add_space(4.0);
            let chip_id = egui::Id::new("help_usbasp_chip");
            let mut chip = ui
                .memory(|m| m.data.get_temp::<crate::avr::Chip>(chip_id))
                .unwrap_or(crate::avr::Chip::Attiny13);
            ui.horizontal(|ui| {
                for c in [
                    crate::avr::Chip::Attiny13,
                    crate::avr::Chip::Attiny2313,
                    crate::avr::Chip::Atmega8,
                ] {
                    if ui.selectable_label(chip == c, c.name()).clicked() {
                        chip = c;
                    }
                }
            });
            ui.memory_mut(|m| m.data.insert_temp(chip_id, chip));
            ui.add_space(4.0);
            usbasp_wiring(ui, chip);
            ui.add_space(9.0);
            help_section(
                ui,
                "Обновления",
                &[
                    "• ATSim проверяет новые сборки в GitHub Releases при каждом запуске (не чаще раза в 5 минут) и раз в час, пока приложение открыто, и предлагает установить обновление: установщик скачивается, проверяется по SHA-256 и запускается в тихом режиме, после чего ATSim перезапускается. Если проверка не удалась (нет сети), она повторится при следующем запуске или через час.",
                    "• «Справка → Проверить обновления…» — проверить обновления сейчас. Пункт «Проверять обновления автоматически» в меню «Справка» отключает автопроверку при запуске.",
                    "• Кнопка «Позже» откладывает предложенную версию: автоматически она больше не предлагается, но её можно установить вручную через «Проверить обновления…».",
                    "• Нумерация версий: 0.1.<номер сборки> — старшие цифры не меняются, третья цифра увеличивается с каждой сборкой.",
                ],
            );
            help_section(
                ui,
                "Горячие клавиши",
                &[
                    "Ctrl+N — новый проект · Ctrl+O — открыть · Ctrl+S — сохранить · Ctrl+Shift+S — сохранить как",
                    "Ctrl+L — загрузить прошивку · Ctrl+W — закрыть вкладку · Ctrl+0 — вписать схему в окно",
                    "Delete — удалить выбранный компонент, провод или узел · Esc — отмена прокладки провода / закрытие окна",
                    "F1 — справка · F5 — пуск/пауза · F10 — шаг · F8 — сброс",
                    "Ctrl+T — переключить светлую / тёмную тему",
                ],
            );
            ui.label(
                RichText::new("Модель периферии учебная: ШИМ-каналы таймеров не выводятся на выводы (только флаги и прерывания), АЦП мгновенный, USART без очереди задержек.")
                    .size(11.5)
                    .color(c_text_faint()),
            );
        });
        ui.add_space(8.0);
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 32.0), Layout::right_to_left(Align::Center), |ui| {
            if accent_button(ui, "Закрыть").clicked() {
                closed = true;
            }
        });
    });
    if ctx.input(|i| i.key_pressed(Key::Escape) || i.key_pressed(Key::F1)) {
        closed = true;
    }
    !open || closed
}

/// Результат диалога «О программе».
pub enum AboutOutcome {
    Open,
    Close,
    /// Пользователь нажал «Проверить обновления».
    CheckUpdates,
}

/// Окно «О программе».
pub fn about(ctx: &Context) -> AboutOutcome {
    let mut open = true;
    let mut closed = false;
    let mut check_updates = false;
    let version = crate::updater::VERSION;
    let repo_url = crate::updater::RELEASES_URL;
    show_modal(ctx, "О программе ATSim", &mut open, |ui| {
        ui.set_width(480.0);
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(46.0, 46.0), egui::Sense::hover());
            ui.painter().rect_filled(rect, Rounding::same(10.0), c_accent_fill());
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                "AVR",
                bold_font(15.0),
                c_on_accent(),
            );
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("ATSim").font(bold_font(20.0)).color(c_text()));
                    ui.label(
                        RichText::new(format!("версия {}", version))
                            .size(12.5)
                            .color(c_accent_dark()),
                    );
                });
                ui.label(RichText::new("Отладчик и симулятор схем для 8-битных AVR").size(12.5).color(c_text_dim()));
            });
        });
        ui.add_space(8.0);
        ui.label(
            RichText::new(
                "Rust + egui/eframe. Симулятор ядра ATtiny13, ATtiny2313 и ATmega8, электрическая модель цепей, виртуальные модули TM1637, TM1650, 7-сегментный индикатор, матричная клавиатура, DS18B20, DS1307, кнопки, светодиоды, реле, потенциометр, конструктор собственных модулей. Светлая и тёмная темы оформления.",
            )
            .size(12.5)
            .color(c_text()),
        );
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Репозиторий и релизы:").size(11.8).color(c_text_dim()));
            let resp = ui.add(
                egui::Button::new(
                    RichText::new("github.com/lexxkrt/ATSim")
                        .size(11.8)
                        .color(c_accent()),
                )
                .frame(false),
            );
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.on_hover_text("Открыть страницу релизов в браузере").clicked() {
                let _ = crate::updater::open_in_browser(repo_url);
            }
        });
        ui.add_space(6.0);
        Frame::none()
            .fill(c_code_bg())
            .rounding(Rounding::same(5.0))
            .inner_margin(Margin::same(8.0))
            .show(ui, |ui| {
                ui.label(
                    RichText::new("Шрифты: Segoe UI и Consolas (системные шрифты Windows). Иконки и элементы управления оформлены в стиле Windows 11. Номер сборки — третья цифра версии.")
                        .size(11.5)
                        .color(c_text_dim()),
                );
            });
        ui.add_space(12.0);
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 32.0), Layout::right_to_left(Align::Center), |ui| {
            if accent_button(ui, "Закрыть").clicked() {
                closed = true;
            }
            if ui
                .add(egui::Button::new("Проверить обновления").min_size(vec2(150.0, 28.0)))
                .clicked()
            {
                check_updates = true;
                closed = true;
            }
        });
    });
    if ctx.input(|i| i.key_pressed(Key::Escape) || i.key_pressed(Key::Enter)) {
        closed = true;
    }
    if !open || closed {
        if check_updates {
            AboutOutcome::CheckUpdates
        } else {
            AboutOutcome::Close
        }
    } else {
        AboutOutcome::Open
    }
}

// ---------------------------------------------------------------------------
// Конструктор пользовательских модулей
// ---------------------------------------------------------------------------

pub struct BuilderState {
    pub name: String,
    pub behavior: usize,
    pub color: [u8; 3],
    pub pins: u8,
    pub error: Option<String>,
}

impl Default for BuilderState {
    fn default() -> Self {
        BuilderState {
            name: String::new(),
            behavior: 0,
            color: [40, 180, 99],
            pins: 4,
            error: None,
        }
    }
}

pub enum BuilderOutcome {
    Open,
    Cancel,
    Create(CustomDef),
}

fn behavior_preview(behavior: usize, pins: u8) -> (&'static str, String) {
    match behavior {
        0 => ("Индикатор (светодиод)", "Выводы: A (анод), K (катод). Горит при высоком уровне на A и низком на K.".into()),
        1 => ("Кнопка", "Выводы: 1, 2. Контакты замыкаются, пока кнопка нажата мышью на схеме.".into()),
        2 => ("Реле", "Выводы: IN, GND (катушка), COM, NO, NC (переключающая группа).".into()),
        _ => (
            "Разъём-клеммник",
            format!(
                "Выводы: 1…{}. Пассивные клеммы: соединяют провода в общую цепь.",
                pins.clamp(2, 8)
            ),
        ),
    }
}

fn pin_list(behavior: usize, pins: u8) -> Vec<&'static str> {
    match behavior {
        0 => vec!["A", "K"],
        1 => vec!["1", "2"],
        2 => vec!["IN", "GND", "COM", "NO", "NC"],
        _ => match pins.clamp(2, 8) {
            2 => vec!["1", "2"],
            3 => vec!["1", "2", "3"],
            4 => vec!["1", "2", "3", "4"],
            5 => vec!["1", "2", "3", "4", "5"],
            6 => vec!["1", "2", "3", "4", "5", "6"],
            7 => vec!["1", "2", "3", "4", "5", "6", "7"],
            _ => vec!["1", "2", "3", "4", "5", "6", "7", "8"],
        },
    }
}

pub fn module_builder(ctx: &Context, st: &mut BuilderState, existing: &[String]) -> BuilderOutcome {
    let mut open = true;
    let mut outcome = BuilderOutcome::Open;
    show_modal(ctx, "Создание пользовательского модуля", &mut open, |ui| {
        ui.set_width(430.0);
        ui.add_space(2.0);
        ui.label(RichText::new("Название модуля").font(bold_font(12.0)).color(c_text_dim()));
        let name_edit = ui.add(
            TextEdit::singleline(&mut st.name)
                .desired_width(f32::INFINITY)
                .hint_text("например, «Сигнальная лампа» или «Клеммник XT»"),
        );
        if name_edit.changed() {
            st.error = None;
        }
        ui.add_space(6.0);
        ui.label(RichText::new("Поведение").font(bold_font(12.0)).color(c_text_dim()));
        let labels = [
            ("Индикатор", "Светодиод с выводами A и K"),
            ("Кнопка", "Замыкает контакты при нажатии"),
            ("Реле", "Катушка IN/GND и контакты COM/NO/NC"),
            ("Разъём", "Пассивный клеммник 2…8 выводов"),
        ];
        for (i, (t, d)) in labels.iter().enumerate() {
            ui.horizontal(|ui| {
                if ui.radio_value(&mut st.behavior, i, *t).clicked() {
                    st.error = None;
                }
                ui.label(RichText::new(*d).size(11.5).color(c_text_faint()));
            });
        }
        ui.add_space(4.0);
        match st.behavior {
            0 => {
                ui.label(RichText::new("Цвет свечения").font(bold_font(12.0)).color(c_text_dim()));
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for c in [
                        [220, 50, 47],
                        [40, 167, 69],
                        [245, 193, 7],
                        [35, 110, 230],
                        [255, 120, 20],
                        [150, 90, 220],
                    ] {
                        let (rect, resp) = ui.allocate_exact_size(vec2(28.0, 24.0), egui::Sense::click());
                        let col = Color32::from_rgb(c[0], c[1], c[2]);
                        ui.painter().rect(
                            rect,
                            Rounding::same(5.0),
                            col,
                            Stroke::new(1.0, Color32::from_rgb(0x8A, 0x8F, 0x94)),
                        );
                        if st.color == c {
                            ui.painter().rect_stroke(rect.expand(2.0), Rounding::same(6.0), Stroke::new(2.0, c_accent()));
                        }
                        if resp.clicked() {
                            st.color = c;
                        }
                    }
                    ui.color_edit_button_srgb(&mut st.color);
                });
            }
            3 => {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Количество выводов").font(bold_font(12.0)).color(c_text_dim()));
                    let mut p = st.pins as u32;
                    if ui.add(egui::DragValue::new(&mut p).range(2..=8)).changed() {
                        st.pins = p.clamp(2, 8) as u8;
                    }
                });
            }
            _ => {}
        }
        ui.add_space(6.0);
        let (bt, desc) = behavior_preview(st.behavior, st.pins);
        Frame::none()
            .fill(c_code_bg())
            .stroke(Stroke::new(1.0, c_border()))
            .rounding(Rounding::same(6.0))
            .inner_margin(Margin::same(9.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(format!("Предпросмотр: {}", bt)).font(bold_font(12.3)).color(c_text()));
                ui.label(RichText::new(desc).size(11.8).color(c_text_dim()));
                ui.add_space(3.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.label(RichText::new("Выводы:").size(11.3).color(c_text_faint()));
                    for p in pin_list(st.behavior, st.pins) {
                        pill(ui, p, c_accent_dark(), c_accent_soft());
                    }
                });
            });
        ui.add_space(4.0);
        ui.label(
            RichText::new("После создания экземпляр модуля появится на схеме в центре видимой области и добавится в библиотеку.")
                .size(11.3)
                .color(c_text_faint()),
        );
        if let Some(err) = &st.error {
            ui.add_space(4.0);
            Frame::none()
                .fill(c_danger_bg())
                .rounding(Rounding::same(5.0))
                .inner_margin(Margin::symmetric(8.0, 5.0))
                .show(ui, |ui| {
                    ui.label(RichText::new(format!("⚠ {}", err)).size(12.0).color(c_danger()));
                });
        }
        ui.add_space(10.0);
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 32.0), Layout::right_to_left(Align::Center), |ui| {
            let enter = ctx.input(|i| i.key_pressed(Key::Enter));
            if accent_button(ui, "Создать и разместить").clicked() || enter {
                let name = st.name.trim().to_string();
                if name.is_empty() {
                    st.error = Some("Введите название модуля".into());
                } else if name.chars().count() > 36 {
                    st.error = Some("Название слишком длинное (не более 36 символов)".into());
                } else if existing.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
                    st.error = Some(format!("Модуль с названием «{}» уже существует", name));
                } else {
                    let kind = match st.behavior {
                        0 => CustomKind::Indicator { color: st.color },
                        1 => CustomKind::Button,
                        2 => CustomKind::Relay,
                        _ => CustomKind::Connector {
                            pins: st.pins.clamp(2, 8),
                        },
                    };
                    outcome = BuilderOutcome::Create(CustomDef { name, kind });
                }
            }
            if ui.add(egui::Button::new("Отмена").min_size(vec2(86.0, 28.0))).clicked() {
                outcome = BuilderOutcome::Cancel;
            }
        });
    });
    if !open && matches!(outcome, BuilderOutcome::Open) {
        return BuilderOutcome::Cancel;
    }
    if ctx.input(|i| i.key_pressed(Key::Escape)) && matches!(outcome, BuilderOutcome::Open) {
        return BuilderOutcome::Cancel;
    }
    outcome
}
