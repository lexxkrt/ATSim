//! Приложение ATSim: вкладки проектов, меню, панель инструментов, вкладки и модальные окна.

pub mod examples;
mod flash;
pub mod session;
mod shell;
mod update;

pub use session::Session;

use crate::settings::Settings;
use crate::sim::{RunStop, MAX_SPEED};
use crate::schematic::{CompKind, Project};
use crate::ui::debug::DebugUi;
use crate::ui::dialogs::{self, AboutOutcome, BuilderOutcome, BuilderState, ConfirmChoice};
use crate::ui::theme;
use eframe::egui::{self, Context, Key};
use std::path::PathBuf;
use update::UpdateCtl;

pub enum Action {
    NewProject,
    OpenProject,
    SaveProject,
    SaveProjectAs,
    CloseActive,
    CloseTab(usize),
    LoadFirmware,
    /// Прошить загруженную прошивку в реальный МК через USBasp (avrdude).
    FlashMcu,
    LoadExample(usize),
    DeleteSelected,
    FitView,
    NewModule,
    DeleteCustomDef(String),
    ClearUart,
    ShowHelp,
    ShowAbout,
    ShowMessage(String, String),
    ToggleTheme,
    SetTheme(bool),
    /// Проверить обновления на GitHub (меню «Справка» или окно «О программе»).
    CheckUpdates,
    /// Включить/выключить автоматическую проверку обновлений при запуске.
    SetAutoUpdate(bool),
    Quit,
}

pub(crate) enum Modal {
    None,
    ConfirmClose { idx: usize },
    ConfirmDeleteDef { name: String },
    Help,
    About,
    Update,
    Flash(flash::FlashState),
    Message { title: String, text: String },
    Builder(BuilderState),
}

