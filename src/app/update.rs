//! Автоматическое обновление в приложении: фоновые потоки проверки и загрузки,
//! опрос результатов и диалоговое окно обновления.
//!
//! Проверка и загрузка выполняются в отдельных потоках, чтобы не подвешивать интерфейс;
//! результаты приходят через канал `mpsc` и обрабатываются в `poll_updates` каждый кадр.

use super::App;
use crate::ui::dialogs;
use crate::ui::theme::*;
use crate::updater::{self, UpdateInfo};
use eframe::egui::{
    self, vec2, Align, Context, Frame, Layout, Margin, RichText, Rounding, ScrollArea, Stroke,
    ViewportCommand,
};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Минимальный интервал между автоматическими проверками обновлений при запуске:
/// 5 минут (защита от частых перезапусков). Раньше проверка шла не чаще раза в сутки,
/// из-за чего сборка, выпущенная вскоре после предыдущей проверки, не предлагалась
/// автоматически до следующего дня.
pub(crate) const AUTO_CHECK_MIN_GAP: u64 = 5 * 60;
/// Период повторной автоматической проверки, пока приложение открыто: раз в час.
pub(crate) const AUTO_CHECK_PERIOD: u64 = 60 * 60;

pub(crate) fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Пора ли автоматически проверять обновления при запуске: с прошлой проверки прошло
/// не меньше `AUTO_CHECK_MIN_GAP`. Если время последней проверки в будущем (сбились
/// часы), проверяем — иначе обновления перестали бы предлагаться до «наступления» даты.
pub(crate) fn auto_check_due(now: u64, last_check: u64) -> bool {
    last_check > now || now - last_check >= AUTO_CHECK_MIN_GAP
}

/// Пора ли повторять автоматическую проверку, пока приложение открыто: раз в
/// `AUTO_CHECK_PERIOD`, если сейчас нет проверки, загрузки, готового установщика или
/// ошибки, требующей действия пользователя. Найденное, но отложенное обновление
/// (`Available`) перепроверяется — вдруг за это время вышла ещё более новая сборка.
pub(crate) fn periodic_check_due(now: u64, last_check: u64, phase: &UpdatePhase) -> bool {
    let pending = matches!(
        phase,
        UpdatePhase::Idle | UpdatePhase::UpToDate | UpdatePhase::Available(_)
    );
    pending && (last_check > now || now - last_check >= AUTO_CHECK_PERIOD)
}

/// Состояние обновления, отображаемое в диалоговом окне.
pub(crate) enum UpdatePhase {
    /// Ничего не происходит (диалог не открыт).
    Idle,
    /// Идёт запрос к GitHub Releases.
    Checking,
    /// Найдено обновление, предлагаем установить.
    Available(UpdateInfo),
    /// Идёт загрузка установщика.
    Downloading { info: UpdateInfo, done: u64, total: u64 },
    /// Установщик скачан и проверен, можно устанавливать.
    Ready { info: UpdateInfo, path: PathBuf },
    /// Установлена последняя версия.
    UpToDate,
    /// Ошибка проверки или загрузки (`info` — обновление для повтора загрузки).
    Error { message: String, info: Option<UpdateInfo> },
}

/// События фонового потока.
pub(crate) enum UpdateEvent {
    Checked(Result<Option<UpdateInfo>, String>),
    Progress { done: u64, total: u64 },
    Downloaded(Result<PathBuf, String>),
}

pub(crate) struct UpdateCtl {
    pub phase: UpdatePhase,
    /// Показывать ли диалоговое окно обновления.
    pub show_dialog: bool,
    /// Текущая проверка запущена вручную (показывать результат и ошибки в окне).
    pub manual: bool,
    /// Пользователь закрыл окно, пока шла ручная проверка: не открывать его снова,
    /// когда придёт ответ (результат останется в строке состояния).
    pub hide_result: bool,
    pub rx: Option<Receiver<UpdateEvent>>,
    pub cancel: Arc<AtomicBool>,
}

impl Default for UpdateCtl {
    fn default() -> Self {
        UpdateCtl {
            phase: UpdatePhase::Idle,
            show_dialog: false,
            manual: false,
            hide_result: false,
            rx: None,
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }
}

fn fmt_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} МБ", bytes as f64 / (1024.0 * 1024.0)).replace('.', ",")
    } else if bytes >= 1024 {
        format!("{:.0} КБ", bytes as f64 / 1024.0)
    } else {
        format!("{} Б", bytes)
    }
}

