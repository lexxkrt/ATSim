//! Команда «Прошить в МК (USBasp)»: диалоговое окно, фоновый запуск avrdude
//! и разбор его вывода.
//!
//! Процесс avrdude запускается в отдельном потоке; stdout и stderr читаются
//! отдельными потоками-читателями и через канал `mpsc` попадают в интерфейс
//! (строки журнала и текущая строка прогресса). Кнопка «Остановить» (и закрытие
//! окна во время прошивки) завершает процесс.

use super::App;
use crate::avr::Chip;
use crate::flash::{self, OutChunk};
use crate::settings::Settings;
use crate::ui::dialogs;
use crate::ui::theme::*;
use crate::updater;
use eframe::egui::{
    self, vec2, Align, Context, Frame, Layout, Margin, RichText, Rounding, ScrollArea, Stroke,
};
use std::io::Read;
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Сколько строк журнала хранить (старые вытесняются).
const MAX_LOG_LINES: usize = 400;

pub(crate) enum FlashStatus {
    /// Диалог открыт, прошивка ещё не запускалась.
    Idle,
    /// Идёт запись (или проверка) — процесс avrdude запущен.
    Running,
    /// avrdude завершился успешно.
    Success,
    /// Прошивка остановлена пользователем.
    Cancelled,
    /// Ошибка запуска или ненулевой код возврата avrdude.
    Failed(String),
}

/// События фонового потока прошивки.
pub enum FlashEvent {
    Chunk(OutChunk),
    Done(Result<(), String>),
}

/// Состояние диалога прошивки через USBasp.
pub struct FlashState {
    /// Путь к avrdude.exe (поле ввода; пусто — не найден).
    pub avrdude: String,
    /// Проверять записанное (`-U flash:v:...`).
    pub verify: bool,
    /// Скорость ISP для `-B` (текст поля ввода).
    pub sck: String,
    /// Строки журнала (вывод avrdude).
    pub log: Vec<String>,
    /// Текущая строка прогресса (перерисовывается через `\r`).
    pub progress: Option<String>,
    pub status: FlashStatus,
    /// Подсказка при ошибке (по выводу avrdude).
    pub hint: Option<String>,
    rx: Option<Receiver<FlashEvent>>,
    child: Arc<Mutex<Option<Child>>>,
    cancel: Arc<AtomicBool>,
}

impl FlashState {
    pub(crate) fn new(settings: &Settings) -> Self {
        let avrdude = match &settings.flash_avrdude {
            Some(p) if !p.trim().is_empty() => p.clone(),
            _ => flash::find_avrdude(None)
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
        };
        FlashState {
            avrdude,
            verify: settings.flash_verify,
            sck: settings.flash_sck.clone().unwrap_or_default(),
            log: Vec::new(),
            progress: None,
            status: FlashStatus::Idle,
            hint: None,
            rx: None,
            child: Arc::new(Mutex::new(None)),
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }

    fn running(&self) -> bool {
        matches!(self.status, FlashStatus::Running)
    }

    fn push_log(&mut self, line: String) {
        self.log.push(line);
        if self.log.len() > MAX_LOG_LINES {
            let extra = self.log.len() - MAX_LOG_LINES;
            self.log.drain(..extra);
        }
    }

    /// Остановить avrdude (процесс завершится, поток пришлёт `Done`).
    fn stop(&mut self) {
        self.cancel.store(true, Ordering::SeqCst);
        if let Ok(mut guard) = self.child.lock() {
            if let Some(ch) = guard.as_mut() {
                let _ = ch.kill();
            }
        }
    }
}

impl Drop for FlashState {
    fn drop(&mut self) {
        // При закрытии приложения во время прошивки не оставляем avrdude висеть.
        self.cancel.store(true, Ordering::SeqCst);
        if let Ok(mut guard) = self.child.lock() {
            if let Some(mut ch) = guard.take() {
                let _ = ch.kill();
                let _ = ch.wait();
            }
        }
    }
}

enum Act {
    None,
    Start,
    Stop,
    Browse,
    OpenUrl,
    Close,
}

fn primary_button(ui: &mut egui::Ui, text: &str, enabled: bool) -> egui::Response {
    let fill = if enabled { c_accent_fill() } else { c_control_disabled_bg() };
    let fg = if enabled { c_on_accent() } else { c_control_disabled_fg() };
    let btn = egui::Button::new(RichText::new(text).size(13.0).color(fg).font(bold_font(13.0)))
        .fill(fill)
        .stroke(Stroke::NONE)
        .rounding(Rounding::same(5.0))
        .min_size(vec2(132.0, 28.0));
    ui.add_enabled(enabled, btn)
}

fn link_button(ui: &mut egui::Ui, text: &str) -> bool {
    let resp = ui.add(egui::Button::new(RichText::new(text).size(12.0).color(c_accent())).frame(false));
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}

fn spawn_reader<R: Read + Send + 'static>(mut r: R, tx: Sender<FlashEvent>) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut splitter = flash::OutputSplitter::new();
        let mut buf = [0u8; 4096];
        loop {
            match r.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    for c in splitter.feed(&buf[..n]) {
                        let _ = tx.send(FlashEvent::Chunk(c));
                    }
                }
                Err(_) => break,
            }
        }
        if let Some(c) = splitter.flush() {
            let _ = tx.send(FlashEvent::Chunk(c));
        }
    })
}