pub struct App {
    pub(crate) sessions: Vec<Session>,
    pub(crate) active: usize,
    pub(crate) ui: DebugUi,
    pub(crate) modal: Modal,
    next_title_no: u32,
    /// Активна ли тёмная тема оформления.
    pub(crate) dark: bool,
    /// Открытые группы библиотеки: микроконтроллеры, индикаторы, датчики и часы,
    /// устройства и ввод, пользовательские модули.
    pub(crate) library_open: [bool; 5],
    /// Сохраняемые настройки (тема, автопроверка обновлений и т. д.).
    pub(crate) settings: Settings,
    /// Состояние автоматического обновления.
    pub(crate) update: UpdateCtl,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        // Тема и настройки запоминаются между запусками (файл настроек в %APPDATA%\ATSim).
        let settings = Settings::load();
        let dark = settings.dark;
        theme::set_dark(dark);
        theme::install(&cc.egui_ctx);
        // Стартуем с примера «Термометр» на паузе — схема и прошивка уже готовы.
        let first = examples::build_example(2);
        let mut app = App {
            sessions: vec![first],
            active: 0,
            ui: DebugUi::default(),
            modal: Modal::None,
            next_title_no: 1,
            dark,
            library_open: [true; 5],
            settings,
            update: UpdateCtl::default(),
        };
        // Автоматическая проверка обновлений при запуске (не чаще раза в сутки).
        app.maybe_auto_check();
        app
    }

    fn pump(&mut self, ctx: &Context) {
        let dt = ctx.input(|i| i.stable_dt).clamp(0.0, 0.1) as f64;
        let Some(s) = self.sessions.get_mut(self.active) else {
            return;
        };
        if !s.sim.running {
            return;
        }
        if !s.sim.cpu.has_program() {
            s.sim.running = false;
            return;
        }
        let hz = s.sim.clock_hz as f64;
        let budget = (dt * hz * s.sim.speed.clamp(0.05, MAX_SPEED) as f64) as u64;
        if budget == 0 {
            return;
        }
        let stop = s.run_budget(budget);
        if stop == RunStop::Breakpoint {
            s.sim.running = false;
            s.status = format!(
                "Остановка на точке останова: 0x{:04X} (слово 0x{:04X})",
                s.sim.cpu.pc * 2,
                s.sim.cpu.pc
            );
        }
    }

    pub(crate) fn start_run_inner(&mut self) {
        let Some(s) = self.sessions.get_mut(self.active) else {
            return;
        };
        if !s.sim.cpu.has_program() {
            s.status = "Сначала загрузите прошивку (HEX/BIN) или откройте пример из меню «Примеры»".into();
            return;
        }
        s.sim.running = true;
        s.status = "Выполнение… нажмите «Пауза» (F5), чтобы остановить".into();
    }

    pub(crate) fn pause_run_inner(&mut self) {
        let Some(s) = self.sessions.get_mut(self.active) else {
            return;
        };
        if s.sim.running {
            s.sim.running = false;
            s.status = format!(
                "Пауза: PC = 0x{:04X}, выполнено {} тактов",
                s.sim.cpu.pc * 2,
                theme::fmt_int(s.sim.cpu.cycles)
            );
        }
    }

    fn toggle_run(&mut self) {
        let running = self.sessions.get(self.active).map_or(false, |s| s.sim.running);
        if running {
            self.pause_run_inner();
        } else {
            self.start_run_inner();
        }
    }

    fn handle_shortcuts(&mut self, ctx: &Context, actions: &mut Vec<Action>) {
        let (ctrl, shift) = ctx.input(|i| (i.modifiers.ctrl, i.modifiers.shift));
        let typing = ctx.wants_keyboard_input();
        if ctrl {
            let (n, o, s, l, w, num0, t) = ctx.input(|i| {
                (
                    i.key_pressed(Key::N),
                    i.key_pressed(Key::O),
                    i.key_pressed(Key::S),
                    i.key_pressed(Key::L),
                    i.key_pressed(Key::W),
                    i.key_pressed(Key::Num0),
                    i.key_pressed(Key::T),
                )
            });
            if t {
                actions.push(Action::ToggleTheme);
            }
            if n {
                actions.push(Action::NewProject);
            }
            if o {
                actions.push(Action::OpenProject);
            }
            if s {
                if shift {
                    actions.push(Action::SaveProjectAs);
                } else {
                    actions.push(Action::SaveProject);
                }
            }
            if l {
                actions.push(Action::LoadFirmware);
            }
            if w {
                actions.push(Action::CloseActive);
            }
            if num0 {
                actions.push(Action::FitView);
            }
        }
        let (f1, f5, f8, f10, del, esc) = ctx.input(|i| {
            (
                i.key_pressed(Key::F1),
                i.key_pressed(Key::F5),
                i.key_pressed(Key::F8),
                i.key_pressed(Key::F10),
                i.key_pressed(Key::Delete),
                i.key_pressed(Key::Escape),
            )
        });
        if f1 {
            actions.push(Action::ShowHelp);
        }
        if f5 {
            self.toggle_run();
        }
        if !typing {
            if f8 {
                if let Some(s) = self.sessions.get_mut(self.active) {
                    s.reset_mcu();
                }
            }
            if f10 {
                if let Some(s) = self.sessions.get_mut(self.active) {
                    s.step_one();
                }
            }
            if del {
                actions.push(Action::DeleteSelected);
            }
            if esc {
                if let Some(s) = self.sessions.get_mut(self.active) {
                    if s.canvas.cancel_wire() {
                        s.status = "Прокладка провода отменена".into();
                    }
                }
            }
        }
    }

    fn handle_modal(&mut self, ctx: &Context, actions: &mut Vec<Action>) {
        let modal = std::mem::replace(&mut self.modal, Modal::None);
        match modal {
            Modal::None => {
                // Отложенное окно обновления (например, автоматическая проверка нашла
                // новую версию, пока был открыт другой диалог).
                if self.update.show_dialog {
                    self.modal = Modal::Update;
                }
            }
            Modal::Help => {
                if !dialogs::help(ctx) {
                    self.modal = Modal::Help;
                }
            }
            Modal::About => match dialogs::about(ctx) {
                AboutOutcome::Open => self.modal = Modal::About,
                AboutOutcome::Close => {}
                AboutOutcome::CheckUpdates => actions.push(Action::CheckUpdates),
            },
            Modal::Update => {
                if self.update_dialog(ctx) {
                    self.modal = Modal::Update;
                }
            }
            Modal::Flash(mut st) => {
                if self.flash_dialog(ctx, &mut st) {
                    self.modal = Modal::Flash(st);
                }
            }
            Modal::Message { title, text } => {
                if !dialogs::message(ctx, &title, &text) {
                    self.modal = Modal::Message { title, text };
                }
            }
            Modal::Builder(mut st) => {
                let existing: Vec<String> = self
                    .sessions
                    .get(self.active)
                    .map(|s| s.sch.custom_defs.iter().map(|d| d.name.clone()).collect())
                    .unwrap_or_default();
                match dialogs::module_builder(ctx, &mut st, &existing) {
                    BuilderOutcome::Open => {
                        self.modal = Modal::Builder(st);
                    }
                    BuilderOutcome::Cancel => {}
                    BuilderOutcome::Create(def) => {
                        let name = def.name.clone();
                        let beh = def.behavior_name().to_string();
                        if let Some(s) = self.sessions.get_mut(self.active) {
                            s.sch.custom_defs.push(def);
                            s.sch.touch();
                            let center = s.canvas.world_center();
                            let (id, _) =
                                s.add_component_smart(CompKind::Custom { def: name.clone() }, center);
                            let label = s
                                .sch
                                .comp(id)
                                .map(|c| c.label.clone())
                                .unwrap_or_default();
                            s.status = format!(
                                "Создан пользовательский модуль «{}» ({}) — экземпляр {} добавлен на схему",
                                name, beh, label
                            );
                        }
                    }
                }
            }
            Modal::ConfirmClose { idx } => {
                if idx >= self.sessions.len() {
                    return;
                }
                let title = self.sessions[idx].title.clone();
                let text = format!(
                    "Проект «{}» содержит несохранённые изменения.\nСохранить изменения перед закрытием вкладки?",
                    title
                );
                match dialogs::confirm(
                    ctx,
                    "Закрытие проекта",
                    &text,
                    "Сохранить",
                    false,
                    Some("Не сохранять"),
                ) {
                    ConfirmChoice::None => self.modal = Modal::ConfirmClose { idx },
                    ConfirmChoice::Cancel => {}
                    ConfirmChoice::Primary => {
                        if self.save_session(idx, false) {
                            self.close_tab_now(idx);
                        }
                    }
                    ConfirmChoice::Secondary => self.close_tab_now(idx),
                }
            }
            Modal::ConfirmDeleteDef { name } => {
                let count = self
                    .sessions
                    .get(self.active)
                    .map(|s| {
                        s.sch
                            .components
                            .iter()
                            .filter(|c| matches!(&c.kind, CompKind::Custom { def } if def == &name))
                            .count()
                    })
                    .unwrap_or(0);
                let text = if count > 0 {
                    format!(
                        "Удалить пользовательский модуль «{}» из библиотеки?\nВсе его экземпляры на схеме ({}) будут удалены вместе с проводами.",
                        name, count
                    )
                } else {
                    format!("Удалить пользовательский модуль «{}» из библиотеки?", name)
                };
                match dialogs::confirm(ctx, "Удаление модуля", &text, "Удалить", true, None) {
                    ConfirmChoice::None => self.modal = Modal::ConfirmDeleteDef { name },
                    ConfirmChoice::Cancel => {}
                    ConfirmChoice::Primary => actions.push(Action::DeleteCustomDef(name)),
                    ConfirmChoice::Secondary => {}
                }
            }
        }
    }

    fn apply_action(&mut self, ctx: &Context, action: Action) {
        match action {
            Action::NewProject => self.new_project(),
            Action::OpenProject => self.open_project_dialog(),
            Action::SaveProject => {
                let active = self.active;
                self.save_session(active, false);
            }
            Action::SaveProjectAs => {
                let active = self.active;
                self.save_session(active, true);
            }
            Action::CloseActive => self.request_close_tab(self.active),
            Action::CloseTab(i) => self.request_close_tab(i),
            Action::LoadFirmware => self.load_firmware_dialog(),
            Action::FlashMcu => self.open_flash_dialog(),
            Action::LoadExample(i) => self.open_example(i),
            Action::DeleteSelected => {
                if let Some(s) = self.sessions.get_mut(self.active) {
                    s.delete_selected();
                }
            }
            Action::FitView => {
                if let Some(s) = self.sessions.get_mut(self.active) {
                    s.canvas.request_fit();
                }
            }
            Action::NewModule => {
                self.modal = Modal::Builder(BuilderState::default());
            }
            Action::DeleteCustomDef(name) => {
                if let Some(s) = self.sessions.get_mut(self.active) {
                    s.remove_custom_def(&name);
                }
            }
            Action::ClearUart => {
                if let Some(s) = self.sessions.get_mut(self.active) {
                    s.sim.clear_uart();
                    s.status = "Консоль UART очищена".into();
                }
                self.ui.uart_sent.clear();
            }
            Action::ShowHelp => self.modal = Modal::Help,
            Action::ShowAbout => self.modal = Modal::About,
            Action::ShowMessage(title, text) => self.modal = Modal::Message { title, text },
            Action::ToggleTheme => self.set_theme(ctx, !self.dark),
            Action::SetTheme(dark) => self.set_theme(ctx, dark),
            Action::CheckUpdates => {
                // Уже известный результат (есть обновление или идёт загрузка/установка)
                // просто показываем в окне; иначе запускаем новую проверку.
                match &self.update.phase {
                    update::UpdatePhase::Available(_)
                    | update::UpdatePhase::Downloading { .. }
                    | update::UpdatePhase::Ready { .. } => {
                        self.update.show_dialog = true;
                    }
                    _ => self.start_update_check(true),
                }
            }
            Action::SetAutoUpdate(enabled) => {
                self.settings.auto_update = enabled;
                self.settings.save();
                if let Some(s) = self.sessions.get_mut(self.active) {
                    s.status = if enabled {
                        "Автоматическая проверка обновлений включена".into()
                    } else {
                        "Автоматическая проверка обновлений отключена".into()
                    };
                }
                if enabled {
                    self.maybe_auto_check();
                }
            }
            Action::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
        }
    }

    // ---------------- Проекты, вкладки, файлы ----------------

    /// Переключить тему оформления, перестроить стиль egui и запомнить выбор.
    fn set_theme(&mut self, ctx: &Context, dark: bool) {
        if self.dark == dark {
            return;
        }
        self.dark = dark;
        theme::set_dark(dark);
        theme::apply_style(ctx);
        self.settings.dark = dark;
        self.settings.save();
        if let Some(s) = self.sessions.get_mut(self.active) {
            s.status = if dark {
                "Включена тёмная тема оформления".into()
            } else {
                "Включена светлая тема оформления".into()
            };
        }
    }

    fn make_title_unique(&mut self, base: String) -> String {
        let mut title = base.clone();
        let mut n = 2;
        while self.sessions.iter().any(|s| s.title == title) {
            title = format!("{} ({})", base, n);
            n += 1;
        }
        title
    }

    fn replace_or_push(&mut self, s: Session) {
        let pristine = self
            .sessions
            .get(self.active)
            .map_or(false, |cur| cur.is_pristine());
        if pristine {
            self.sessions[self.active] = s;
        } else {
            let mut s = s;
            s.title = self.make_title_unique(s.title);
            self.sessions.push(s);
            self.active = self.sessions.len() - 1;
        }
        self.ui.last_pc = usize::MAX;
        self.ui.uart_sent.clear();
    }

    fn new_project(&mut self) {
        if let Some(s) = self.sessions.get_mut(self.active) {
            if s.is_pristine() {
                s.canvas.request_fit();
                s.status = "Новый проект. Добавьте микроконтроллер и модули из библиотеки слева.".into();
                return;
            }
        }
        let base = format!("Проект {}", self.next_title_no);
        self.next_title_no += 1;
        let title = self.make_title_unique(base);
        let s = Session::new_empty(&title);
        self.sessions.push(s);
        self.active = self.sessions.len() - 1;
        self.clear_ui_state();
    }

    pub(crate) fn clear_ui_state(&mut self) {
        self.ui.last_pc = usize::MAX;
        self.ui.uart_sent.clear();
    }

    fn open_example(&mut self, idx: usize) {
        let s = examples::build_example(idx);
        self.replace_or_push(s);
    }

    fn request_close_tab(&mut self, idx: usize) {
        let Some(s) = self.sessions.get(idx) else {
            return;
        };
        if s.is_dirty() {
            self.modal = Modal::ConfirmClose { idx };
        } else {
            self.close_tab_now(idx);
        }
    }

    fn close_tab_now(&mut self, idx: usize) {
        if idx >= self.sessions.len() {
            return;
        }
        self.sessions.remove(idx);
        if self.sessions.is_empty() {
            let title = format!("Проект {}", self.next_title_no);
            self.next_title_no += 1;
            self.sessions.push(Session::new_empty(&title));
            self.active = 0;
        } else if self.active > idx {
            self.active -= 1;
        } else if self.active >= self.sessions.len() {
            self.active = self.sessions.len() - 1;
        }
        self.clear_ui_state();
    }

    fn save_session(&mut self, idx: usize, save_as: bool) -> bool {
        let Some(s) = self.sessions.get(idx) else {
            return false;
        };
        let mut path = if save_as { None } else { s.path.clone() };
        if path.is_none() {
            let suggested = format!("{}.atsim.json", sanitize_filename(&s.title));
            let picked = rfd::FileDialog::new()
                .set_title("Сохранить проект ATSim")
                .add_filter("Проект ATSim (*.json)", &["json"])
                .set_file_name(&suggested)
                .save_file();
            let Some(mut p) = picked else {
                return false;
            };
            let low = p.to_string_lossy().to_lowercase();
            if !low.ends_with(".json") {
                p = PathBuf::from(format!("{}.json", p.display()));
            }
            path = Some(p);
        }
        let path = path.unwrap();
        let json = self.sessions[idx].project().to_json();
        match std::fs::write(&path, json) {
            Ok(_) => {
                if let Some(s) = self.sessions.get_mut(idx) {
                    s.mark_saved(Some(path.clone()));
                    s.status = format!("Проект сохранён: {}", path.display());
                }
                true
            }
            Err(e) => {
                self.modal = Modal::Message {
                    title: "Сохранение проекта".into(),
                    text: format!("Не удалось сохранить файл:\n{}\n\n{}", path.display(), e),
                };
                false
            }
        }
    }

    fn open_project_dialog(&mut self) {
        let Some(p) = rfd::FileDialog::new()
            .set_title("Открыть проект ATSim")
            .add_filter("Проект ATSim (*.json)", &["json"])
            .pick_file()
        else {
            return;
        };
        self.open_project_path(p);
    }

    fn open_project_path(&mut self, path: PathBuf) {
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) => {
                self.modal = Modal::Message {
                    title: "Открытие проекта".into(),
                    text: format!("Не удалось прочитать файл:\n{}\n\n{}", path.display(), e),
                };
                return;
            }
        };
        match Project::from_json(&text) {
            Ok(p) => {
                let stem = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "Проект".into());
                let stem = stem.strip_suffix(".atsim").unwrap_or(&stem).to_string();
                let s = Session::from_project(&stem, Some(path), p);
                self.replace_or_push(s);
            }
            Err(e) => {
                self.modal = Modal::Message {
                    title: "Открытие проекта".into(),
                    text: format!("Файл не является корректным проектом ATSim:\n{}\n\n{}", path.display(), e),
                };
            }
        }
    }

    fn load_firmware_dialog(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Загрузить прошивку")
            .add_filter("Прошивка AVR (*.hex, *.bin)", &["hex", "bin"])
            .add_filter("Intel HEX (*.hex)", &["hex"])
            .add_filter("Двоичный образ (*.bin)", &["bin"])
            .pick_file()
        else {
            return;
        };
        self.load_firmware_path(path);
    }

    fn load_firmware_path(&mut self, path: PathBuf) {
        let Some(s) = self.sessions.get_mut(self.active) else {
            return;
        };
        match session::load_firmware_from_path(s, &path) {
            Ok(_) => {
                self.ui.uart_sent.clear();
                self.ui.last_pc = usize::MAX;
            }
            Err(e) => {
                self.modal = Modal::Message {
                    title: "Загрузка прошивки".into(),
                    text: format!("Не удалось загрузить прошивку:\n\n{}", e),
                };
            }
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.pump(ctx);
        // События фоновой проверки/загрузки обновления (потоки не блокируют интерфейс).
        self.poll_updates(ctx);
        // Пока приложение открыто, раз в час проверяем обновления заново.
        self.maybe_periodic_check(ctx);
        let mut actions: Vec<Action> = Vec::new();
        let modal_open = !matches!(self.modal, Modal::None) || self.update.show_dialog;
        if !modal_open {
            self.handle_shortcuts(ctx, &mut actions);
        }
        self.menu_bar(ctx, &mut actions);
        self.toolbar(ctx, &mut actions);
        self.status_bar(ctx);
        self.library_panel(ctx, &mut actions);
        self.right_panel(ctx, &mut actions);
        self.central_panel(ctx, &mut actions);
        self.handle_modal(ctx, &mut actions);
        for a in actions {
            self.apply_action(ctx, a);
        }
        let running = self
            .sessions
            .get(self.active)
            .map_or(false, |s| s.sim.running);
        if running {
            ctx.request_repaint();
        }
    }
}

pub fn sanitize_filename(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if matches!(ch, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || ch.is_control() {
            out.push('_');
        } else {
            out.push(ch);
        }
    }
    let t = out.trim().trim_matches('.').to_string();
    if t.is_empty() {
        "project".into()
    } else {
        t
    }
}