/// Кнопка-ссылка (без рамки, акцентным цветом).
fn link_button(ui: &mut egui::Ui, text: &str) -> bool {
    let resp = ui.add(
        egui::Button::new(RichText::new(text).size(12.3).color(c_accent())).frame(false),
    );
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}

impl App {
    /// При запуске: автоматическая проверка обновлений, если она включена и с прошлой
    /// проверки прошло не меньше `AUTO_CHECK_MIN_GAP` (5 минут).
    pub(crate) fn maybe_auto_check(&mut self) {
        if !self.settings.auto_update {
            return;
        }
        if auto_check_due(unix_now(), self.settings.last_update_check) {
            self.start_update_check(false);
        }
    }

    /// Пока приложение открыто: раз в `AUTO_CHECK_PERIOD` (час) проверять обновления
    /// заново, чтобы не пропустить сборку, выпущенную после запуска.
    pub(crate) fn maybe_periodic_check(&mut self, ctx: &Context) {
        if !self.settings.auto_update {
            return;
        }
        let now = unix_now();
        if periodic_check_due(now, self.settings.last_update_check, &self.update.phase) {
            self.start_update_check(false);
        } else if matches!(
            self.update.phase,
            UpdatePhase::Idle | UpdatePhase::UpToDate | UpdatePhase::Available(_)
        ) {
            // Разбудить интерфейс к моменту следующей проверки (не реже раза в 5 минут).
            let elapsed = if self.settings.last_update_check > now {
                0
            } else {
                now - self.settings.last_update_check
            };
            let wait = AUTO_CHECK_PERIOD.saturating_sub(elapsed).clamp(1, 300);
            ctx.request_repaint_after(Duration::from_secs(wait));
        }
    }