/// Запустить avrdude и дождаться его завершения, транслируя вывод в канал.
/// `Ok(())` — код возврата 0; `Err` — ошибка запуска, ненулевой код или остановка.
fn run_avrdude(
    exe: &Path,
    args: &[String],
    cwd: &Path,
    cancel: &AtomicBool,
    child_slot: &Arc<Mutex<Option<Child>>>,
    tx: Sender<FlashEvent>,
) -> Result<(), String> {
    let mut cmd = std::process::Command::new(exe);
    cmd.args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Не удалось запустить {}: {}", exe.display(), e))?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    if let Ok(mut guard) = child_slot.lock() {
        *guard = Some(child);
    }
    let mut handles = Vec::new();
    if let Some(o) = stdout {
        handles.push(spawn_reader(o, tx.clone()));
    }
    if let Some(e) = stderr {
        handles.push(spawn_reader(e, tx.clone()));
    }
    if cancel.load(Ordering::SeqCst) {
        if let Ok(mut guard) = child_slot.lock() {
            if let Some(ch) = guard.as_mut() {
                let _ = ch.kill();
            }
        }
    }
    for h in handles {
        let _ = h.join();
    }
    let status = {
        let mut guard = child_slot.lock().unwrap_or_else(|e| e.into_inner());
        match guard.take() {
            Some(mut c) => c.wait().map_err(|e| format!("Ошибка ожидания avrdude: {}", e))?,
            None => return Err("Процесс avrdude был остановлен".into()),
        }
    };
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "avrdude завершился с кодом {}",
            status.code().map(|c| c.to_string()).unwrap_or_else(|| "?".into())
        ))
    }
}

impl App {
    /// Открыть диалог прошивки через USBasp (команда меню «Файл» / кнопка панели).
    pub(crate) fn open_flash_dialog(&mut self) {
        self.modal = super::Modal::Flash(FlashState::new(&self.settings));
    }

    fn save_flash_settings(&mut self, st: &FlashState) {
        let avr = st.avrdude.trim().to_string();
        self.settings.flash_avrdude = if avr.is_empty() { None } else { Some(avr) };
        self.settings.flash_verify = st.verify;
        let sck = st.sck.trim().to_string();
        self.settings.flash_sck = if sck.is_empty() { None } else { Some(sck) };
        self.settings.save();
    }

