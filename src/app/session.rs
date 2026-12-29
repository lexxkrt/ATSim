//! Сессия проекта: схема, симулятор, прошивка, точки останова и операции с ними.

use crate::avr::disasm::disassemble;
use crate::avr::Chip;
use crate::schematic::*;
use crate::sim::Sim;
use crate::ui::canvas::CanvasState;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub struct Session {
    pub title: String,
    pub path: Option<PathBuf>,
    pub sch: Schematic,
    pub sim: Sim,
    pub firmware_hex: String,
    pub firmware_name: String,
    pub canvas: CanvasState,
    pub sel_comp: Option<u32>,
    pub sel_wire: Option<usize>,
    pub sel_junction: Option<u32>,
    pub breakpoints: BTreeSet<usize>,
    pub disasm_lines: Vec<String>,
    pub saved_rev: u64,
    pub saved_fw_hex: String,
    pub status: String,
}

impl Session {
    pub fn new_empty(title: &str) -> Self {
        let sch = Schematic::default();
        let sim = Sim::new(Chip::Attiny13, sch.clock_hz);
        let mut s = Session {
            title: title.to_string(),
            path: None,
            saved_rev: sch.rev,
            saved_fw_hex: String::new(),
            sch,
            sim,
            firmware_hex: String::new(),
            firmware_name: String::new(),
            canvas: CanvasState::default(),
            sel_comp: None,
            sel_wire: None,
            sel_junction: None,
            breakpoints: BTreeSet::new(),
            disasm_lines: Vec::new(),
            status: "Новый проект. Добавьте микроконтроллер и модули из библиотеки слева.".into(),
        };
        s.rebuild_disasm();
        s
    }

    pub fn from_project(title: &str, path: Option<PathBuf>, p: Project) -> Self {
        let Project {
            schematic,
            firmware_hex,
            firmware_name,
            ..
        } = p;
        let clock = schematic.clock_hz.max(1000);
        let chip = schematic.mcu_chip().unwrap_or(Chip::Attiny13);
        let mut sim = Sim::new(chip, clock);
        let mut status = String::from("Проект открыт");
        let mut fw_ok = String::new();
        if !firmware_hex.trim().is_empty() {
            match sim.load_hex(&firmware_hex) {
                Ok(_) => fw_ok = firmware_hex.clone(),
                Err(e) => status = format!("Прошивка из файла проекта не загружена: {}", e),
            }
        }
        sim.sync(&schematic);
        let fw_name_saved = if fw_ok.is_empty() { String::new() } else { firmware_name };
        let mut s = Session {
            title: title.to_string(),
            path,
            saved_rev: schematic.rev,
            saved_fw_hex: fw_ok.clone(),
            sch: schematic,
            sim,
            firmware_hex: fw_ok,
            firmware_name: fw_name_saved,
            canvas: CanvasState::default(),
            sel_comp: None,
            sel_wire: None,
            sel_junction: None,
            breakpoints: BTreeSet::new(),
            disasm_lines: Vec::new(),
            status,
        };
        s.rebuild_disasm();
        s
    }

    /// Готовая схема с прошивкой (пример). Состояние считается сохранённым.
    pub fn from_schematic(title: &str, sch: Schematic, fw_name: &str, hex: &str, status: &str) -> Self {
        let chip = sch.mcu_chip().unwrap_or(Chip::Attiny13);
        let sim = Sim::new(chip, sch.clock_hz.max(1000));
        let mut s = Session {
            title: title.to_string(),
            path: None,
            saved_rev: sch.rev,
            saved_fw_hex: hex.to_string(),
            sch,
            sim,
            firmware_hex: hex.to_string(),
            firmware_name: fw_name.to_string(),
            canvas: CanvasState::default(),
            sel_comp: None,
            sel_wire: None,
            sel_junction: None,
            breakpoints: BTreeSet::new(),
            disasm_lines: Vec::new(),
            status: status.to_string(),
        };
        let _ = s.reload_sim_firmware();
        s.saved_rev = s.sch.rev;
        s.saved_fw_hex = s.firmware_hex.clone();
        s
    }

    pub fn is_dirty(&self) -> bool {
        self.sch.rev != self.saved_rev || self.firmware_hex != self.saved_fw_hex
    }

    /// Пустая несохранённая вкладка без единого действия пользователя.
    pub fn is_pristine(&self) -> bool {
        self.path.is_none()
            && !self.is_dirty()
            && self.sch.components.is_empty()
            && self.firmware_hex.is_empty()
    }