    /// Запустить проверку обновлений в фоновом потоке.
    pub(crate) fn start_update_check(&mut self, manual: bool) {
        match &self.update.phase {
            UpdatePhase::Downloading { .. } | UpdatePhase::Ready { .. } => {
                if manual {
                    self.update.show_dialog = true;
                }
                return;
            }
            UpdatePhase::Checking => {
                if manual {
                    self.update.manual = true;
                    self.update.show_dialog = true;
                }
                return;
            }
            _ => {}
        }
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let res = updater::check_for_update();
            let _ = tx.send(UpdateEvent::Checked(res));
        });
        self.update.phase = UpdatePhase::Checking;
        self.update.rx = Some(rx);
        self.update.manual = manual;
        self.update.hide_result = false;
        self.settings.last_update_check = unix_now();
        self.settings.save();
        if manual {
            self.update.show_dialog = true;
        }
    }

    /// Запустить загрузку установщика обновления в фоновом потоке.
    pub(crate) fn start_update_download(&mut self, info: UpdateInfo) {
        let (tx, rx) = mpsc::channel();
        self.update.cancel.store(false, Ordering::SeqCst);
        let cancel = self.update.cancel.clone();
        let info_thread = info.clone();
        std::thread::spawn(move || {
            let tx_progress = tx.clone();
            let res = updater::download_update(&info_thread, &cancel, |done, total| {
                let _ = tx_progress.send(UpdateEvent::Progress { done, total });
            });
            let _ = tx.send(UpdateEvent::Downloaded(res));
        });
        self.update.phase = UpdatePhase::Downloading {
            total: info.asset_size,
            info,
            done: 0,
        };
        self.update.rx = Some(rx);
        self.update.manual = true;
        self.update.show_dialog = true;
    }

    /// Закрыть диалог обновления. `by_user` — закрытие кнопкой «Позже» или крестиком:
    /// текущая загрузка отменяется, а предложенная версия запоминается как отложенная,
    /// чтобы автоматическая проверка не предлагала её снова.
    fn close_update_dialog(&mut self, by_user: bool) {
        if by_user {
            match &self.update.phase {
                UpdatePhase::Checking => {
                    self.update.hide_result = true;
                }
                UpdatePhase::Downloading { .. } => {
                    self.update.cancel.store(true, Ordering::SeqCst);
                }
                UpdatePhase::Available(info) | UpdatePhase::Ready { info, .. } => {
                    self.settings.skipped_version = Some(info.version.clone());
                    self.settings.save();
                }
                _ => {}
            }
        }
        self.update.show_dialog = false;
    }

    /// Обработать события фоновых потоков (вызывается каждый кадр).
    pub(crate) fn poll_updates(&mut self, ctx: &Context) {
        let mut events: Vec<UpdateEvent> = Vec::new();
        if let Some(rx) = &self.update.rx {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }
        if events.is_empty() {
            if self.update.rx.is_some() {
                ctx.request_repaint_after(Duration::from_millis(80));
            }
            return;
        }
        let mut finished = false;
        let mut status_msg: Option<String> = None;
        for ev in events {
            match ev {
                UpdateEvent::Checked(res) => {
                    finished = true;
                    let manual = self.update.manual;
                    // Ручная проверка показывает результат, только если окно не закрыли.
                    let show = manual && !self.update.hide_result;
                    self.update.hide_result = false;
                    match res {
                        Ok(Some(info)) => {
                            let skipped = self.settings.skipped_version.as_deref()
                                == Some(info.version.as_str());
                            if show || (!manual && !skipped) {
                                self.update.show_dialog = true;
                            }
                            status_msg = Some(format!(
                                "Доступно обновление ATSim {} (установлена {}) — «Справка → Проверить обновления…»",
                                info.version,
                                updater::VERSION
                            ));
                            self.update.phase = UpdatePhase::Available(info);
                        }
                        Ok(None) => {
                            self.update.phase = UpdatePhase::UpToDate;
                            if show {
                                self.update.show_dialog = true;
                            } else {
                                status_msg = Some(format!(
                                    "Установлена последняя версия ATSim {}",
                                    updater::VERSION
                                ));
                            }
                        }
                        Err(e) => {
                            if show {
                                self.update.show_dialog = true;
                                self.update.phase = UpdatePhase::Error {
                                    message: e,
                                    info: None,
                                };
                            } else {
                                // Автоматическая проверка не должна мешать работе: ошибку
                                // (например, отсутствие сети) молча игнорируем.
                                self.update.phase = UpdatePhase::Idle;
                            }
                        }
                    }
                }
                UpdateEvent::Progress { done, total } => {
                    if let UpdatePhase::Downloading {
                        done: d,
                        total: t,
                        ..
                    } = &mut self.update.phase
                    {
                        *d = done;
                        if total > 0 {
                            *t = total;
                        }
                    }
                }
                UpdateEvent::Downloaded(res) => {
                    finished = true;
                    let old = std::mem::replace(&mut self.update.phase, UpdatePhase::Idle);
                    match (old, res) {
                        (UpdatePhase::Downloading { info, .. }, Ok(path)) => {
                            self.update.phase = UpdatePhase::Ready { info, path };
                        }
                        (UpdatePhase::Downloading { info, .. }, Err(e)) => {
                            if e == updater::CANCELLED {
                                self.update.phase = UpdatePhase::Available(info);
                            } else {
                                self.update.phase =
                                    UpdatePhase::Error { message: e, info: Some(info) };
                            }
                        }
                        (other, _) => {
                            self.update.phase = other;
                        }
                    }
                }
            }
        }
        if finished {
            self.update.rx = None;
        }
        if let Some(msg) = status_msg {
            if let Some(s) = self.sessions.get_mut(self.active) {
                s.status = msg;
            }
        }
        if self.update.rx.is_some() {
            ctx.request_repaint_after(Duration::from_millis(80));
        } else {
            // Последнее событие обработано: окно обновления (или сообщение о результате)
            // должно появиться сразу, не дожидаясь следующего ввода пользователя.
            ctx.request_repaint();
        }
    }

    /// Нарисовать модальное окно обновления. Возвращает true, пока окно открыто.
    pub(crate) fn update_dialog(&mut self, ctx: &Context) -> bool {
        if !self.update.show_dialog {
            return false;
        }
        enum Act {
            None,
            Close,
            Install,
            Cancel,
            RetryCheck,
            RetryDownload,
            InstallNow,
            OpenUrl(String),
        }
        let mut open = true;
        let mut act = Act::None;
        {
            let phase = &self.update.phase;
            dialogs::show_modal(ctx, "Обновление ATSim", &mut open, |ui| {
                ui.set_width(480.0);
                ui.add_space(4.0);
                match phase {
                    UpdatePhase::Idle | UpdatePhase::Checking => {
                        ui.horizontal(|ui| {
                            ui.add(egui::Spinner::new().size(18.0));
                            ui.add_space(4.0);
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new("Проверка обновлений…")
                                        .font(bold_font(14.5))
                                        .color(c_text()),
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "Запрос к GitHub Releases · установлена версия {}",
                                        updater::VERSION
                                    ))
                                    .size(12.0)
                                    .color(c_text_dim()),
                                );
                            });
                        });
                        ui.add_space(14.0);
                        ui.allocate_ui_with_layout(
                            vec2(ui.available_width(), 32.0),
                            Layout::right_to_left(Align::Center),
                            |ui| {
                                if ui
                                    .add(egui::Button::new("Закрыть").min_size(vec2(96.0, 28.0)))
                                    .clicked()
                                {
                                    act = Act::Close;
                                }
                            },
                        );
                    }
                    UpdatePhase::Available(info) => {
                        ui.label(
                            RichText::new(format!("Доступна новая версия ATSim {}", info.version))
                                .font(bold_font(15.5))
                                .color(c_text()),
                        );
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new(format!(
                                "Установлена версия {}. Новая сборка опубликована в GitHub Releases.",
                                updater::VERSION
                            ))
                            .size(12.5)
                            .color(c_text_dim()),
                        );
                        ui.add_space(8.0);
                        if !info.notes.trim().is_empty() {
                            Frame::none()
                                .fill(c_code_bg())
                                .stroke(Stroke::new(1.0, c_border()))
                                .rounding(Rounding::same(6.0))
                                .inner_margin(Margin::same(9.0))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.label(
                                        RichText::new("Что нового")
                                            .font(bold_font(11.8))
                                            .color(c_text_dim()),
                                    );
                                    ui.add_space(2.0);
                                    ScrollArea::vertical()
                                        .id_salt("update_notes")
                                        .max_height(170.0)
                                        .auto_shrink([false, true])
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.label(
                                                RichText::new(updater::clean_notes(info.notes.trim()))
                                                    .size(12.0)
                                                    .color(c_text()),
                                            );
                                        });
                                });
                            ui.add_space(6.0);
                        }
                        let installer_line = if info.asset_size > 0 {
                            format!(
                                "Установщик: {} · {}",
                                info.asset_name,
                                fmt_size(info.asset_size)
                            )
                        } else {
                            format!("Установщик: {}", info.asset_name)
                        };
                        ui.label(
                            RichText::new(installer_line)
                                .size(11.5)
                                .color(c_text_faint()),
                        );
                        ui.add_space(1.0);
                        if link_button(ui, "Открыть страницу релиза на GitHub") {
                            act = Act::OpenUrl(info.page_url.clone());
                        }
                        ui.add_space(8.0);
                        ui.allocate_ui_with_layout(
                            vec2(ui.available_width(), 32.0),
                            Layout::right_to_left(Align::Center),
                            |ui| {
                                if accent_button(ui, "Установить обновление").clicked() {
                                    act = Act::Install;
                                }
                                if ui
                                    .add(egui::Button::new("Позже").min_size(vec2(84.0, 28.0)))
                                    .clicked()
                                {
                                    act = Act::Close;
                                }
                            },
                        );
                    }
                    UpdatePhase::Downloading { info, done, total } => {
                        ui.label(
                            RichText::new(format!("Загрузка обновления ATSim {}…", info.version))
                                .font(bold_font(15.5))
                                .color(c_text()),
                        );
                        ui.add_space(8.0);
                        // Размер установщика известен не всегда (резервная проверка без API):
                        // тогда показываем бегущий индикатор и объём уже скачанного.
                        let known_total = *total > 0;
                        let frac = if known_total {
                            (*done as f32 / *total as f32).clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        let progress_text = if known_total {
                            format!(
                                "{}% · {} из {}",
                                (frac * 100.0).round() as u32,
                                fmt_size(*done),
                                fmt_size(*total)
                            )
                        } else {
                            format!("Загружено {}", fmt_size(*done))
                        };
                        ui.add(
                            egui::ProgressBar::new(frac)
                                .desired_width(ui.available_width())
                                .animate(!known_total)
                                .text(progress_text),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(format!(
                                "Файл: {}. После загрузки будет проверена контрольная сумма SHA-256.",
                                info.asset_name
                            ))
                            .size(11.5)
                            .color(c_text_faint()),
                        );
                        ui.add_space(10.0);
                        ui.allocate_ui_with_layout(
                            vec2(ui.available_width(), 32.0),
                            Layout::right_to_left(Align::Center),
                            |ui| {
                                if ui
                                    .add(egui::Button::new("Отмена").min_size(vec2(96.0, 28.0)))
                                    .clicked()
                                {
                                    act = Act::Cancel;
                                }
                            },
                        );
                    }
                    UpdatePhase::Ready { info, path } => {
                        ui.label(
                            RichText::new(format!(
                                "Обновление ATSim {} готово к установке",
                                info.version
                            ))
                            .font(bold_font(15.5))
                            .color(c_text()),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(
                                "Установщик загружен и проверен. ATSim закроется, установит обновление в тихом режиме и запустится заново — это займёт несколько секунд.",
                            )
                            .size(12.5)
                            .color(c_text()),
                        );
                        ui.add_space(6.0);
                        Frame::none()
                            .fill(c_code_bg())
                            .rounding(Rounding::same(5.0))
                            .inner_margin(Margin::symmetric(8.0, 5.0))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(
                                    RichText::new(path.display().to_string())
                                        .size(11.0)
                                        .color(c_text_faint()),
                                );
                            });
                        ui.add_space(10.0);
                        ui.allocate_ui_with_layout(
                            vec2(ui.available_width(), 32.0),
                            Layout::right_to_left(Align::Center),
                            |ui| {
                                if accent_button(ui, "Перезапустить и установить").clicked() {
                                    act = Act::InstallNow;
                                }
                                if ui
                                    .add(egui::Button::new("Позже").min_size(vec2(84.0, 28.0)))
                                    .clicked()
                                {
                                    act = Act::Close;
                                }
                            },
                        );
                    }
                    UpdatePhase::UpToDate => {
                        ui.label(
                            RichText::new("Установлена последняя версия")
                                .font(bold_font(15.5))
                                .color(c_text()),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(format!(
                                "ATSim {} — обновлений на GitHub Releases нет.",
                                updater::VERSION
                            ))
                            .size(12.5)
                            .color(c_text()),
                        );
                        ui.add_space(14.0);
                        ui.allocate_ui_with_layout(
                            vec2(ui.available_width(), 32.0),
                            Layout::right_to_left(Align::Center),
                            |ui| {
                                if accent_button(ui, "Проверить снова").clicked() {
                                    act = Act::RetryCheck;
                                }
                                if ui
                                    .add(egui::Button::new("Закрыть").min_size(vec2(88.0, 28.0)))
                                    .clicked()
                                {
                                    act = Act::Close;
                                }
                            },
                        );
                    }
                    UpdatePhase::Error { message, info } => {
                        ui.label(
                            RichText::new("Не удалось выполнить обновление")
                                .font(bold_font(15.5))
                                .color(c_text()),
                        );
                        ui.add_space(6.0);
                        Frame::none()
                            .fill(c_danger_bg())
                            .rounding(Rounding::same(6.0))
                            .inner_margin(Margin::same(9.0))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(
                                    RichText::new(message.as_str()).size(12.3).color(c_danger()),
                                );
                            });
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(format!("Установлена версия ATSim {}.", updater::VERSION))
                                .size(11.5)
                                .color(c_text_faint()),
                        );
                        ui.add_space(10.0);
                        ui.allocate_ui_with_layout(
                            vec2(ui.available_width(), 32.0),
                            Layout::right_to_left(Align::Center),
                            |ui| {
                                if accent_button(ui, "Повторить").clicked() {
                                    act = if info.is_some() {
                                        Act::RetryDownload
                                    } else {
                                        Act::RetryCheck
                                    };
                                }
                                if ui
                                    .add(egui::Button::new("Закрыть").min_size(vec2(88.0, 28.0)))
                                    .clicked()
                                {
                                    act = Act::Close;
                                }
                            },
                        );
                    }
                }
            });
        }
        // Закрытие окна крестиком — то же, что «Позже»/«Закрыть».
        if !open && matches!(act, Act::None) {
            act = Act::Close;
        }
        match act {
            Act::None => true,
            Act::Close => {
                self.close_update_dialog(true);
                false
            }
            Act::Install => {
                if let UpdatePhase::Available(info) = &self.update.phase {
                    let info = info.clone();
                    self.start_update_download(info);
                }
                true
            }
            Act::Cancel => {
                self.update.cancel.store(true, Ordering::SeqCst);
                true
            }
            Act::RetryCheck => {
                self.start_update_check(true);
                true
            }
            Act::RetryDownload => {
                if let UpdatePhase::Error {
                    info: Some(info), ..
                } = &self.update.phase
                {
                    let info = info.clone();
                    self.start_update_download(info);
                }
                true
            }
            Act::InstallNow => {
                if let UpdatePhase::Ready { info, path } = &self.update.phase {
                    let info = info.clone();
                    let path = path.clone();
                    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("atsim.exe"));
                    let dir_override = if updater::is_installed(&exe) {
                        None
                    } else {
                        exe.parent().map(|p| p.to_path_buf())
                    };
                    match updater::launch_installer(&path, &exe, dir_override.as_deref()) {
                        Ok(_) => {
                            // Установщик запустится после выхода приложения и перезапустит ATSim.
                            ctx.send_viewport_cmd(ViewportCommand::Close);
                        }
                        Err(e) => {
                            self.update.phase = UpdatePhase::Error {
                                message: e,
                                info: Some(info),
                            };
                        }
                    }
                }
                true
            }
            Act::OpenUrl(url) => {
                let _ = updater::open_in_browser(&url);
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_info() -> UpdateInfo {
        updater::info_from_tag("v0.1.9").unwrap()
    }

    #[test]
    fn auto_check_runs_on_every_launch_after_short_gap() {
        let now = 2_000_000_000u64;
        // Первый запуск (проверок ещё не было) и обычный запуск после проверки.
        assert!(auto_check_due(now, 0));
        assert!(!auto_check_due(now, now));
        assert!(!auto_check_due(now, now - (AUTO_CHECK_MIN_GAP - 1)));
        assert!(auto_check_due(now, now - AUTO_CHECK_MIN_GAP));
        // Сценарий из жизни: проверка при установке 0.1.4 (сказала «последняя версия»),
        // через 28 минут вышла 0.1.5 — при следующем запуске проверка должна пройти,
        // а не ждать сутки.
        assert!(auto_check_due(now, now - 28 * 60));
        assert!(auto_check_due(now, now - 24 * 60 * 60));
        // Часы сбились назад (отметка о проверке «из будущего») — не блокируем проверки.
        assert!(auto_check_due(now, now + 3600));
    }

    #[test]
    fn periodic_check_runs_hourly_only_without_pending_action() {
        let now = 2_000_000_000u64;
        let i = sample_info();
        let hour_ago = now - AUTO_CHECK_PERIOD;
        // Спокойные состояния: раз в час (и сразу, если отметка из будущего).
        assert!(periodic_check_due(now, hour_ago, &UpdatePhase::Idle));
        assert!(periodic_check_due(now, hour_ago, &UpdatePhase::UpToDate));
        assert!(periodic_check_due(now, hour_ago, &UpdatePhase::Available(i.clone())));
        assert!(periodic_check_due(now, now + 120, &UpdatePhase::UpToDate));
        // Час ещё не прошёл — рано.
        assert!(!periodic_check_due(now, hour_ago + 1, &UpdatePhase::Idle));
        assert!(!periodic_check_due(now, now, &UpdatePhase::UpToDate));
        // Идёт проверка, загрузка, установщик готов или ошибка — не вмешиваемся,
        // даже если прошло много времени.
        let long_ago = now - 24 * 60 * 60;
        assert!(!periodic_check_due(now, long_ago, &UpdatePhase::Checking));
        assert!(!periodic_check_due(
            now,
            long_ago,
            &UpdatePhase::Downloading {
                info: i.clone(),
                done: 10,
                total: 100
            }
        ));
        assert!(!periodic_check_due(
            now,
            long_ago,
            &UpdatePhase::Ready {
                info: i.clone(),
                path: PathBuf::from("setup.exe")
            }
        ));
        assert!(!periodic_check_due(
            now,
            long_ago,
            &UpdatePhase::Error {
                message: "нет сети".into(),
                info: None
            }
        ));
    }
}