    fn start_flash(&mut self, st: &mut FlashState, chip: Option<Chip>, fw_hex: &str) {
        let Some(chip) = chip else {
            return;
        };
        let Some(exe) = flash::resolve_avrdude(&st.avrdude) else {
            return;
        };
        let Ok(sck) = flash::validate_sck(&st.sck) else {
            return;
        };
        let dir = flash::flash_dir();
        if let Err(e) = flash::materialize_hex(&dir, fw_hex) {
            st.status = FlashStatus::Failed(e.clone());
            st.hint = Some("Проверьте, что прошивка загружена («Прошивка…» или пример из меню «Примеры»).".into());
            st.push_log(format!("Ошибка: {}", e));
            return;
        }
        let args = flash::build_args_with_conf(&exe, flash::part_for_chip(chip), st.verify, &sck);
        self.save_flash_settings(st);
        st.log.clear();
        st.progress = None;
        st.hint = None;
        st.status = FlashStatus::Running;
        st.cancel.store(false, Ordering::SeqCst);
        st.push_log(format!(
            "Запуск: {}",
            flash::command_preview(&exe, &args)
        ));
        let (tx, rx) = mpsc::channel();
        st.rx = Some(rx);
        let cancel = st.cancel.clone();
        let child_slot = st.child.clone();
        let dir2 = dir.clone();
        std::thread::spawn(move || {
            let res = run_avrdude(&exe, &args, &dir2, &cancel, &child_slot, tx.clone());
            let _ = tx.send(FlashEvent::Done(res));
        });
    }

    /// Обработать события фонового потока прошивки. Возвращает true, если в этом
    /// кадре пришло событие (нужна немедленная перерисовка).
    fn poll_flash_events(&mut self, st: &mut FlashState) -> bool {
        let mut events: Vec<FlashEvent> = Vec::new();
        if let Some(rx) = &st.rx {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }
        if events.is_empty() {
            return false;
        }
        for ev in events {
            match ev {
                FlashEvent::Chunk(OutChunk::Line(line)) => {
                    st.progress = None;
                    st.push_log(line);
                }
                FlashEvent::Chunk(OutChunk::Progress(p)) => {
                    st.progress = Some(p);
                }
                FlashEvent::Done(res) => {
                    st.rx = None;
                    st.progress = None;
                    let cancelled = st.cancel.load(Ordering::SeqCst);
                    let (chip, fw_name) = match self.sessions.get(self.active) {
                        Some(s) => (s.sch.mcu_chip(), s.firmware_name.clone()),
                        None => (None, String::new()),
                    };
                    let chip_name = chip.map(|c| c.name()).unwrap_or("МК");
                    let fw_label = if fw_name.is_empty() {
                        "firmware.hex".to_string()
                    } else {
                        fw_name.clone()
                    };
                    let status_text = if cancelled {
                        st.status = FlashStatus::Cancelled;
                        st.hint = None;
                        st.push_log("Прошивка остановлена пользователем.".into());
                        format!("Прошивка «{}» остановлена", fw_label)
                    } else {
                        match res {
                            Ok(()) => {
                                st.status = FlashStatus::Success;
                                st.hint = None;
                                st.push_log(if st.verify {
                                    "Готово: прошивка записана и проверена.".into()
                                } else {
                                    "Готово: прошивка записана.".into()
                                });
                                format!(
                                    "Прошивка «{}» записана в {} через USBasp{}",
                                    fw_label,
                                    chip_name,
                                    if st.verify { " и проверена" } else { "" }
                                )
                            }
                            Err(e) => {
                                // Ошибки запуска процесса (avrdude не найден, нет доступа)
                                // уже понятны из текста; для вывода avrdude подбираем подсказку.
                                let own_error = e.starts_with("Не удалось запустить")
                                    || e.starts_with("Ошибка ожидания")
                                    || e.starts_with("Процесс avrdude");
                                let hint = if own_error {
                                    None
                                } else {
                                    Some(flash::explain_failure(&format!("{}\n{}", st.log.join("\n"), e)))
                                };
                                let status_text = match &hint {
                                    Some(h) => format!("Ошибка прошивки {} через USBasp: {}", chip_name, h),
                                    None => format!("Ошибка прошивки {} через USBasp: {}", chip_name, e),
                                };
                                st.hint = hint;
                                st.status = FlashStatus::Failed(e.clone());
                                st.push_log(format!("Ошибка: {}", e));
                                status_text
                            }
                        }
                    };
                    if let Some(s) = self.sessions.get_mut(self.active) {
                        s.status = status_text;
                    }
                }
            }
        }
        true
    }