    pub fn project(&self) -> Project {
        let mut p = Project::new(self.sch.clone());
        p.firmware_hex = self.firmware_hex.clone();
        p.firmware_name = self.firmware_name.clone();
        p
    }

    pub fn mark_saved(&mut self, path: Option<PathBuf>) {
        if let Some(p) = path {
            self.path = Some(p);
        }
        self.saved_rev = self.sch.rev;
        self.saved_fw_hex = self.firmware_hex.clone();
    }

    /// Пересобрать строки дизассемблера по текущему содержимому Flash.
    pub fn rebuild_disasm(&mut self) {
        let words = self.sim.cpu.flash.len();
        self.disasm_lines = vec![String::new(); words];
        let mut i = 0;
        while i < words {
            let op = self.sim.cpu.flash[i];
            if op == 0xFFFF {
                i += 1;
                continue;
            }
            let next = if i + 1 < words { self.sim.cpu.flash[i + 1] } else { 0xFFFF };
            let (text, len) = disassemble(op, next, i);
            self.disasm_lines[i] = text;
            i += len.max(1);
        }
    }

    fn reload_sim_firmware(&mut self) -> Result<(), String> {
        let chip = self.sch.mcu_chip().unwrap_or(self.sim.chip);
        let clock = self.sch.clock_hz.max(1000);
        let mut sim = Sim::new(chip, clock);
        if !self.firmware_hex.trim().is_empty() {
            match sim.load_hex(&self.firmware_hex) {
                Ok(_) => {}
                Err(e) => {
                    self.firmware_hex.clear();
                    self.firmware_name.clear();
                    self.sim = sim;
                    self.rebuild_disasm();
                    return Err(e);
                }
            }
        }
        let speed = self.sim.speed;
        sim.speed = speed;
        self.sim = sim;
        self.breakpoints.clear();
        self.rebuild_disasm();
        self.sim.sync(&self.sch);
        Ok(())
    }

    /// Привести симулятор в соответствие с МК и частотой на схеме (после добавления/удаления МК).
    pub fn apply_mcu_change(&mut self) {
        let Some(chip) = self.sch.mcu_chip() else {
            self.sim.sync(&self.sch);
            return;
        };
        let clock = self.sch.clock_hz.max(1000);
        if chip != self.sim.chip {
            let speed = self.sim.speed;
            let mut sim = Sim::new(chip, clock);
            sim.speed = speed;
            let mut err: Option<String> = None;
            if !self.firmware_hex.trim().is_empty() {
                if let Err(e) = sim.load_hex(&self.firmware_hex) {
                    err = Some(e);
                }
            }
            if let Some(e) = err {
                self.firmware_hex.clear();
                self.firmware_name.clear();
                self.status = format!("Смена МК: прошивка не помещается и очищена ({})", e);
            }
            self.sim = sim;
            self.breakpoints.clear();
            self.rebuild_disasm();
        }
        self.sim.set_clock(clock);
        self.sim.sync(&self.sch);
    }

    /// Сменить модель МК. При ошибке (прошивка не помещается) ничего не меняется.
    pub fn change_chip(&mut self, chip: Chip) -> Result<(), String> {
        let cur = self
            .sch
            .mcu_chip()
            .ok_or_else(|| "На схеме нет микроконтроллера".to_string())?;
        if cur == chip {
            return Ok(());
        }
        let clock = self.sch.clock_hz.max(1000);
        let mut sim = Sim::new(chip, clock);
        sim.speed = self.sim.speed;
        if !self.firmware_hex.trim().is_empty() {
            sim.load_hex(&self.firmware_hex).map_err(|e| {
                format!(
                    "Не удалось заменить {} на {}: прошивка «{}» не помещается в память нового МК ({})",
                    cur.name(),
                    chip.name(),
                    self.firmware_name,
                    e
                )
            })?;
        }
        if let Some(m) = self
            .sch
            .components
            .iter_mut()
            .find(|c| matches!(c.kind, CompKind::Mcu { .. }))
        {
            m.kind = CompKind::Mcu { chip };
        }
        self.sch.touch();
        self.sim = sim;
        self.sim.clear_uart();
        self.breakpoints.clear();
        self.rebuild_disasm();
        self.sim.sync(&self.sch);
        self.sel_wire = None;
        self.sel_junction = None;
        self.status = format!("Микроконтроллер заменён на {}", chip.name());
        Ok(())
    }