    /// Нарисовать модальное окно прошивки через USBasp. Возвращает true, пока оно открыто.
    pub(crate) fn flash_dialog(&mut self, ctx: &Context, st: &mut FlashState) -> bool {
        let got_events = self.poll_flash_events(st);
        if st.rx.is_some() {
            ctx.request_repaint_after(Duration::from_millis(80));
        } else if got_events {
            // Последнее событие обработано — перерисовать окно сразу.
            ctx.request_repaint();
        }

        let (chip, fw_name, fw_hex) = match self.sessions.get(self.active) {
            Some(s) => (s.sch.mcu_chip(), s.firmware_name.clone(), s.firmware_hex.clone()),
            None => (None, String::new(), String::new()),
        };
        let fw_bytes = flash::hex_data_bytes(&fw_hex);
        let fw_loaded = !fw_hex.trim().is_empty();
        let fw_label = if fw_name.is_empty() {
            "firmware.hex".to_string()
        } else {
            fw_name.clone()
        };

        let mut open = true;
        let mut act = Act::None;
        {
            let running = st.running();
            dialogs::show_modal(ctx, "Прошивка МК через USBasp", &mut open, |ui| {
                ui.set_width(560.0);
                let mut ready = false;
                // Верхняя часть окна прокручивается (например, при раскрытой схеме подключения
                // USBasp), а кнопки «Прошить» / «Закрыть» всегда остаются внизу.
                ScrollArea::vertical()
                    .id_salt("flash_body")
                    .max_height(680.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add_space(2.0);
                ui.label(
                    RichText::new("Прошивка в реальный микроконтроллер")
                        .font(bold_font(15.5))
                        .color(c_text()),
                );
                ui.add_space(2.0);
                ui.label(
                    RichText::new(
                        "Загруженная прошивка записывается в микроконтроллер на плате через программатор USBasp с помощью avrdude.",
                    )
                    .size(12.3)
                    .color(c_text_dim()),
                );
                ui.add_space(8.0);

                // Сводка: МК, прошивка, программатор.
                Frame::none()
                    .fill(c_code_bg())
                    .stroke(Stroke::new(1.0, c_border()))
                    .rounding(Rounding::same(6.0))
                    .inner_margin(Margin::same(9.0))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        match chip {
                            Some(c) => {
                                ui.label(
                                    RichText::new(format!(
                                        "Микроконтроллер: {} (avrdude -p {})",
                                        c.name(),
                                        flash::part_for_chip(c)
                                    ))
                                    .size(12.3)
                                    .color(c_text()),
                                );
                            }
                            None => {
                                ui.label(
                                    RichText::new("Микроконтроллер: на схеме нет МК — добавьте ATtiny13, ATtiny2313 или ATmega8")
                                        .size(12.3)
                                        .color(c_warn()),
                                );
                            }
                        }
                        if fw_loaded {
                            ui.label(
                                RichText::new(format!("Прошивка: {} · {} байт", fw_label, fw_bytes))
                                    .size(12.3)
                                    .color(c_text()),
                            );
                        } else {
                            ui.label(
                                RichText::new("Прошивка не загружена — нажмите «Прошивка…» (Ctrl+L) или откройте пример из меню «Примеры».")
                                    .size(12.3)
                                    .color(c_warn()),
                            );
                        }
                        ui.label(
                            RichText::new("Программатор: USBasp (avrdude -c usbasp)")
                                .size(12.3)
                                .color(c_text()),
                        );
                    });
                ui.add_space(4.0);

                // Схема подключения программатора к выводам МК (свернута по умолчанию).
                if let Some(c) = chip {
                    egui::CollapsingHeader::new(
                        RichText::new("Схема подключения USBasp к МК (ISP)")
                            .size(12.3)
                            .color(c_text()),
                    )
                    .id_salt("flash_wiring")
                    .show(ui, |ui| {
                        ui.add_space(2.0);
                        dialogs::usbasp_wiring(ui, c);
                    });
                }
                ui.add_space(8.0);

                // Путь к avrdude.
                ui.label(RichText::new("Путь к avrdude.exe").size(12.0).color(c_text_dim()));
                ui.horizontal(|ui| {
                    let edit_w = (ui.available_width() - 96.0).max(120.0);
                    ui.add_enabled(
                        !running,
                        egui::TextEdit::singleline(&mut st.avrdude)
                            .desired_width(edit_w)
                            .hint_text("например, C:\\avr\\bin\\avrdude.exe"),
                    );
                    if ui
                        .add_enabled(!running, egui::Button::new("Обзор…").min_size(vec2(84.0, 26.0)))
                        .clicked()
                    {
                        act = Act::Browse;
                    }
                });
                let resolved = flash::resolve_avrdude(&st.avrdude);
                if resolved.is_none() {
                    ui.add_space(3.0);
                    Frame::none()
                        .fill(c_warn_bg())
                        .rounding(Rounding::same(6.0))
                        .inner_margin(Margin::same(8.0))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                RichText::new(
                                    "avrdude не найден. Укажите путь к avrdude.exe вручную или установите avrdude (входит в Arduino IDE, WinAVR, Microchip Studio).",
                                )
                                .size(12.0)
                                .color(c_warn()),
                            );
                            if link_button(ui, "Скачать avrdude…") {
                                act = Act::OpenUrl;
                            }
                        });
                }
                ui.add_space(6.0);

                // Скорость ISP и проверка после записи.
                let mut sck = st.sck.clone();
                let mut verify = st.verify;
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Скорость ISP (-B):").size(12.0).color(c_text_dim()));
                    ui.add_enabled(
                        !running,
                        egui::TextEdit::singleline(&mut sck)
                            .desired_width(92.0)
                            .hint_text("по умолчанию"),
                    )
                    .on_hover_text(
                        "Частота SCK для записи и проверки (например, 125kHz) или период в микросекундах (например, 10). Пусто — скорость avrdude по умолчанию.",
                    );
                    ui.add_enabled(!running, egui::Checkbox::new(&mut verify, RichText::new("Проверять после записи").size(12.3)));
                });
                if running {
                    // Пока идёт процесс, значения полей только для чтения.
                } else {
                    st.sck = sck;
                    st.verify = verify;
                }
                let sck_check = flash::validate_sck(&st.sck);
                match &sck_check {
                    Ok(_) => {
                        ui.label(
                            RichText::new("Для ATtiny13 (1,2 МГц) и ATtiny2313 (1 МГц) подходит 125kHz или медленнее; для ATmega8 на 8 МГц — тоже безопасно.")
                                .size(11.3)
                                .color(c_text_faint()),
                        );
                    }
                    Err(e) => {
                        ui.label(RichText::new(e.as_str()).size(11.8).color(c_danger()));
                    }
                }
                ui.add_space(6.0);

                // Команда, которая будет выполнена.
                let preview = match (&resolved, chip, &sck_check) {
                    (Some(exe), Some(c), Ok(sck)) => Some(flash::command_preview(
                        exe,
                        &flash::build_args_with_conf(exe, flash::part_for_chip(c), st.verify, sck),
                    )),
                    _ => None,
                };
                ui.label(RichText::new("Команда").size(12.0).color(c_text_dim()));
                Frame::none()
                    .fill(c_code_bg())
                    .stroke(Stroke::new(1.0, c_border()))
                    .rounding(Rounding::same(6.0))
                    .inner_margin(Margin::symmetric(8.0, 6.0))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        match &preview {
                            Some(cmd) => {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(cmd.as_str()).font(mono_font(11.3)).color(c_text()),
                                    )
                                    .wrap(),
                                );
                            }
                            None => {
                                ui.label(
                                    RichText::new("—")
                                        .font(mono_font(11.3))
                                        .color(c_text_faint()),
                                );
                            }
                        }
                    });
                ui.add_space(6.0);

                // Журнал выполнения.
                ui.label(RichText::new("Журнал").size(12.0).color(c_text_dim()));
                Frame::none()
                    .fill(c_code_bg())
                    .stroke(Stroke::new(1.0, c_border()))
                    .rounding(Rounding::same(6.0))
                    .inner_margin(Margin::same(8.0))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ScrollArea::vertical()
                            .id_salt("flash_log")
                            .max_height(160.0)
                            .min_scrolled_height(110.0)
                            .auto_shrink([false, false])
                            .stick_to_bottom(true)
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                if st.log.is_empty() && st.progress.is_none() {
                                    ui.label(
                                        RichText::new("Здесь появится вывод avrdude.")
                                            .size(11.8)
                                            .color(c_text_faint()),
                                    );
                                }
                                for line in &st.log {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(line.as_str()).font(mono_font(11.2)).color(c_text()),
                                        )
                                        .wrap(),
                                    );
                                }
                                if let Some(p) = &st.progress {
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(p.as_str())
                                                .font(mono_font(11.2))
                                                .color(c_accent_dark()),
                                        )
                                        .wrap(),
                                    );
                                }
                            });
                    });
                ui.add_space(6.0);

                // Статус и подсказка при ошибке.
                match &st.status {
                    FlashStatus::Idle => {
                        let msg = if preview.is_some() {
                            "Готово к прошивке.".to_string()
                        } else if chip.is_none() {
                            "Добавьте микроконтроллер на схему — его тип определяет параметр -p.".to_string()
                        } else if !fw_loaded {
                            "Загрузите прошивку, чтобы её можно было записать в МК.".to_string()
                        } else if resolved.is_none() {
                            "Укажите путь к avrdude.exe.".to_string()
                        } else {
                            "Исправьте скорость ISP.".to_string()
                        };
                        ui.label(RichText::new(msg).size(12.0).color(c_text_dim()));
                    }
                    FlashStatus::Running => {
                        ui.horizontal(|ui| {
                            ui.add(egui::Spinner::new().size(16.0));
                            ui.label(
                                RichText::new("Идёт прошивка… Не отключайте USBasp и питание микроконтроллера.")
                                    .size(12.3)
                                    .color(c_accent_dark()),
                            );
                        });
                    }
                    FlashStatus::Success => {
                        ui.label(
                            RichText::new("Прошивка завершена успешно.")
                                .font(bold_font(12.5))
                                .color(c_success()),
                        );
                    }
                    FlashStatus::Cancelled => {
                        ui.label(
                            RichText::new("Прошивка остановлена.")
                                .size(12.3)
                                .color(c_warn()),
                        );
                    }
                    FlashStatus::Failed(e) => {
                        ui.label(
                            RichText::new(format!("Ошибка: {}", e))
                                .font(bold_font(12.0))
                                .color(c_danger()),
                        );
                    }
                }
                if let Some(h) = &st.hint {
                    ui.add_space(3.0);
                    Frame::none()
                        .fill(c_danger_bg())
                        .rounding(Rounding::same(6.0))
                        .inner_margin(Margin::same(8.0))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.add(
                                egui::Label::new(RichText::new(h.as_str()).size(12.0).color(c_danger()))
                                    .wrap(),
                            );
                        });
                }
                ready = preview.is_some() && fw_loaded;
                    });
                ui.add_space(10.0);

                // Кнопки.
                ui.allocate_ui_with_layout(
                    vec2(ui.available_width(), 32.0),
                    Layout::right_to_left(Align::Center),
                    |ui| {
                        if running {
                            if danger_button(ui, "Остановить").clicked() {
                                act = Act::Stop;
                            }
                            if ui
                                .add(egui::Button::new("Закрыть").min_size(vec2(90.0, 28.0)))
                                .on_hover_text("Остановит прошивку и закроет окно")
                                .clicked()
                            {
                                act = Act::Close;
                            }
                        } else {
                            let label = if matches!(st.status, FlashStatus::Idle) {
                                "Прошить"
                            } else {
                                "Прошить ещё раз"
                            };
                            if primary_button(ui, label, ready).clicked() {
                                act = Act::Start;
                            }
                            if ui
                                .add(egui::Button::new("Закрыть").min_size(vec2(90.0, 28.0)))
                                .clicked()
                            {
                                act = Act::Close;
                            }
                        }
                    },
                );
            });
        }

        if !open && matches!(act, Act::None) {
            act = Act::Close;
        }
        match act {
            Act::None => {}
            Act::Close => {
                if st.running() {
                    st.stop();
                }
                self.save_flash_settings(st);
                return false;
            }
            Act::Stop => {
                st.stop();
                ctx.request_repaint();
            }
            Act::Browse => {
                if let Some(p) = rfd::FileDialog::new()
                    .set_title("Выберите avrdude.exe")
                    .add_filter("avrdude (avrdude.exe)", &["exe"])
                    .pick_file()
                {
                    st.avrdude = p.display().to_string();
                }
            }
            Act::OpenUrl => {
                let _ = updater::open_in_browser(flash::AVRDUDE_RELEASES_URL);
            }
            Act::Start => {
                self.start_flash(st, chip, &fw_hex);
            }
        }
        true
    }
}