    pub fn set_clock(&mut self, hz: u32) {
        let hz = hz.clamp(10_000, 40_000_000);
        if self.sch.clock_hz != hz {
            self.sch.clock_hz = hz;
            self.sch.touch();
        }
        self.sim.set_clock(hz);
        self.status = format!("Тактовая частота: {}", crate::ui::theme::fmt_hz(hz));
    }

    pub fn reset_mcu(&mut self) {
        self.sim.running = false;
        self.sim.reset();
        self.sim.sync(&self.sch);
        self.status = format!(
            "Микроконтроллер сброшен (PC = 0x{:04X})",
            self.sim.cpu.pc * 2
        );
    }

    pub fn step_one(&mut self) {
        if !self.sim.cpu.has_program() {
            self.status = "Прошивка не загружена — выполнять нечего".into();
            return;
        }
        self.sim.running = false;
        self.sim.step(&self.sch);
        self.status = format!(
            "Шаг выполнен: PC = 0x{:04X}, тактов {}",
            self.sim.cpu.pc * 2,
            self.sim.cpu.cycles
        );
    }

    pub fn run_budget(&mut self, budget: u64) -> crate::sim::RunStop {
        self.sim.run(&self.sch, budget, &self.breakpoints)
    }

    pub fn load_firmware_text(&mut self, name: &str, text: &str) -> Result<usize, String> {
        let n = self.sim.load_hex(text)?;
        self.firmware_hex = text.to_string();
        self.firmware_name = name.to_string();
        self.breakpoints.clear();
        self.sim.clear_uart();
        self.rebuild_disasm();
        self.sim.sync(&self.sch);
        self.status = format!("Прошивка загружена: {} ({} байт)", name, n);
        Ok(n)
    }

    pub fn load_firmware_bin(&mut self, name: &str, bytes: &[u8]) -> Result<usize, String> {
        if bytes.is_empty() {
            return Err("Двоичный файл пуст".into());
        }
        let limit = self.sim.cpu.info.flash_bytes;
        if bytes.len() > limit {
            return Err(format!(
                "Файл ({} байт) больше памяти программ {} ({} байт)",
                bytes.len(),
                self.sim.chip.name(),
                limit
            ));
        }
        let hex = bin_to_hex(bytes, 0);
        self.load_firmware_text(name, &hex)
    }

    /// Удалить выделенный компонент, провод или узел.
    pub fn delete_selected(&mut self) {
        if let Some(id) = self.sel_comp.take() {
            if let Some(c) = self.sch.comp(id).cloned() {
                self.sch.remove_component(id);
                self.canvas.pending_wire = None;
                self.canvas.hover_pin = None;
                self.canvas.hover_node = None;
                self.sel_wire = None;
                self.sel_junction = None;
                self.sim.sync(&self.sch);
                self.status = format!("Компонент {} удалён со схемы", c.label);
            }
        } else if let Some(wi) = self.sel_wire.take() {
            if wi < self.sch.wires.len() {
                self.sch.remove_wire(wi);
                self.canvas.pending_wire = None;
                self.sel_junction = None;
                self.sim.sync(&self.sch);
                self.status = "Провод удалён".into();
            }
        } else if let Some(nid) = self.sel_junction.take() {
            if self.sch.junction(nid).is_some() {
                let deg = self.sch.node_degree(nid);
                self.sch.remove_junction(nid);
                self.canvas.pending_wire = None;
                self.sel_wire = None;
                self.sim.sync(&self.sch);
                self.status = if deg == 2 {
                    format!("Узел {} удалён — два провода объединены в один", nid)
                } else {
                    format!("Узел {} удалён (отсоединено проводов: {})", nid, deg)
                };
            }
        }
    }

    pub fn remove_custom_def(&mut self, name: &str) {
        if self.sch.remove_custom_def(name) {
            self.sel_comp = self.sel_comp.filter(|id| self.sch.comp(*id).is_some());
            self.sel_wire = self.sel_wire.filter(|i| *i < self.sch.wires.len());
            self.sel_junction = self.sel_junction.filter(|id| self.sch.junction(*id).is_some());
            self.canvas.pending_wire = None;
            self.sim.sync(&self.sch);
            self.status = format!("Пользовательский модуль «{}» удалён (вместе с экземплярами)", name);
        }
    }

    fn overlaps(&self, pos: [f32; 2], kind: &CompKind) -> bool {
        let probe = Component {
            id: 0,
            kind: kind.clone(),
            pos,
            label: String::new(),
        };
        let lay = self.sch.layout(&probe);
        self.sch.components.iter().any(|c| {
            let l = self.sch.layout(c);
            let m = 30.0;
            pos[0] < c.pos[0] + l.w + m
                && pos[0] + lay.w + m > c.pos[0]
                && pos[1] < c.pos[1] + l.h + m
                && pos[1] + lay.h + m > c.pos[1]
        })
    }

    /// Добавить компонент вблизи center (логические координаты), подобрав свободное место.
    /// Для МК: если он уже есть — выделяет существующий и возвращает (id, false).
    pub fn add_component_smart(&mut self, kind: CompKind, center: [f32; 2]) -> (u32, bool) {
        if matches!(kind, CompKind::Mcu { .. }) {
            if let Some(m) = self.sch.mcu() {
                let id = m.id;
                self.sel_comp = Some(id);
                self.sel_wire = None;
                self.sel_junction = None;
                self.status = format!(
                    "На схеме уже есть микроконтроллер {} — второй не добавляется",
                    m.label
                );
                return (id, false);
            }
        }
        let probe = Component {
            id: 0,
            kind: kind.clone(),
            pos: [0.0, 0.0],
            label: String::new(),
        };
        let lay = self.sch.layout(&probe);
        let base = [center[0] - lay.w * 0.5, center[1] - lay.h * 0.5];
        let mut chosen = [base[0], base[1]];
        'outer: for ring in 0..16i32 {
            for dy in -ring..=ring {
                for dx in -ring..=ring {
                    if ring > 0 && dx.abs().max(dy.abs()) != ring {
                        continue;
                    }
                    let cand = Schematic::snap([base[0] + dx as f32 * 30.0, base[1] + dy as f32 * 30.0]);
                    if !self.overlaps(cand, &kind) {
                        chosen = cand;
                        break 'outer;
                    }
                }
            }
        }
        let id = self.sch.add_component(kind.clone(), chosen);
        if let CompKind::Mcu { chip } = kind {
            self.sch.clock_hz = chip.info().default_clock;
            self.apply_mcu_change();
            self.status = format!("Добавлен микроконтроллер {} ({})", self.sch.comp(id).map(|c| c.label.as_str()).unwrap_or(""), chip.name());
        } else {
            self.sim.sync(&self.sch);
        }
        self.sel_comp = Some(id);
        self.sel_wire = None;
        self.sel_junction = None;
        (id, true)
    }
}

/// Преобразование «сырого» двоичного образа в Intel HEX (16 байт в записи).
pub fn bin_to_hex(bytes: &[u8], base: u16) -> String {
    let mut out = String::new();
    let mut idx = 0usize;
    while idx < bytes.len() {
        let chunk = (bytes.len() - idx).min(16);
        let a = base as usize + idx;
        let mut rec: Vec<u8> = Vec::with_capacity(chunk + 5);
        rec.push(chunk as u8);
        rec.push((a >> 8) as u8);
        rec.push((a & 0xFF) as u8);
        rec.push(0x00);
        rec.extend_from_slice(&bytes[idx..idx + chunk]);
        let sum: u8 = rec.iter().fold(0u8, |acc, b| acc.wrapping_add(*b));
        let ck = sum.wrapping_neg();
        out.push(':');
        for b in &rec {
            out.push_str(&format!("{:02X}", b));
        }
        out.push_str(&format!("{:02X}\n", ck));
        idx += chunk;
    }
    out.push_str(":00000001FF\n");
    out
}

/// Загрузить файл прошивки (.hex или .bin) в сессию.
pub fn load_firmware_from_path(s: &mut Session, path: &Path) -> Result<usize, String> {
    let name = path
        .file_name()
        .map(|x| x.to_string_lossy().to_string())
        .unwrap_or_else(|| "firmware".into());
    let ext = path
        .extension()
        .map(|x| x.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if ext == "bin" {
        let bytes = std::fs::read(path).map_err(|e| format!("Не удалось прочитать {}: {}", name, e))?;
        s.load_firmware_bin(&name, &bytes)
    } else {
        let text = std::fs::read_to_string(path).map_err(|e| format!("Не удалось прочитать {}: {}", name, e))?;
        s.load_firmware_text(&name, &text)
    }
}
