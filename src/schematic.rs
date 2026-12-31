//! Модель схемы: компоненты, выводы, провода, геометрия и формат проекта.

use crate::avr::Chip;
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashSet};

pub const GRID: f32 = 10.0;
/// Зазор между линиями трассировки и от корпусов модулей (логические единицы).
const TRACE_GAP: f32 = 10.0;
/// Длина вывода от края корпуса до точки подключения.
pub const PIN_STUB: f32 = 20.0;
/// Шаг выводов по вертикали.
pub const PIN_PITCH: f32 = 20.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PinRef {
    pub comp: u32,
    pub pin: usize,
}

/// Конец провода: вывод компонента или узел соединения.
/// В JSON вывод — объект `{"comp":..,"pin":..}`, узел — число (совместимо со старыми проектами).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WireEnd {
    Pin(PinRef),
    Node(u32),
}

impl WireEnd {
    pub fn pin(&self) -> Option<PinRef> {
        match self {
            WireEnd::Pin(p) => Some(*p),
            WireEnd::Node(_) => None,
        }
    }
}

/// Узел соединения проводов (точка ответвления / пайки).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Junction {
    pub id: u32,
    pub pos: [f32; 2],
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Wire {
    pub a: WireEnd,
    pub b: WireEnd,
    /// Ручная трасса (точки излома, включая концы). Пусто — автоматическая трассировка.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub route: Vec<[f32; 2]>,
}

/// Поведение пользовательского модуля.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum CustomKind {
    /// Индикатор (светодиод): выводы A (анод) и K (катод).
    Indicator { color: [u8; 3] },
    /// Кнопка: выводы 1 и 2 замыкаются при нажатии.
    Button,
    /// Реле: IN, GND, COM, NO, NC.
    Relay,
    /// Разъём-клеммник с N пассивными выводами (2..8).
    Connector { pins: u8 },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct CustomDef {
    pub name: String,
    pub kind: CustomKind,
}

impl CustomDef {
    pub fn behavior_name(&self) -> &'static str {
        match self.kind {
            CustomKind::Indicator { .. } => "Индикатор",
            CustomKind::Button => "Кнопка",
            CustomKind::Relay => "Реле",
            CustomKind::Connector { .. } => "Разъём",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum CompKind {
    Mcu { chip: Chip },
    Led { color: [u8; 3] },
    Button { latching: bool },
    Relay,
    Tm1637,
    Ds18b20,
    /// Часы реального времени DS1307 (I2C): SDA, SCL, VCC, GND, SQW.
    Ds1307,
    /// 4-разрядный 7-сегментный индикатор с десятичными точками (прямое управление).
    /// common_anode = false — общий катод, true — общий анод.
    SegDisplay { common_anode: bool },
    /// Драйвер TM1650: индикатор 4 разряда × 8 сегментов (с точками) и клавиатура 4×7.
    Tm1650 { keyboard: bool },
    /// Матричная клавиатура rows × cols: нажатая клавиша замыкает вывод строки и столбца.
    Keyboard { rows: u8, cols: u8 },
    Pot { pos: f32 },
    Custom { def: String },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Component {
    pub id: u32,
    pub kind: CompKind,
    pub pos: [f32; 2],
    pub label: String,
}

#[derive(Clone, Debug)]
pub struct PinGeom {
    pub name: String,
    /// Точка подключения относительно позиции корпуса.
    pub x: f32,
    pub y: f32,
    /// Наружное направление вывода.
    pub dx: f32,
    pub dy: f32,
}

#[derive(Clone, Debug)]
pub struct Layout {
    pub w: f32,
    pub h: f32,
    pub pins: Vec<PinGeom>,
}

/// Роль вывода в электрической модели.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinRole {
    /// Вывод GPIO микроконтроллера (индекс в cpu.gpio).
    McuGpio(usize),
    /// Питание +5 В (сильная единица).
    Vcc,
    /// Земля (сильный ноль).
    Gnd,
    /// Пассивный вывод (вход/контакт).
    Passive,
}

pub const TINY13_PINS: [&str; 8] = ["PB5", "PB3", "PB4", "GND", "PB0", "PB1", "PB2", "VCC"];
/// ATtiny2313, DIP-20: PA2/RESET, PD0..PD1 (RXD/TXD), PA1/PA0 (XTAL2/XTAL1), PD2..PD5,
/// GND, PD6, PB0..PB7 (PB5/MOSI, PB6/MISO, PB7/SCK), VCC.
pub const TINY2313_PINS: [&str; 20] = [
    "PA2", "PD0", "PD1", "PA1", "PA0", "PD2", "PD3", "PD4", "PD5", "GND", "PD6", "PB0", "PB1",
    "PB2", "PB3", "PB4", "PB5", "PB6", "PB7", "VCC",
];
pub const MEGA8_PINS: [&str; 28] = [
    "PC6", "PD0", "PD1", "PD2", "PD3", "PD4", "VCC", "GND", "PB6", "PB7", "PD5", "PD6", "PD7",
    "PB0", "PB1", "PB2", "PB3", "PB4", "PB5", "AVCC", "AREF", "GND", "PC0", "PC1", "PC2", "PC3",
    "PC4", "PC5",
];

pub fn mcu_pin_names(chip: Chip) -> &'static [&'static str] {
    match chip {
        Chip::Attiny13 => &TINY13_PINS,
        Chip::Attiny2313 => &TINY2313_PINS,
        Chip::Atmega8 => &MEGA8_PINS,
    }
}

/// Номер вывода DIP (0-based) → индекс GPIO в Cpu::gpio.
pub fn mcu_gpio_index(chip: Chip, pin: usize) -> Option<usize> {
    match chip {
        Chip::Attiny13 => match pin {
            0 => Some(5), // PB5
            1 => Some(3), // PB3
            2 => Some(4), // PB4
            4 => Some(0), // PB0
            5 => Some(1), // PB1
            6 => Some(2), // PB2
            _ => None,
        },
        // Порядок GPIO ATtiny2313: PB0..PB7 = 0..7, PD0..PD6 = 8..14, PA0..PA2 = 15..17.
        Chip::Attiny2313 => match pin {
            0 => Some(17),  // PA2
            1 => Some(8),   // PD0
            2 => Some(9),   // PD1
            3 => Some(16),  // PA1
            4 => Some(15),  // PA0
            5 => Some(10),  // PD2
            6 => Some(11),  // PD3
            7 => Some(12),  // PD4
            8 => Some(13),  // PD5
            10 => Some(14), // PD6
            11 => Some(0),  // PB0
            12 => Some(1),  // PB1
            13 => Some(2),  // PB2
            14 => Some(3),  // PB3
            15 => Some(4),  // PB4
            16 => Some(5),  // PB5
            17 => Some(6),  // PB6
            18 => Some(7),  // PB7
            _ => None,
        },
        Chip::Atmega8 => match pin {
            0 => Some(12),  // PC6
            1 => Some(13),  // PD0
            2 => Some(14),  // PD1
            3 => Some(15),  // PD2
            4 => Some(16),  // PD3
            5 => Some(17),  // PD4
            10 => Some(18), // PD5
            11 => Some(19), // PD6
            12 => Some(20), // PD7
            13 => Some(0),  // PB0
            14 => Some(1),  // PB1
            15 => Some(2),  // PB2
            16 => Some(3),  // PB3
            17 => Some(4),  // PB4
            18 => Some(5),  // PB5
            22 => Some(6),  // PC0
            23 => Some(7),  // PC1
            24 => Some(8),  // PC2
            25 => Some(9),  // PC3
            26 => Some(10), // PC4
            27 => Some(11), // PC5
            _ => None,
        },
    }
}

/// Номер вывода DIP → канал АЦП (0..5), если вывод аналоговый.
pub fn mcu_adc_channel(chip: Chip, pin: usize) -> Option<u8> {
    match chip {
        Chip::Attiny13 => match pin {
            0 => Some(0), // PB5/ADC0
            6 => Some(1), // PB2/ADC1
            2 => Some(2), // PB4/ADC2
            1 => Some(3), // PB3/ADC3
            _ => None,
        },
        // У ATtiny2313 нет АЦП (только аналоговый компаратор).
        Chip::Attiny2313 => None,
        Chip::Atmega8 => match pin {
            22 => Some(0),
            23 => Some(1),
            24 => Some(2),
            25 => Some(3),
            26 => Some(4),
            27 => Some(5),
            _ => None,
        },
    }
}

#[inline]
fn row_y(r: usize) -> f32 {
    20.0 + PIN_PITCH * r as f32
}
fn body_h(rows: usize) -> f32 {
    20.0 + PIN_PITCH * rows as f32
}
fn lpin(name: &str, row: usize) -> PinGeom {
    PinGeom {
        name: name.to_string(),
        x: -PIN_STUB,
        y: row_y(row),
        dx: -1.0,
        dy: 0.0,
    }
}
fn rpin(name: &str, row: usize, w: f32) -> PinGeom {
    PinGeom {
        name: name.to_string(),
        x: w + PIN_STUB,
        y: row_y(row),
        dx: 1.0,
        dy: 0.0,
    }
}

fn layout_mcu(chip: Chip) -> Layout {
    let names = mcu_pin_names(chip);
    let n = names.len();
    let rows = n / 2;
    let w = if chip == Chip::Attiny13 { 110.0 } else { 130.0 };
    let mut pins = Vec::with_capacity(n);
    for i in 0..n {
        if i < rows {
            pins.push(lpin(names[i], i));
        } else {
            pins.push(rpin(names[i], n - 1 - i, w));
        }
    }
    Layout {
        w,
        h: body_h(rows),
        pins,
    }
}

fn layout_led(w: f32) -> Layout {
    Layout {
        w,
        h: body_h(1),
        pins: vec![lpin("A", 0), rpin("K", 0, w)],
    }
}

fn layout_button(w: f32) -> Layout {
    Layout {
        w,
        h: body_h(1),
        pins: vec![lpin("1", 0), rpin("2", 0, w)],
    }
}

fn layout_relay() -> Layout {
    let w = 100.0;
    Layout {
        w,
        h: body_h(3),
        pins: vec![
            lpin("IN", 0),
            lpin("GND", 2),
            rpin("COM", 0, w),
            rpin("NO", 1, w),
            rpin("NC", 2, w),
        ],
    }
}

// Индексы выводов модулей (используются в движке симуляции и в UI).
pub const RELAY_IN: usize = 0;
pub const RELAY_GND: usize = 1;
pub const RELAY_COM: usize = 2;
pub const RELAY_NO: usize = 3;
pub const RELAY_NC: usize = 4;

pub const TM_CLK: usize = 0;
pub const TM_DIO: usize = 1;
pub const TM_VCC: usize = 2;
pub const TM_GND: usize = 3;

pub const DS_DQ: usize = 0;
pub const DS_VCC: usize = 1;
pub const DS_GND: usize = 2;

pub const DS1307_SDA: usize = 0;
pub const DS1307_SCL: usize = 1;
pub const DS1307_VCC: usize = 2;
pub const DS1307_GND: usize = 3;
pub const DS1307_SQW: usize = 4;

/// Выводы ATmega8, используемые аппаратным TWI: PC4/SDA и PC5/SCL (индексы DIP 0-based).
pub const MEGA8_TWI_SDA_PIN: usize = 26;
pub const MEGA8_TWI_SCL_PIN: usize = 27;

pub const POT_VCC: usize = 0;
pub const POT_W: usize = 1;
pub const POT_GND: usize = 2;

/// Выводы 4-разрядного 7-сегментного индикатора (прямое управление):
/// A, B, C, D, E, F, G, DP, затем общие выводы разрядов DIG1…DIG4.
pub const SEG_NAMES: [&str; 8] = ["A", "B", "C", "D", "E", "F", "G", "DP"];
pub const SEG_DP: usize = 7;
pub const SEG_DIG: [usize; 4] = [8, 9, 10, 11];
pub const SEG_PINS: usize = 12;

/// Выводы TM1650.
pub const TM1650_SCL: usize = 0;
pub const TM1650_SDA: usize = 1;
pub const TM1650_VCC: usize = 2;
pub const TM1650_GND: usize = 3;
/// Размеры клавиатуры TM1650: 4 столбца (DIG1…DIG4) × 7 строк (KI1…KI7).
pub const TM1650_KEYS_ROWS: u8 = 7;
pub const TM1650_KEYS_COLS: u8 = 4;

/// Пределы размеров матричной клавиатуры.
pub const KB_ROWS_MAX: u8 = 6;
pub const KB_COLS_MAX: u8 = 6;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Schematic {
    pub components: Vec<Component>,
    pub wires: Vec<Wire>,
    pub custom_defs: Vec<CustomDef>,
    pub next_id: u32,
    /// Узлы соединения проводов.
    #[serde(default)]
    pub junctions: Vec<Junction>,
    /// Следующий идентификатор узла.
    #[serde(default = "default_node_id")]
    pub next_junction_id: u32,
    /// Тактовая частота МК, Гц.
    #[serde(default = "default_clock")]
    pub clock_hz: u32,
    /// Счётчик изменений (не сохраняется).
    #[serde(skip)]
    pub rev: u64,
}

fn default_clock() -> u32 {
    8_000_000
}

fn default_node_id() -> u32 {
    1
}

impl Default for Schematic {
    fn default() -> Self {
        Schematic {
            components: Vec::new(),
            wires: Vec::new(),
            custom_defs: Vec::new(),
            next_id: 1,
            junctions: Vec::new(),
            next_junction_id: 1,
            clock_hz: 8_000_000,
            rev: 1,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Project {
    pub app: String,
    pub version: u32,
    pub schematic: Schematic,
    #[serde(default)]
    pub firmware_hex: String,
    #[serde(default)]
    pub firmware_name: String,
}

impl Project {
    pub fn new(schematic: Schematic) -> Self {
        Project {
            app: "ATSim".into(),
            version: 1,
            schematic,
            firmware_hex: String::new(),
            firmware_name: String::new(),
        }
    }
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }
    pub fn from_json(text: &str) -> Result<Project, String> {
        let p: Project = serde_json::from_str(text).map_err(|e| format!("Некорректный файл проекта: {}", e))?;
        if p.app != "ATSim" {
            return Err("Файл создан другой программой".into());
        }
        Ok(p)
    }
}

impl Schematic {
    pub fn touch(&mut self) {
        self.rev = self.rev.wrapping_add(1);
    }

    pub fn mcu(&self) -> Option<&Component> {
        self.components
            .iter()
            .find(|c| matches!(c.kind, CompKind::Mcu { .. }))
    }

    pub fn mcu_chip(&self) -> Option<Chip> {
        match self.mcu().map(|c| &c.kind) {
            Some(CompKind::Mcu { chip }) => Some(*chip),
            _ => None,
        }
    }

    pub fn comp(&self, id: u32) -> Option<&Component> {
        self.components.iter().find(|c| c.id == id)
    }

    pub fn comp_mut(&mut self, id: u32) -> Option<&mut Component> {
        self.components.iter_mut().find(|c| c.id == id)
    }

    pub fn custom_def(&self, name: &str) -> Option<&CustomDef> {
        self.custom_defs.iter().find(|d| d.name == name)
    }

    /// Геометрия корпуса и выводов компонента.
    pub fn layout(&self, c: &Component) -> Layout {
        match &c.kind {
            CompKind::Mcu { chip } => layout_mcu(*chip),
            CompKind::Led { .. } => layout_led(50.0),
            CompKind::Button { .. } => layout_button(70.0),
            CompKind::Relay => layout_relay(),
            CompKind::Tm1637 => {
                let w = 120.0;
                Layout {
                    w,
                    h: body_h(2),
                    pins: vec![
                        lpin("CLK", 0),
                        lpin("DIO", 1),
                        rpin("VCC", 0, w),
                        rpin("GND", 1, w),
                    ],
                }
            }
            CompKind::Ds18b20 => Layout {
                w: 100.0,
                h: body_h(3),
                pins: vec![lpin("DQ", 0), lpin("VCC", 1), lpin("GND", 2)],
            },
            CompKind::Ds1307 => {
                let w = 110.0;
                Layout {
                    w,
                    h: body_h(3),
                    pins: vec![
                        lpin("SDA", 0),
                        lpin("SCL", 1),
                        rpin("VCC", 0, w),
                        rpin("GND", 1, w),
                        rpin("SQW", 2, w),
                    ],
                }
            }
            CompKind::Pot { .. } => {
                let w = 70.0;
                Layout {
                    w,
                    h: body_h(3),
                    pins: vec![lpin("VCC", 0), rpin("W", 1, w), lpin("GND", 2)],
                }
            }
            CompKind::SegDisplay { .. } => {
                let w = 150.0;
                let mut pins: Vec<PinGeom> = SEG_NAMES
                    .iter()
                    .enumerate()
                    .map(|(i, name)| lpin(name, i))
                    .collect();
                for (i, _) in SEG_DIG.iter().enumerate() {
                    pins.push(rpin(&format!("DIG{}", i + 1), 2 + i, w));
                }
                Layout {
                    w,
                    h: body_h(8),
                    pins,
                }
            }
            CompKind::Tm1650 { keyboard } => {
                let w = 156.0;
                Layout {
                    w,
                    h: if *keyboard { 180.0 } else { 60.0 },
                    pins: vec![
                        lpin("SCL", 0),
                        lpin("SDA", 1),
                        rpin("VCC", 0, w),
                        rpin("GND", 1, w),
                    ],
                }
            }
            CompKind::Keyboard { rows, cols } => {
                let rows = (*rows).clamp(1, KB_ROWS_MAX) as usize;
                let cols = (*cols).clamp(1, KB_COLS_MAX) as usize;
                let w = (cols as f32 * 30.0 + 28.0).max(90.0);
                let mut pins: Vec<PinGeom> = (0..rows)
                    .map(|r| lpin(&format!("R{}", r + 1), r))
                    .collect();
                for c in 0..cols {
                    pins.push(rpin(&format!("C{}", c + 1), c, w));
                }
                Layout {
                    w,
                    h: body_h(rows.max(cols)),
                    pins,
                }
            }
            CompKind::Custom { def } => match self.custom_def(def).map(|d| &d.kind) {
                Some(CustomKind::Indicator { .. }) => layout_led(50.0),
                Some(CustomKind::Button) => layout_button(70.0),
                Some(CustomKind::Relay) => layout_relay(),
                Some(CustomKind::Connector { pins }) => {
                    let n = (*pins).clamp(2, 8) as usize;
                    let w = 70.0;
                    let mut v = Vec::with_capacity(n);
                    for i in 0..n {
                        v.push(lpin(&format!("{}", i + 1), i));
                    }
                    Layout {
                        w,
                        h: body_h(n),
                        pins: v,
                    }
                }
                None => layout_led(50.0),
            },
        }
    }

    pub fn pin_count(&self, kind: &CompKind) -> usize {
        self.layout(&Component {
            id: 0,
            kind: kind.clone(),
            pos: [0.0, 0.0],
            label: String::new(),
        })
        .pins
        .len()
    }

    /// Электрическая роль вывода компонента.
    pub fn pin_role(&self, c: &Component, pin: usize) -> PinRole {
        let eff = match &c.kind {
            CompKind::Custom { def } => match self.custom_def(def).map(|d| &d.kind) {
                Some(CustomKind::Indicator { color }) => CompKind::Led { color: *color },
                Some(CustomKind::Button) => CompKind::Button { latching: false },
                Some(CustomKind::Relay) => CompKind::Relay,
                _ => return PinRole::Passive,
            },
            k => k.clone(),
        };
        match eff {
            CompKind::Mcu { chip } => {
                let names = mcu_pin_names(chip);
                match names.get(pin).copied() {
                    Some("VCC") | Some("AVCC") => PinRole::Vcc,
                    Some("GND") => PinRole::Gnd,
                    _ => match mcu_gpio_index(chip, pin) {
                        Some(idx) => PinRole::McuGpio(idx),
                        None => PinRole::Passive,
                    },
                }
            }
            CompKind::Relay => {
                if pin == RELAY_GND {
                    PinRole::Gnd
                } else {
                    PinRole::Passive
                }
            }
            CompKind::Tm1637 => match pin {
                TM_VCC => PinRole::Vcc,
                TM_GND => PinRole::Gnd,
                _ => PinRole::Passive,
            },
            CompKind::Ds18b20 => match pin {
                DS_VCC => PinRole::Vcc,
                DS_GND => PinRole::Gnd,
                _ => PinRole::Passive,
            },
            CompKind::Ds1307 => match pin {
                DS1307_VCC => PinRole::Vcc,
                DS1307_GND => PinRole::Gnd,
                _ => PinRole::Passive,
            },
            CompKind::Pot { .. } => match pin {
                POT_VCC => PinRole::Vcc,
                POT_GND => PinRole::Gnd,
                _ => PinRole::Passive,
            },
            CompKind::Tm1650 { .. } => match pin {
                TM1650_VCC => PinRole::Vcc,
                TM1650_GND => PinRole::Gnd,
                _ => PinRole::Passive,
            },
            CompKind::SegDisplay { .. } | CompKind::Keyboard { .. } => PinRole::Passive,
            _ => PinRole::Passive,
        }
    }

    /// Канал АЦП для вывода МК (если вывод аналоговый).
    pub fn adc_channel(&self, c: &Component, pin: usize) -> Option<u8> {
        match &c.kind {
            CompKind::Mcu { chip } => mcu_adc_channel(*chip, pin),
            _ => None,
        }
    }

    /// Является ли компонент кнопкой (обычной или пользовательской).
    pub fn is_button(&self, c: &Component) -> bool {
        match &c.kind {
            CompKind::Button { .. } => true,
            CompKind::Custom { def } => matches!(
                self.custom_def(def).map(|d| &d.kind),
                Some(CustomKind::Button)
            ),
            _ => false,
        }
    }

    pub fn is_latching_button(&self, c: &Component) -> bool {
        match &c.kind {
            CompKind::Button { latching } => *latching,
            _ => false,
        }
    }

    pub fn is_relay(&self, c: &Component) -> bool {
        match &c.kind {
            CompKind::Relay => true,
            CompKind::Custom { def } => matches!(
                self.custom_def(def).map(|d| &d.kind),
                Some(CustomKind::Relay)
            ),
            _ => false,
        }
    }

    pub fn is_led(&self, c: &Component) -> bool {
        match &c.kind {
            CompKind::Led { .. } => true,
            CompKind::Custom { def } => matches!(
                self.custom_def(def).map(|d| &d.kind),
                Some(CustomKind::Indicator { .. })
            ),
            _ => false,
        }
    }

    /// Экранный цвет светодиода/индикатора.
    pub fn led_color(&self, c: &Component) -> [u8; 3] {
        match &c.kind {
            CompKind::Led { color } => *color,
            CompKind::Custom { def } => match self.custom_def(def).map(|d| &d.kind) {
                Some(CustomKind::Indicator { color }) => *color,
                _ => [220, 50, 47],
            },
            _ => [220, 50, 47],
        }
    }

    fn next_label(&self, prefix: &str) -> String {
        let mut used = std::collections::BTreeSet::new();
        for c in &self.components {
            if let Some(rest) = c.label.strip_prefix(prefix) {
                if let Ok(n) = rest.parse::<u32>() {
                    used.insert(n);
                }
            }
        }
        let mut n = 1;
        while used.contains(&n) {
            n += 1;
        }
        format!("{}{}", prefix, n)
    }

    fn label_prefix(&self, kind: &CompKind) -> &'static str {
        match kind {
            CompKind::Mcu { .. } => "DD",
            CompKind::Led { .. } => "HL",
            CompKind::Button { .. } => "SB",
            CompKind::Relay => "K",
            CompKind::Tm1637 => "HG",
            CompKind::Ds18b20 => "BK",
            CompKind::Ds1307 => "RT",
            CompKind::Pot { .. } => "RP",
            CompKind::SegDisplay { .. } => "HG",
            CompKind::Tm1650 { .. } => "DA",
            CompKind::Keyboard { .. } => "KB",
            CompKind::Custom { def } => match self.custom_def(def).map(|d| &d.kind) {
                Some(CustomKind::Indicator { .. }) => "HL",
                Some(CustomKind::Button) => "SB",
                Some(CustomKind::Relay) => "K",
                Some(CustomKind::Connector { .. }) => "XS",
                None => "X",
            },
        }
    }

    pub fn snap(pos: [f32; 2]) -> [f32; 2] {
        [
            (pos[0] / GRID).round() * GRID,
            (pos[1] / GRID).round() * GRID,
        ]
    }

    /// Добавить компонент; позиция привязывается к сетке.
    pub fn add_component(&mut self, kind: CompKind, pos: [f32; 2]) -> u32 {
        let id = self.next_id.max(1);
        self.next_id = id + 1;
        let prefix = self.label_prefix(&kind);
        let label = self.next_label(prefix);
        self.components.push(Component {
            id,
            kind,
            pos: Self::snap(pos),
            label,
        });
        self.touch();
        id
    }

    pub fn remove_component(&mut self, id: u32) {
        self.components.retain(|c| c.id != id);
        self.wires.retain(|w| {
            w.a.pin().map_or(true, |p| p.comp != id) && w.b.pin().map_or(true, |p| p.comp != id)
        });
        self.cleanup_junctions();
        self.touch();
    }

    /// Убрать провода, концы которых ссылаются на несуществующие выводы (например, после
    /// уменьшения числа выводов клавиатуры), и осиротевшие узлы.
    pub fn drop_invalid_wires(&mut self) {
        let before = self.wires.len();
        let old = std::mem::take(&mut self.wires);
        let mut keep: Vec<Wire> = Vec::with_capacity(old.len());
        for w in old {
            if self.endpoint_exists(&w.a) && self.endpoint_exists(&w.b) {
                keep.push(w);
            }
        }
        self.wires = keep;
        self.cleanup_junctions();
        if self.wires.len() != before {
            self.touch();
        }
    }

    /// Удалить узлы, на которые больше не ссылается ни один провод.
    fn cleanup_junctions(&mut self) {
        let mut used = std::collections::HashSet::new();
        for w in &self.wires {
            if let WireEnd::Node(id) = w.a {
                used.insert(id);
            }
            if let WireEnd::Node(id) = w.b {
                used.insert(id);
            }
        }
        self.junctions.retain(|j| used.contains(&j.id));
    }

    pub fn junction(&self, id: u32) -> Option<&Junction> {
        self.junctions.iter().find(|j| j.id == id)
    }

    pub fn junction_mut(&mut self, id: u32) -> Option<&mut Junction> {
        self.junctions.iter_mut().find(|j| j.id == id)
    }

    /// Сколько проводов подключено к узлу.
    pub fn node_degree(&self, id: u32) -> usize {
        self.wires
            .iter()
            .filter(|w| w.a == WireEnd::Node(id) || w.b == WireEnd::Node(id))
            .count()
    }

    /// Добавить узел в точке pos (без привязки к сетке — для узлов на проводах).
    pub fn add_junction_at(&mut self, pos: [f32; 2]) -> u32 {
        let max_existing = self.junctions.iter().map(|j| j.id).max().unwrap_or(0);
        let id = self.next_junction_id.max(max_existing + 1).max(1);
        self.next_junction_id = id + 1;
        self.junctions.push(Junction { id, pos });
        self.touch();
        id
    }

    fn endpoint_exists(&self, e: &WireEnd) -> bool {
        match e {
            WireEnd::Pin(p) => self.pin_tip(p).is_some(),
            WireEnd::Node(id) => self.junction(*id).is_some(),
        }
    }

    /// Точка подключения конца провода (вывод или узел).
    pub fn endpoint_pos(&self, e: &WireEnd) -> Option<[f32; 2]> {
        match e {
            WireEnd::Pin(p) => Some(self.pin_tip(p)?.0),
            WireEnd::Node(id) => Some(self.junction(*id)?.pos),
        }
    }

    pub fn add_wire(&mut self, a: PinRef, b: PinRef) -> bool {
        self.add_wire_between(WireEnd::Pin(a), WireEnd::Pin(b)).is_some()
    }

    /// Добавить провод между выводами и/или узлами. Возвращает индекс провода.
    pub fn add_wire_between(&mut self, a: WireEnd, b: WireEnd) -> Option<usize> {
        if a == b || !self.endpoint_exists(&a) || !self.endpoint_exists(&b) {
            return None;
        }
        if self
            .wires
            .iter()
            .any(|w| (w.a == a && w.b == b) || (w.a == b && w.b == a))
        {
            return None;
        }
        let idx = self.wires.len();
        self.wires.push(Wire {
            a,
            b,
            route: Vec::new(),
        });
        self.touch();
        Some(idx)
    }

    pub fn remove_wire(&mut self, idx: usize) {
        if idx < self.wires.len() {
            self.wires.remove(idx);
            // Если узел остался с двумя проводами (удалили ответвление) — объединяем их обратно.
            self.merge_dangling_junctions();
            self.cleanup_junctions();
            self.touch();
        }
    }

    /// Удалить узел. Если к нему подключены ровно два провода — они объединяются в один;
    /// иначе удаляются все провода, подключённые к узлу.
    pub fn remove_junction(&mut self, id: u32) {
        if self.node_degree(id) == 2 && self.try_merge_junction(id) {
            self.cleanup_junctions();
            self.touch();
            return;
        }
        let attached: Vec<usize> = self
            .wires
            .iter()
            .enumerate()
            .filter(|(_, w)| w.a == WireEnd::Node(id) || w.b == WireEnd::Node(id))
            .map(|(i, _)| i)
            .collect();
        for i in attached.into_iter().rev() {
            self.wires.remove(i);
        }
        self.cleanup_junctions();
        self.touch();
    }

    /// Объединить два провода, сходящихся в узле, в один провод с сохранением формы трассы.
    /// Возвращает false, если объединение невозможно (концы совпадают или уже соединены).
    fn try_merge_junction(&mut self, id: u32) -> bool {
        let attached: Vec<usize> = self
            .wires
            .iter()
            .enumerate()
            .filter(|(_, w)| w.a == WireEnd::Node(id) || w.b == WireEnd::Node(id))
            .map(|(i, _)| i)
            .collect();
        if attached.len() != 2 {
            return false;
        }
        let w1 = self.wires[attached[0]].clone();
        let w2 = self.wires[attached[1]].clone();
        let other = |w: &Wire| {
            if w.a == WireEnd::Node(id) {
                w.b.clone()
            } else {
                w.a.clone()
            }
        };
        let e1 = other(&w1);
        let e2 = other(&w2);
        if e1 == e2
            || e1 == WireEnd::Node(id)
            || e2 == WireEnd::Node(id)
            || !self.endpoint_exists(&e1)
            || !self.endpoint_exists(&e2)
        {
            return false;
        }
        // Между теми же концами уже есть провод — дубликат не создаём.
        let dup = self.wires.iter().enumerate().any(|(i, w)| {
            i != attached[0]
                && i != attached[1]
                && ((w.a == e1 && w.b == e2) || (w.a == e2 && w.b == e1))
        });
        if dup {
            return false;
        }
        // Склеиваем ломаные: e1 → узел → e2.
        let mut pts = self.wire_points(&w1);
        if w1.b == e1 {
            pts.reverse();
        }
        let mut pts2 = self.wire_points(&w2);
        if w2.a == e2 {
            pts2.reverse();
        }
        if pts2.len() > 1 {
            pts.extend_from_slice(&pts2[1..]);
        }
        let route = clean_polyline(pts);
        self.wires.remove(attached[1]);
        self.wires.remove(attached[0]);
        self.wires.push(Wire {
            a: e1,
            b: e2,
            route,
        });
        true
    }

    /// Убрать узлы, оставшиеся после удаления провода с двумя проводами: они снова
    /// объединяются в один провод.
    fn merge_dangling_junctions(&mut self) {
        let mut skip: Vec<u32> = Vec::new();
        loop {
            let candidate = self
                .junctions
                .iter()
                .find(|j| !skip.contains(&j.id) && self.node_degree(j.id) == 2)
                .map(|j| j.id);
            let Some(id) = candidate else { break };
            if !self.try_merge_junction(id) {
                skip.push(id);
            }
        }
    }

    /// Сбросить ручную трассу провода (вернуть автоматическую).
    pub fn reset_wire_route(&mut self, idx: usize) -> bool {
        if let Some(w) = self.wires.get_mut(idx) {
            if !w.route.is_empty() {
                w.route.clear();
                self.touch();
                return true;
            }
        }
        false
    }

    /// Создать узел в точке pos и подключить к нему указанные провода: каждый провод
    /// разрывается в ближайшей к pos точке на две части, сходящиеся в узле.
    pub fn create_junction(&mut self, wires: &[usize], pos: [f32; 2]) -> u32 {
        let id = self.add_junction_at(pos);
        let mut ws = wires.to_vec();
        ws.sort_unstable();
        ws.dedup();
        for wi in ws.into_iter().rev() {
            self.split_wire_with_node(wi, id, pos);
        }
        self.touch();
        id
    }

    /// Разрезать провод в точке pos (проекции на его ломаную), направив обе половины в узел node_id.
    fn split_wire_with_node(&mut self, wire_idx: usize, node_id: u32, pos: [f32; 2]) -> bool {
        let Some(w) = self.wires.get(wire_idx).cloned() else {
            return false;
        };
        if w.a == WireEnd::Node(node_id) || w.b == WireEnd::Node(node_id) {
            return false;
        }
        let pts = self.wire_points(&w);
        if pts.len() < 2 {
            return false;
        }
        // Ближайший сегмент к точке pos
        let (_, mut si, _) = Self::closest_on_polyline(pos, &pts);
        if si + 1 >= pts.len() {
            si = pts.len() - 2;
        }
        let mut r1: Vec<[f32; 2]> = pts[..=si].to_vec();
        r1.push(pos);
        let mut r2: Vec<[f32; 2]> = vec![pos];
        r2.extend_from_slice(&pts[si + 1..]);
        let r1 = clean_polyline(r1);
        let r2 = clean_polyline(r2);
        if r1.len() < 2 || r2.len() < 2 {
            return false;
        }
        self.wires[wire_idx].route = r1;
        self.wires[wire_idx].b = WireEnd::Node(node_id);
        self.wires.push(Wire {
            a: WireEnd::Node(node_id),
            b: w.b,
            route: r2,
        });
        self.touch();
        true
    }

    /// Найти ближайший узел в пределах tol.
    pub fn hit_node(&self, p: [f32; 2], tol: f32) -> Option<u32> {
        let mut best: Option<(f32, u32)> = None;
        for j in &self.junctions {
            let d = ((j.pos[0] - p[0]).powi(2) + (j.pos[1] - p[1]).powi(2)).sqrt();
            if d <= tol && best.map_or(true, |(bd, _)| d < bd) {
                best = Some((d, j.id));
            }
        }
        best.map(|(_, id)| id)
    }

    /// Ближайшая точка на ломаной: (расстояние, индекс сегмента, точка).
    fn closest_on_polyline(p: [f32; 2], pts: &[[f32; 2]]) -> (f32, usize, [f32; 2]) {
        let mut best = (f32::INFINITY, 0usize, p);
        for i in 0..pts.len().saturating_sub(1) {
            let (d, c) = dist_point_seg_proj(p, pts[i], pts[i + 1]);
            if d < best.0 {
                best = (d, i, c);
            }
        }
        best
    }

    /// Ближайший провод и точка на нём в пределах tol (для подключения узла к проводу).
    pub fn wire_closest_point(&self, p: [f32; 2], tol: f32) -> Option<(usize, [f32; 2])> {
        let mut best: Option<(f32, usize, [f32; 2])> = None;
        for (i, w) in self.wires.iter().enumerate() {
            let pts = self.wire_points(w);
            if pts.len() < 2 {
                continue;
            }
            let (d, _, c) = Self::closest_on_polyline(p, &pts);
            if d <= tol && best.map_or(true, |(bd, _, _)| d < bd) {
                best = Some((d, i, c));
            }
        }
        best.map(|(_, i, c)| (i, c))
    }

    /// Все провода, проходящие в пределах tol от точки p (для узла на пересечении).
    pub fn wires_near_point(&self, p: [f32; 2], tol: f32) -> Vec<usize> {
        let mut out = Vec::new();
        for (i, w) in self.wires.iter().enumerate() {
            let pts = self.wire_points(w);
            if pts.len() < 2 {
                continue;
            }
            let (d, _, _) = Self::closest_on_polyline(p, &pts);
            if d <= tol {
                out.push(i);
            }
        }
        out
    }

    /// Ближайший сегмент провода под курсором: (индекс провода, индекс сегмента, расстояние).
    pub fn hit_wire_segment(&self, p: [f32; 2], tol: f32) -> Option<(usize, usize, f32)> {
        let mut best: Option<(f32, usize, usize)> = None;
        for (i, w) in self.wires.iter().enumerate() {
            let pts = self.wire_points(w);
            for s in 0..pts.len().saturating_sub(1) {
                let (d, _) = dist_point_seg_proj(p, pts[s], pts[s + 1]);
                if d <= tol && best.map_or(true, |(bd, _, _)| d < bd) {
                    best = Some((d, i, s));
                }
            }
        }
        best.map(|(d, i, s)| (i, s, d))
    }

    /// Сдвинуть сегмент провода перпендикулярно ему (перемещение провода мышью).
    /// Возвращает новый индекс активного сегмента (после возможной вставки излома).
    pub fn move_wire_segment(
        &mut self,
        wire_idx: usize,
        seg: usize,
        pointer: [f32; 2],
    ) -> Option<usize> {
        let w = self.wires.get(wire_idx)?.clone();
        let pts = self.wire_points(&w);
        let n = pts.len();
        if n < 2 || seg + 1 >= n {
            return None;
        }
        let p = pts[seg];
        let q = pts[seg + 1];
        let horizontal = (p[1] - q[1]).abs() <= (p[0] - q[0]).abs();
        let snapped = Self::snap(pointer);
        let mut newpts: Vec<[f32; 2]>;
        let new_seg: usize;
        if n == 2 {
            // Прямой провод: создаём П-образный выступ
            if horizontal {
                let ny = snapped[1];
                if (ny - p[1]).abs() < 0.5 {
                    return None;
                }
                newpts = vec![pts[0], [pts[0][0], ny], [pts[1][0], ny], pts[1]];
            } else {
                let nx = snapped[0];
                if (nx - p[0]).abs() < 0.5 {
                    return None;
                }
                newpts = vec![pts[0], [nx, pts[0][1]], [nx, pts[1][1]], pts[1]];
            }
            new_seg = 1;
        } else if seg == 0 {
            // Первый сегмент: вставляем излом у начала провода
            if horizontal {
                let ny = snapped[1];
                if (ny - p[1]).abs() < 0.5 {
                    return None;
                }
                newpts = vec![pts[0], [pts[0][0], ny], [pts[1][0], ny]];
                newpts.extend_from_slice(&pts[2..]);
            } else {
                let nx = snapped[0];
                if (nx - p[0]).abs() < 0.5 {
                    return None;
                }
                newpts = vec![pts[0], [nx, pts[0][1]], [nx, pts[1][1]]];
                newpts.extend_from_slice(&pts[2..]);
            }
            new_seg = 1;
        } else if seg == n - 2 {
            // Последний сегмент: вставляем излом у конца провода
            newpts = pts[..n - 2].to_vec();
            if horizontal {
                let ny = snapped[1];
                if (ny - p[1]).abs() < 0.5 {
                    return None;
                }
                newpts.push([pts[n - 2][0], ny]);
                newpts.push([pts[n - 1][0], ny]);
            } else {
                let nx = snapped[0];
                if (nx - p[0]).abs() < 0.5 {
                    return None;
                }
                newpts.push([nx, pts[n - 2][1]]);
                newpts.push([nx, pts[n - 1][1]]);
            }
            newpts.push(pts[n - 1]);
            new_seg = n - 2;
        } else {
            // Внутренний сегмент: сдвигаем перпендикулярно
            newpts = pts.clone();
            if horizontal {
                let ny = snapped[1];
                if (ny - p[1]).abs() < 0.5 {
                    return None;
                }
                newpts[seg][1] = ny;
                newpts[seg + 1][1] = ny;
            } else {
                let nx = snapped[0];
                if (nx - p[0]).abs() < 0.5 {
                    return None;
                }
                newpts[seg][0] = nx;
                newpts[seg + 1][0] = nx;
            }
            new_seg = seg;
        }
        let cleaned = clean_polyline(newpts);
        if cleaned.len() < 2 {
            return None;
        }
        self.wires[wire_idx].route = cleaned;
        self.touch();
        Some(new_seg)
    }

    /// Создать узел в точке pos и разрезать в ней провод wire_idx.
    fn split_wire_at(&mut self, wire_idx: usize, pos: [f32; 2]) -> Option<u32> {
        let id = self.add_junction_at(pos);
        if self.split_wire_with_node(wire_idx, id, pos) {
            Some(id)
        } else {
            self.junctions.retain(|j| j.id != id);
            None
        }
    }

    /// Найти существующий провод, подключённый к концу end, вдоль которого новый провод
    /// (с первым отрезком длины run_len в направлении dir от конца) пошёл бы навстречу:
    /// вернуть провод, позицию стыка и длину перекрытия.
    fn find_trim(&self, end: &WireEnd, dir: [f32; 2], run_len: f32) -> Option<TrimInfo> {
        let p = self.endpoint_pos(end)?;
        let mut best: Option<TrimInfo> = None;
        for (i, w) in self.wires.iter().enumerate() {
            if w.a != *end && w.b != *end {
                continue;
            }
            let mut wp = self.wire_points(w);
            if wp.len() < 2 {
                continue;
            }
            if w.b == *end {
                wp.reverse(); // ориентируем ломаную от конца end наружу
            }
            if dist2(wp[0], p) > 0.5 {
                continue;
            }
            let dw = dist2(wp[0], wp[1]);
            if dw < 0.5 {
                continue;
            }
            let uw = [(wp[1][0] - wp[0][0]) / dw, (wp[1][1] - wp[0][1]) / dw];
            if dir[0] * uw[0] + dir[1] * uw[1] < 0.999 {
                continue; // провод уходит в другую сторону — пересечения нет
            }
            let overlap = run_len.min(dw);
            if overlap < 0.5 || best.as_ref().map_or(false, |b| overlap <= b.overlap + 0.01) {
                continue;
            }
            let pos = [p[0] + dir[0] * overlap, p[1] + dir[1] * overlap];
            let at_far_end = overlap >= dw - 0.5;
            let trim = if at_far_end && wp.len() == 2 {
                // Перекрытие дошло до дальнего конца существующего провода: если там узел —
                // присоединяемся к нему; если вывод — разрезать нечего, вариант не подходит.
                let other = if w.a == *end { &w.b } else { &w.a };
                match other {
                    WireEnd::Node(nid) => Some(Trim::Reuse {
                        node: *nid,
                        pos: wp[1],
                    }),
                    WireEnd::Pin(_) => None,
                }
            } else {
                Some(Trim::Split { wire: i, pos })
            };
            if let Some(trim) = trim {
                let pos = match &trim {
                    Trim::Split { pos, .. } | Trim::Reuse { pos, .. } => *pos,
                };
                best = Some(TrimInfo {
                    trim,
                    overlap,
                    pos,
                });
            }
        }
        best
    }

    /// План автоматического провода: полная автотрасса, обрезанная в местах стыка с уже
    /// подключёнными к её концам проводами (чтобы провода не накладывались без узла).
    /// temp — временная позиция узла-цели (для предпросмотра; to = WireEnd::Node(0)).
    /// Если трасса где-то идёт вдоль существующего провода, она заменяется обходом.
    fn plan_auto_route(
        &self,
        from: &WireEnd,
        to: &WireEnd,
        temp: Option<[f32; 2]>,
    ) -> Option<AutoWirePlan> {
        let pts = self.auto_route(from, to, temp);
        if pts.len() < 2 {
            return None;
        }
        let p0 = self.endpoint_pos(from)?;
        // Курсор в самой точке начала — трассу не строим.
        if let Some(t) = temp {
            if self.endpoint_pos(to).is_none() && dist2(p0, t) < 0.5 {
                return None;
            }
        }
        let p1 = self.endpoint_pos(to).or(temp)?;
        let n = pts.len();
        let d_first = dist2(p0, pts[1]);
        let start_info = if d_first > 0.5 {
            let dir = [(pts[1][0] - p0[0]) / d_first, (pts[1][1] - p0[1]) / d_first];
            self.find_trim(from, dir, d_first)
        } else {
            None
        };
        let d_last = dist2(p1, pts[n - 2]);
        let end_info = if d_last > 0.5 {
            let dir = [(pts[n - 2][0] - p1[0]) / d_last, (pts[n - 2][1] - p1[1]) / d_last];
            self.find_trim(to, dir, d_last)
        } else {
            None
        };
        let start_off = start_info.as_ref().map_or(0.0, |t| t.overlap);
        let end_off = end_info.as_ref().map_or(0.0, |t| t.overlap);
        let total = polyline_len(&pts);
        if total - start_off - end_off <= 0.5 {
            return None;
        }
        if let (Some(a), Some(b)) = (&start_info, &end_info) {
            match (&a.trim, &b.trim) {
                (Trim::Split { wire: wa, .. }, Trim::Split { wire: wb, .. }) if wa == wb => {
                    return None
                }
                (Trim::Reuse { node: na, .. }, Trim::Reuse { node: nb, .. }) if na == nb => {
                    return None
                }
                _ => {}
            }
        }
        let mut route = slice_polyline(&pts, start_off, total - end_off);
        if route.len() < 2 {
            return None;
        }
        if let Some(t) = &start_info {
            route[0] = t.pos;
        }
        if let Some(t) = &end_info {
            let last = route.len() - 1;
            route[last] = t.pos;
        }
        let mut route = clean_polyline(route);
        if route.len() < 2 || dist2(route[0], *route.last().unwrap()) < 0.5 {
            return None;
        }
        let mut manual = start_info.is_some() || end_info.is_some();
        let mut start_trim = start_info.map(|t| t.trim);
        let mut end_trim = end_info.map(|t| t.trim);
        // Линия трассировки не должна совпадать с существующей дорожкой и идти по границе
        // (вплотную к корпусам) модулей: если базовый маршрут это нарушает — прокладываем обход.
        if self.route_conflicts_wires(&route) || self.route_conflicts_bodies(&route) {
            // Сначала пробуем проложить обход с комфортным зазором от выводов и проводов,
            // а в тесном месте — с минимальным.
            let avoid = |a: [f32; 2], b: [f32; 2]| -> Option<Vec<[f32; 2]>> {
                self.route_avoiding(a, b, 14.0, 12.0)
                    .or_else(|| self.route_avoiding(a, b, 9.5, 9.0))
            };
            let s_trim = route[0];
            let t_trim = *route.last().unwrap();
            if let Some(alt) = avoid(s_trim, t_trim) {
                // Обход между точками стыка (если они были) — стыки сохраняются.
                route = alt;
                manual = true;
            } else if let Some(alt) = avoid(p0, p1) {
                // Точки стыка окружены другими проводами — ведём провод от исходных
                // концов напрямую, без стыков, обходя все существующие дорожки.
                route = alt;
                start_trim = None;
                end_trim = None;
                manual = true;
            }
        }
        Some(AutoWirePlan {
            route,
            start: start_trim,
            end: end_trim,
            manual,
        })
    }

    /// Есть ли у ломаной участок, идущий вдоль существующего провода (наложение).
    fn route_conflicts_wires(&self, route: &[[f32; 2]]) -> bool {
        const PARALLEL_EPS: f32 = 5.0;
        for w in &self.wires {
            let wp = self.wire_points(w);
            if wp.len() < 2 {
                continue;
            }
            for a in route.windows(2) {
                for b in wp.windows(2) {
                    if segments_close_parallel(a[0], a[1], b[0], b[1], PARALLEL_EPS) {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Идёт ли ломаная вплотную к корпусам модулей (ближе зазора трассировки) или сквозь них.
    /// Выводы стоят на 20 единиц от корпуса, поэтому концы в точках выводов не мешают.
    fn route_conflicts_bodies(&self, route: &[[f32; 2]]) -> bool {
        let g = TRACE_GAP - 0.5; // ровно зазор трассировки (10) допустим
        for c in &self.components {
            let lay = self.layout(c);
            let (x0, x1) = (c.pos[0] - g, c.pos[0] + lay.w + g);
            let (y0, y1) = (c.pos[1] - g, c.pos[1] + lay.h + g);
            for s in route.windows(2) {
                let (p, q) = (s[0], s[1]);
                let hit = if (p[1] - q[1]).abs() < 0.5 {
                    p[1] > y0 && p[1] < y1 && p[0].min(q[0]) < x1 && p[0].max(q[0]) > x0
                } else if (p[0] - q[0]).abs() < 0.5 {
                    p[0] > x0 && p[0] < x1 && p[1].min(q[1]) < y1 && p[1].max(q[1]) > y0
                } else {
                    false
                };
                if hit {
                    return true;
                }
            }
        }
        false
    }

    /// Проложить ортогональную трассу между точками s и t по сетке так, чтобы она не
    /// совпадала с существующими проводами, обходила корпуса, чужие выводы, узлы и изгибы
    /// проводов. Пересечения под прямым углом разрешены. None — путь не найден.
    fn route_avoiding(
        &self,
        s: [f32; 2],
        t: [f32; 2],
        clear_pin: f32,
        clear_pt: f32,
    ) -> Option<Vec<[f32; 2]>> {
        if dist2(s, t) < 0.5 {
            return None;
        }
        // Границы области трассировки.
        let mut min_x = s[0].min(t[0]);
        let mut max_x = s[0].max(t[0]);
        let mut min_y = s[1].min(t[1]);
        let mut max_y = s[1].max(t[1]);
        let mut add = |p: [f32; 2]| {
            min_x = min_x.min(p[0]);
            max_x = max_x.max(p[0]);
            min_y = min_y.min(p[1]);
            max_y = max_y.max(p[1]);
        };
        let mut bodies: Vec<(f32, f32, f32, f32)> = Vec::new();
        for c in &self.components {
            let lay = self.layout(c);
            let (x0, y0, x1, y1) = (c.pos[0], c.pos[1], c.pos[0] + lay.w, c.pos[1] + lay.h);
            add([x0, y0]);
            add([x1, y1]);
            // Зазор от корпуса — как между линиями трассировки.
            bodies.push((
                x0 - TRACE_GAP,
                x1 + TRACE_GAP,
                y0 - TRACE_GAP,
                y1 + TRACE_GAP,
            ));
        }
        // Участки существующих проводов и штырей выводов: (координата, начало, конец).
        let mut h_obs: Vec<(f32, f32, f32)> = Vec::new();
        let mut v_obs: Vec<(f32, f32, f32)> = Vec::new();
        let mut add_seg = |p: [f32; 2], q: [f32; 2]| {
            if (p[1] - q[1]).abs() < 0.5 && (p[0] - q[0]).abs() > 0.01 {
                h_obs.push((p[1], p[0].min(q[0]), p[0].max(q[0])));
            } else if (p[0] - q[0]).abs() < 0.5 && (p[1] - q[1]).abs() > 0.01 {
                v_obs.push((p[0], p[1].min(q[1]), p[1].max(q[1])));
            }
        };
        for w in &self.wires {
            let wp = self.wire_points(w);
            for seg in wp.windows(2) {
                add_seg(seg[0], seg[1]);
                add(seg[0]);
            }
        }
        // Точки, через которые нельзя проходить: чужие выводы (с большим зазором),
        // их штыри, узлы и изломы проводов.
        let mut blocked_pins: Vec<[f32; 2]> = Vec::new();
        let mut blocked: Vec<[f32; 2]> = Vec::new();
        for c in &self.components {
            let lay = self.layout(c);
            for pg in &lay.pins {
                let tip = [c.pos[0] + pg.x, c.pos[1] + pg.y];
                let stub_end = [tip[0] - pg.dx * PIN_STUB, tip[1] - pg.dy * PIN_STUB];
                add_seg(tip, stub_end);
                add(tip);
                if dist2(tip, s) > 0.5 && dist2(tip, t) > 0.5 {
                    blocked_pins.push(tip);
                }
                // середина штыря вывода — сквозь неё провод не проводим
                let mid = [(tip[0] + stub_end[0]) * 0.5, (tip[1] + stub_end[1]) * 0.5];
                blocked.push(mid);
            }
        }
        for j in &self.junctions {
            add(j.pos);
            if dist2(j.pos, s) > 0.5 && dist2(j.pos, t) > 0.5 {
                blocked.push(j.pos);
            }
        }
        for w in &self.wires {
            let wp = self.wire_points(w);
            for (k, p) in wp.iter().enumerate() {
                if k > 0 && k + 1 < wp.len() && dist2(*p, s) > 0.5 && dist2(*p, t) > 0.5 {
                    blocked.push(*p);
                }
            }
        }
        // Сетка: линии с шагом полшага сетки плюс точные координаты концов.
        const STEP: f32 = GRID * 0.5;
        let grid_lines = |lo: f32, hi: f32, extra0: f32, extra1: f32| -> Vec<f32> {
            let mut v: Vec<f32> = Vec::new();
            let mut x = ((lo - 30.0) / STEP).floor() * STEP;
            let end = ((hi + 30.0) / STEP).ceil() * STEP;
            while x <= end + 0.01 {
                v.push(x);
                x += STEP;
            }
            v.push(extra0);
            v.push(extra1);
            v.sort_by(|a, b| a.partial_cmp(b).unwrap());
            v.dedup_by(|a, b| (*a - *b).abs() < 0.01);
            v
        };
        let xs = grid_lines(min_x, max_x, s[0], t[0]);
        let ys = grid_lines(min_y, max_y, s[1], t[1]);
        let nx = xs.len();
        let ny = ys.len();
        let find_x = |v: f32| -> Option<usize> { xs.iter().position(|u| (*u - v).abs() < 0.01) };
        let find_y = |v: f32| -> Option<usize> { ys.iter().position(|u| (*u - v).abs() < 0.01) };
        let si = find_x(s[0])?;
        let sj = find_y(s[1])?;
        let ti = find_x(t[0])?;
        let tj = find_y(t[1])?;

        // Нельзя идти вдоль существующих проводов/штырей и сквозь корпуса (с зазором).
        const CLEAR: f32 = 9.5;
        let h_blocked = |x1: f32, x2: f32, y: f32| -> bool {
            let (lo, hi) = (x1.min(x2), x1.max(x2));
            for &(bx0, bx1, by0, by1) in &bodies {
                if y > by0 && y < by1 && hi > bx0 && lo < bx1 {
                    return true;
                }
            }
            for &(wy, wx1, wx2) in &h_obs {
                if (y - wy).abs() < CLEAR && hi.min(wx2) - lo.max(wx1) > 0.5 {
                    return true;
                }
            }
            false
        };
        let v_blocked = |x: f32, y1: f32, y2: f32| -> bool {
            let (lo, hi) = (y1.min(y2), y1.max(y2));
            for &(bx0, bx1, by0, by1) in &bodies {
                if x > bx0 && x < bx1 && hi > by0 && lo < by1 {
                    return true;
                }
            }
            for &(wx, wy1, wy2) in &v_obs {
                if (x - wx).abs() < CLEAR && hi.min(wy2) - lo.max(wy1) > 0.5 {
                    return true;
                }
            }
            false
        };
        // Вершины сетки ближе зазора к чужим выводам/узлам/изломам запрещены
        // (чтобы трасса не проходила вплотную к контактным точкам и не задевала их).
        let cp2 = clear_pin * clear_pin;
        let ct2 = clear_pt * clear_pt;
        let pt_blocked = |x: f32, y: f32| -> bool {
            blocked_pins
                .iter()
                .any(|p| (p[0] - x).powi(2) + (p[1] - y).powi(2) < cp2)
                || blocked
                    .iter()
                    .any(|p| (p[0] - x).powi(2) + (p[1] - y).powi(2) < ct2)
        };

        // A* по состояниям (вершина сетки, ориентация последнего шага).
        const BEND: i32 = 80; // штраф за изгиб (в единицах 0.1 мм)
        let heur = |ix: usize, iy: usize| -> i32 {
            (((xs[ix] - t[0]).abs() + (ys[iy] - t[1]).abs()) * 10.0).round() as i32
        };
        let sid = |ix: usize, iy: usize, o: usize| ((iy * nx + ix) * 2 + o) as u32;
        let n_states = nx * ny * 2;
        let mut gdist = vec![i32::MAX; n_states];
        let mut prev = vec![u32::MAX; n_states];
        let mut heap: BinaryHeap<Reverse<(i32, u32)>> = BinaryHeap::new();
        for o in 0..2 {
            let st = sid(si, sj, o) as usize;
            gdist[st] = 0;
            heap.push(Reverse((heur(si, sj), st as u32)));
        }
        let mut goal: Option<usize> = None;
        while let Some(Reverse((f, st_u))) = heap.pop() {
            let st = st_u as usize;
            let g = gdist[st];
            let o = st & 1;
            let cell = st / 2;
            let ix = cell % nx;
            let iy = cell / nx;
            if f > g + heur(ix, iy) {
                continue; // устаревшая запись в очереди
            }
            if ix == ti && iy == tj {
                goal = Some(st);
                break;
            }
            let mut cands: [(usize, usize, usize, f32, i32); 4] = [(0, 0, 0, 0.0, 0); 4];
            let mut nc = 0;
            if o == 0 {
                if ix > 0 {
                    cands[nc] = (ix - 1, iy, 0, xs[ix] - xs[ix - 1], 0);
                    nc += 1;
                }
                if ix + 1 < nx {
                    cands[nc] = (ix + 1, iy, 0, xs[ix + 1] - xs[ix], 0);
                    nc += 1;
                }
                if iy > 0 {
                    cands[nc] = (ix, iy - 1, 1, ys[iy] - ys[iy - 1], BEND);
                    nc += 1;
                }
                if iy + 1 < ny {
                    cands[nc] = (ix, iy + 1, 1, ys[iy + 1] - ys[iy], BEND);
                    nc += 1;
                }
            } else {
                if iy > 0 {
                    cands[nc] = (ix, iy - 1, 1, ys[iy] - ys[iy - 1], 0);
                    nc += 1;
                }
                if iy + 1 < ny {
                    cands[nc] = (ix, iy + 1, 1, ys[iy + 1] - ys[iy], 0);
                    nc += 1;
                }
                if ix > 0 {
                    cands[nc] = (ix - 1, iy, 0, xs[ix] - xs[ix - 1], BEND);
                    nc += 1;
                }
                if ix + 1 < nx {
                    cands[nc] = (ix + 1, iy, 0, xs[ix + 1] - xs[ix], BEND);
                    nc += 1;
                }
            }
            for &(nix, niy, no, len, bend) in &cands[..nc] {
                let edge_ok = if no == 0 {
                    !h_blocked(xs[ix], xs[nix], ys[iy])
                } else {
                    !v_blocked(xs[ix], ys[iy], ys[niy])
                };
                if !edge_ok {
                    continue;
                }
                let nst = sid(nix, niy, no) as usize;
                let is_goal = nix == ti && niy == tj;
                if !is_goal && pt_blocked(xs[nix], ys[niy]) {
                    continue;
                }
                let ng = g + (len * 10.0).round() as i32 + bend;
                if ng < gdist[nst] {
                    gdist[nst] = ng;
                    prev[nst] = st_u;
                    heap.push(Reverse((ng + heur(nix, niy), nst as u32)));
                }
            }
        }
        let goal = goal?;
        // Восстановление пути.
        let mut cells: Vec<(usize, usize)> = Vec::new();
        let mut cur = goal as u32;
        while cur != u32::MAX {
            let st = cur as usize;
            let cell = st / 2;
            cells.push((cell % nx, cell / nx));
            cur = prev[st];
        }
        cells.reverse();
        let mut pts: Vec<[f32; 2]> = cells.iter().map(|(ix, iy)| [xs[*ix], ys[*iy]]).collect();
        if pts.is_empty() {
            return None;
        }
        pts[0] = s;
        let last = pts.len() - 1;
        pts[last] = t;
        let pts = clean_polyline(pts);
        if pts.len() < 2 {
            None
        } else {
            Some(pts)
        }
    }

    /// Соединены ли два конца проводами и узлами (обход по схеме).
    pub fn endpoints_connected(&self, a: &WireEnd, b: &WireEnd) -> bool {
        if a == b {
            return true;
        }
        let mut seen_pins: HashSet<PinRef> = HashSet::new();
        let mut seen_nodes: HashSet<u32> = HashSet::new();
        let mut stack: Vec<WireEnd> = vec![a.clone()];
        while let Some(e) = stack.pop() {
            match &e {
                WireEnd::Pin(p) => {
                    if !seen_pins.insert(*p) {
                        continue;
                    }
                }
                WireEnd::Node(n) => {
                    if !seen_nodes.insert(*n) {
                        continue;
                    }
                }
            }
            for w in &self.wires {
                let other = if w.a == e {
                    Some(&w.b)
                } else if w.b == e {
                    Some(&w.a)
                } else {
                    None
                };
                let Some(o) = other else { continue };
                if o == b {
                    return true;
                }
                stack.push(o.clone());
            }
        }
        false
    }

    /// Добавить провод с автоматической трассой между выводами и/или узлами.
    /// Если конец провода — вывод или узел, к которому уже подключены провода, и новая трасса
    /// пошла бы вдоль одного из них, провод не накладывается на существующий, а стыкуется с
    /// ним в месте первого касания: там создаётся узел (жирная точка).
    /// Если концы уже соединены (провод-дубликат или петля), возвращает None.
    pub fn add_wire_auto(&mut self, from: WireEnd, to: WireEnd) -> Option<usize> {
        if self.endpoints_connected(&from, &to) {
            return None;
        }
        let plan = self.plan_auto_route(&from, &to, None)?;
        let start_is_split = matches!(plan.start, Some(Trim::Split { .. }));
        let end_is_split = matches!(plan.end, Some(Trim::Split { .. }));
        if !start_is_split && !end_is_split {
            // Оба конца после стыковки — существующие выводы/узлы: проверяем дубликат
            // до каких-либо изменений.
            let s = match &plan.start {
                Some(Trim::Reuse { node, .. }) => WireEnd::Node(*node),
                _ => from.clone(),
            };
            let e = match &plan.end {
                Some(Trim::Reuse { node, .. }) => WireEnd::Node(*node),
                _ => to.clone(),
            };
            if s == e
                || self
                    .wires
                    .iter()
                    .any(|w| (w.a == s && w.b == e) || (w.a == e && w.b == s))
            {
                return None;
            }
        }
        let mut created: Vec<u32> = Vec::new();
        let new_start = match &plan.start {
            Some(Trim::Reuse { node, .. }) => WireEnd::Node(*node),
            Some(Trim::Split { wire, pos }) => match self.split_wire_at(*wire, *pos) {
                Some(id) => {
                    created.push(id);
                    WireEnd::Node(id)
                }
                None => return None,
            },
            None => from.clone(),
        };
        let new_end = match &plan.end {
            Some(Trim::Reuse { node, .. }) => WireEnd::Node(*node),
            Some(Trim::Split { wire, pos }) => match self.split_wire_at(*wire, *pos) {
                Some(id) => {
                    created.push(id);
                    WireEnd::Node(id)
                }
                None => {
                    for n in created.into_iter().rev() {
                        self.remove_junction(n);
                    }
                    return None;
                }
            },
            None => to.clone(),
        };
        let idx = match self.add_wire_between(new_start, new_end) {
            Some(i) => i,
            None => {
                for n in created.into_iter().rev() {
                    self.remove_junction(n);
                }
                return None;
            }
        };
        if plan.manual {
            self.wires[idx].route = plan.route;
            self.touch();
        }
        Some(idx)
    }

    /// Предпросмотр автоматического провода с учётом будущих стыков (узлов) и обхода
    /// существующих проводов. temp — позиция будущего узла (to = WireEnd::Node(0)):
    /// стык с проводом или точка под курсором. Если трассы нет (например, курсор в точке
    /// начала) — возвращается пустой предпросмотр.
    pub fn preview_wire(&self, from: &WireEnd, to: &WireEnd, temp: Option<[f32; 2]>) -> WirePreview {
        let end_is_node = matches!(to, WireEnd::Node(_));
        match self.plan_auto_route(from, to, temp) {
            Some(plan) => WirePreview {
                pts: plan.route,
                start_node: plan.start.is_some(),
                end_node: plan.end.is_some() || end_is_node,
            },
            None => WirePreview {
                pts: Vec::new(),
                start_node: false,
                end_node: end_is_node,
            },
        }
    }

    /// Точка подключения и наружное направление вывода в логических координатах.
    pub fn pin_tip(&self, r: &PinRef) -> Option<([f32; 2], [f32; 2])> {
        let c = self.comp(r.comp)?;
        let lay = self.layout(c);
        let p = lay.pins.get(r.pin)?;
        Some(([c.pos[0] + p.x, c.pos[1] + p.y], [p.dx, p.dy]))
    }

    /// Ломаная линия провода: ручная трасса или автоматическая ортогональная маршрутизация.
    pub fn wire_points(&self, w: &Wire) -> Vec<[f32; 2]> {
        if w.route.len() >= 2 {
            let (Some(pa), Some(pb)) = (self.endpoint_pos(&w.a), self.endpoint_pos(&w.b)) else {
                return Vec::new();
            };
            return Self::adjusted_route(&w.route, pa, pb);
        }
        self.auto_route(&w.a, &w.b, None)
    }

    /// Предпросмотр автоматической трассы будущего провода (temp_node_pos — позиция создаваемого узла).
    pub fn preview_route(
        &self,
        from: &WireEnd,
        to: &WireEnd,
        temp_node_pos: Option<[f32; 2]>,
    ) -> Vec<[f32; 2]> {
        self.auto_route(from, to, temp_node_pos)
    }

    /// Подстроить ручную трассу под сместившиеся концы (выводы/узлы), сохраняя ортогональность.
    fn adjusted_route(route: &[[f32; 2]], pa: [f32; 2], pb: [f32; 2]) -> Vec<[f32; 2]> {
        let mut pts = route.to_vec();
        let n = pts.len();
        if n < 2 {
            return pts;
        }
        let aligned = (pa[1] - pb[1]).abs() < 0.5 || (pa[0] - pb[0]).abs() < 0.5;
        if n == 2 {
            // Прямой отрезок: при смещении концов достраиваем Г-образный излом.
            if aligned {
                return clean_polyline(vec![pa, pb]);
            }
            let old_h = (pts[1][1] - pts[0][1]).abs() < 0.5;
            let old_v = (pts[1][0] - pts[0][0]).abs() < 0.5;
            if old_v && !old_h {
                return clean_polyline(vec![pa, [pa[0], pb[1]], pb]);
            }
            return clean_polyline(vec![pa, [pb[0], pa[1]], pb]);
        }
        let old_a = pts[0];
        let old_b = pts[n - 1];
        let first_h = (pts[1][1] - old_a[1]).abs() < 0.5;
        let first_v = (pts[1][0] - old_a[0]).abs() < 0.5;
        let last_h = (pts[n - 2][1] - old_b[1]).abs() < 0.5;
        let last_v = (pts[n - 2][0] - old_b[0]).abs() < 0.5;
        if n == 3 && ((first_h && last_h) || (first_v && last_v)) {
            // Прямая из трёх точек: при смещении концов получаем Г-образную трассу.
            if aligned {
                return clean_polyline(vec![pa, pb]);
            }
            if first_h && last_h {
                return clean_polyline(vec![pa, [pb[0], pa[1]], pb]);
            }
            return clean_polyline(vec![pa, [pa[0], pb[1]], pb]);
        }
        if first_h {
            pts[1][1] = pa[1];
        } else if first_v {
            pts[1][0] = pa[0];
        }
        if last_h {
            pts[n - 2][1] = pb[1];
        } else if last_v {
            pts[n - 2][0] = pb[0];
        }
        pts[0] = pa;
        pts[n - 1] = pb;
        clean_polyline(pts)
    }

    fn auto_route(&self, a: &WireEnd, b: &WireEnd, temp: Option<[f32; 2]>) -> Vec<[f32; 2]> {
        let ga = self.end_geom(a, temp);
        let gb = self.end_geom(b, temp);
        match (ga, gb) {
            (Some(EndGeom::Pin(pa)), Some(EndGeom::Pin(pb))) => self.route_pin_pin(&pa, &pb),
            (Some(EndGeom::Pin(pa)), Some(EndGeom::Node(pb))) => pin_to_node(&pa, pb),
            (Some(EndGeom::Node(pa)), Some(EndGeom::Pin(pb))) => {
                let mut v = pin_to_node(&pb, pa);
                v.reverse();
                v
            }
            (Some(EndGeom::Node(pa)), Some(EndGeom::Node(pb))) => node_to_node(pa, pb),
            _ => Vec::new(),
        }
    }

    fn end_geom(&self, e: &WireEnd, temp: Option<[f32; 2]>) -> Option<EndGeom> {
        match e {
            WireEnd::Pin(p) => {
                let (tip, dir) = self.pin_tip(p)?;
                let c = self.comp(p.comp)?;
                let lay = self.layout(c);
                Some(EndGeom::Pin(PinEnd {
                    tip,
                    dir,
                    comp: p.comp,
                    pin: p.pin,
                    body: (c.pos[0], c.pos[0] + lay.w, c.pos[1], c.pos[1] + lay.h),
                }))
            }
            WireEnd::Node(id) => {
                let pos = match self.junction(*id) {
                    Some(j) => j.pos,
                    None => temp?,
                };
                Some(EndGeom::Node(pos))
            }
        }
    }

    /// Автоматическая трассировка между двумя выводами (обход корпусов, каналы, коридоры).
    fn route_pin_pin(&self, pa: &PinEnd, pb: &PinEnd) -> Vec<[f32; 2]> {
        let a = pa.tip;
        let ad = pa.dir;
        let b = pb.tip;
        let bd = pb.dir;
        let a_body = pa.body;
        let b_body = pb.body;
        let st = 18.0;
        let p1 = [a[0] + ad[0] * st, a[1] + ad[1] * st];
        let p2 = [b[0] + bd[0] * st, b[1] + bd[1] * st];
        let sa = if ad[0] < 0.0 { -1.0f32 } else { 1.0f32 };
        let sb = if bd[0] < 0.0 { -1.0f32 } else { 1.0f32 };
        let stag = (pa.pin % 5) as f32;
        let mut pts: Vec<[f32; 2]> = vec![a, p1];

        if sa != sb {
            // Выводы направлены в разные стороны.
            let facing = sa * (p2[0] - p1[0]) > 0.0;
            if facing && (p2[0] - p1[0]) * sa >= 8.0 {
                // Выводы смотрят навстречу друг другу — канал в зазоре между корпусами.
                let off = ((pa.pin % 3) as f32 - 1.0) * 8.0;
                let (lo, hi) = if p1[0] < p2[0] {
                    (p1[0] + 4.0, p2[0] - 4.0)
                } else {
                    (p2[0] + 4.0, p1[0] - 4.0)
                };
                let mx = ((p1[0] + p2[0]) * 0.5 + off).clamp(lo, hi);
                pts.push([mx, p1[1]]);
                pts.push([mx, p2[1]]);
            } else {
                // Выводы «спиной друг к другу» — обходим сверху или снизу схемы.
                let top = self
                    .components
                    .iter()
                    .map(|c| c.pos[1])
                    .fold(f32::INFINITY, f32::min)
                    - 28.0;
                let bottom = self
                    .components
                    .iter()
                    .map(|c| c.pos[1] + self.layout(c).h)
                    .fold(f32::NEG_INFINITY, f32::max)
                    + 16.0;
                let d_top = (p1[1] - top).abs() + (p2[1] - top).abs();
                let d_bot = (p1[1] - bottom).abs() + (p2[1] - bottom).abs();
                // Свой «коридор» для каждого провода, чтобы обходные трассы разных цепей не накладывались.
                let hash = pa
                    .comp
                    .wrapping_mul(3)
                    .wrapping_add(pa.pin as u32 * 5)
                    .wrapping_add(pb.comp.wrapping_mul(7))
                    .wrapping_add(pb.pin as u32 * 11)
                    % 4;
                let extra = hash as f32 * 7.0;
                let lane = if d_top <= d_bot {
                    top - extra
                } else {
                    bottom + extra
                };
                let x1 = p1[0] + sa * 14.0;
                let x2 = p2[0] + sb * 14.0;
                pts.push([x1, p1[1]]);
                pts.push([x1, lane]);
                pts.push([x2, lane]);
                pts.push([x2, p2[1]]);
            }
        } else if sa < 0.0 {
            // Оба вывода смотрят влево. Внешний вывод — у левого корпуса, внутренний — у правого.
            let (outer_is_a, p_out, p_in, left_body, inner_y) = if a[0] <= b[0] {
                (true, p1, p2, a_body, p2[1])
            } else {
                (false, p2, p1, b_body, p1[1])
            };
            let cx = p_out[0] - 5.0 - stag * 7.0;
            let mut mid: Vec<[f32; 2]> = Vec::new();
            if inner_y > left_body.2 && inner_y < left_body.3 {
                // Прямая горизонталь пересекла бы левый корпус — обходим его сверху или снизу.
                let lane = if inner_y - left_body.2 < left_body.3 - inner_y {
                    left_body.2 - 22.0
                } else {
                    left_body.3 + 22.0
                };
                mid.push([cx, p_out[1]]);
                mid.push([cx, lane]);
                mid.push([p_in[0], lane]);
                mid.push([p_in[0], inner_y]);
            } else {
                mid.push([cx, p_out[1]]);
                mid.push([cx, inner_y]);
            }
            if outer_is_a {
                pts.push(p_out);
                pts.extend(mid);
                pts.push(p_in);
            } else {
                pts.push(p_in);
                pts.extend(mid.into_iter().rev());
                pts.push(p_out);
            }
        } else {
            // Оба вывода смотрят вправо. Внутренний вывод — у левого корпуса, внешний — у правого.
            let (inner_is_a, p_in, p_out, right_body, inner_y) = if a[0] <= b[0] {
                (true, p1, p2, b_body, p1[1])
            } else {
                (false, p2, p1, a_body, p2[1])
            };
            let cx = p_out[0] + 5.0 + stag * 7.0;
            let mut mid: Vec<[f32; 2]> = Vec::new();
            if inner_y > right_body.2 && inner_y < right_body.3 {
                let lane = if inner_y - right_body.2 < right_body.3 - inner_y {
                    right_body.2 - 22.0
                } else {
                    right_body.3 + 22.0
                };
                mid.push([p_in[0], lane]);
                mid.push([cx, lane]);
                mid.push([cx, p_out[1]]);
            } else {
                mid.push([cx, inner_y]);
                mid.push([cx, p_out[1]]);
            }
            if inner_is_a {
                pts.push(p_in);
                pts.extend(mid);
                pts.push(p_out);
            } else {
                pts.push(p_out);
                pts.extend(mid.into_iter().rev());
                pts.push(p_in);
            }
        }

        pts.push(p2);
        pts.push(b);
        clean_polyline(pts)
    }


    pub fn comp_rect(&self, c: &Component) -> [f32; 4] {
        let lay = self.layout(c);
        [c.pos[0], c.pos[1], lay.w, lay.h]
    }

    /// Найти ближайший вывод в пределах tol (логические единицы).
    pub fn hit_pin(&self, p: [f32; 2], tol: f32) -> Option<PinRef> {
        let mut best: Option<(f32, PinRef)> = None;
        for c in &self.components {
            let lay = self.layout(c);
            for (i, pg) in lay.pins.iter().enumerate() {
                let x = c.pos[0] + pg.x;
                let y = c.pos[1] + pg.y;
                let d = ((x - p[0]).powi(2) + (y - p[1]).powi(2)).sqrt();
                if d <= tol && best.map_or(true, |(bd, _)| d < bd) {
                    best = Some((d, PinRef { comp: c.id, pin: i }));
                }
            }
        }
        best.map(|(_, r)| r)
    }

    /// Компонент под курсором (по корпусу), с учётом порядка отрисовки (сверху — последние).
    pub fn comp_at(&self, p: [f32; 2]) -> Option<u32> {
        for c in self.components.iter().rev() {
            let [x, y, w, h] = self.comp_rect(c);
            if p[0] >= x && p[0] <= x + w && p[1] >= y && p[1] <= y + h {
                return Some(c.id);
            }
        }
        None
    }

    pub fn wire_at(&self, p: [f32; 2], tol: f32) -> Option<usize> {
        let mut best: Option<(f32, usize)> = None;
        for (i, w) in self.wires.iter().enumerate() {
            let pts = self.wire_points(w);
            for seg in pts.windows(2) {
                let d = dist_point_seg(p, seg[0], seg[1]);
                if d <= tol && best.map_or(true, |(bd, _)| d < bd) {
                    best = Some((d, i));
                }
            }
        }
        best.map(|(_, i)| i)
    }

    /// Габариты компонента с учётом выводов (логические координаты).
    pub fn bounds_of(&self, id: u32) -> Option<[f32; 4]> {
        let c = self.comp(id)?;
        Some(self.comp_bounds(c))
    }

    fn comp_bounds(&self, c: &Component) -> [f32; 4] {
        let lay = self.layout(c);
        let mut minx = c.pos[0];
        let mut miny = c.pos[1];
        let mut maxx = c.pos[0] + lay.w;
        let mut maxy = c.pos[1] + lay.h;
        for p in &lay.pins {
            minx = minx.min(c.pos[0] + p.x);
            maxx = maxx.max(c.pos[0] + p.x);
            miny = miny.min(c.pos[1] + p.y);
            maxy = maxy.max(c.pos[1] + p.y);
        }
        [minx, miny, maxx, maxy]
    }

    /// Общие габариты схемы [minx, miny, maxx, maxy]; None для пустой схемы.
    pub fn overall_bounds(&self) -> Option<[f32; 4]> {
        let mut r: Option<[f32; 4]> = None;
        let mut add_point = |p: [f32; 2]| match &mut r {
            Some(b) => {
                b[0] = b[0].min(p[0]);
                b[1] = b[1].min(p[1]);
                b[2] = b[2].max(p[0]);
                b[3] = b[3].max(p[1]);
            }
            None => r = Some([p[0], p[1], p[0], p[1]]),
        };
        for c in &self.components {
            let b = self.comp_bounds(c);
            add_point([b[0], b[1]]);
            add_point([b[2], b[3]]);
        }
        for w in &self.wires {
            for p in self.wire_points(w) {
                add_point(p);
            }
        }
        for j in &self.junctions {
            add_point(j.pos);
        }
        r
    }

    /// Удалить все провода, связанные с компонентом, и сам компонент.
    pub fn remove_custom_def(&mut self, name: &str) -> bool {
        let before = self.custom_defs.len();
        self.custom_defs.retain(|d| d.name != name);
        if self.custom_defs.len() == before {
            return false;
        }
        let ids: Vec<u32> = self
            .components
            .iter()
            .filter(|c| matches!(&c.kind, CompKind::Custom { def } if def == name))
            .map(|c| c.id)
            .collect();
        for id in ids {
            self.remove_component(id);
        }
        self.touch();
        true
    }
}

#[derive(Clone, Copy)]
struct PinEnd {
    tip: [f32; 2],
    dir: [f32; 2],
    comp: u32,
    pin: usize,
    body: (f32, f32, f32, f32),
}

enum EndGeom {
    Pin(PinEnd),
    Node([f32; 2]),
}

/// Трасса от вывода к узлу: короткий вывод наружу, затем Г-образный поворот к узлу.
/// Если узел находится позади вывода и обратный ход упирается в корпус своего компонента,
/// трасса обходит корпус сверху или снизу.
fn pin_to_node(pe: &PinEnd, node: [f32; 2]) -> Vec<[f32; 2]> {
    let st = 18.0;
    let esc = [pe.tip[0] + pe.dir[0] * st, pe.tip[1] + pe.dir[1] * st];
    let dx = pe.dir[0];
    let ahead = (node[0] - pe.tip[0]) * dx > st + 0.5;
    let same_y = (node[1] - esc[1]).abs() < 0.5;
    let same_x = (node[0] - esc[0]).abs() < 0.5;
    let lane_for = |node_y: f32| {
        let (_, _, by0, by1) = pe.body;
        if (node_y - by0).abs() <= (by1 - node_y).abs() {
            by0 - 22.0
        } else {
            by1 + 22.0
        }
    };
    let mut v = vec![pe.tip, esc];
    if same_x || (same_y && ahead) {
        // узел на одной линии с выводом впереди (или по вертикали от выноса)
    } else if ahead {
        v.push([node[0], esc[1]]);
    } else if !same_y {
        v.push([esc[0], node[1]]);
    } else {
        // узел на той же линии, но позади вывода — обходим корпус компонента
        let lane = lane_for(node[1]);
        v.push([esc[0], lane]);
        v.push([node[0], lane]);
    }
    v.push(node);
    let route = clean_polyline(v);
    if ahead || same_x || same_y {
        return route;
    }
    // Узел позади вывода: если обратный ход пересекает корпус своего компонента,
    // обходим корпус через ближайшую к узлу сторону (сверху или снизу).
    let (bx0, bx1, by0, by1) = pe.body;
    let behind_body = (dx > 0.0 && node[0] < bx0 - 0.5) || (dx < 0.0 && node[0] > bx1 + 0.5);
    let inside_rows = node[1] > by0 + 0.5 && node[1] < by1 - 0.5;
    if !behind_body || !inside_rows {
        return route;
    }
    let lane = lane_for(node[1]);
    clean_polyline(vec![
        pe.tip,
        esc,
        [esc[0], lane],
        [node[0], lane],
        node,
    ])
}

/// Трасса между двумя узлами: прямой отрезок или Г-образная ломаная.
fn node_to_node(a: [f32; 2], b: [f32; 2]) -> Vec<[f32; 2]> {
    let dx = (b[0] - a[0]).abs();
    let dy = (b[1] - a[1]).abs();
    let v = if dx < 0.5 || dy < 0.5 {
        vec![a, b]
    } else if dx >= dy {
        vec![a, [b[0], a[1]], b]
    } else {
        vec![a, [a[0], b[1]], b]
    };
    clean_polyline(v)
}

/// Убрать совпадающие и коллинеарные промежуточные точки ломаной.
fn clean_polyline(mut pts: Vec<[f32; 2]>) -> Vec<[f32; 2]> {
    let mut out: Vec<[f32; 2]> = Vec::with_capacity(pts.len());
    for p in pts.drain(..) {
        if out
            .last()
            .map_or(true, |q| (q[0] - p[0]).abs() > 0.05 || (q[1] - p[1]).abs() > 0.05)
        {
            out.push(p);
        }
    }
    let mut i = 1;
    while out.len() > 2 && i + 1 < out.len() {
        let (a0, a1, a2) = (out[i - 1], out[i], out[i + 1]);
        let col_x = (a0[0] - a1[0]).abs() < 0.05 && (a1[0] - a2[0]).abs() < 0.05;
        let col_y = (a0[1] - a1[1]).abs() < 0.05 && (a1[1] - a2[1]).abs() < 0.05;
        if col_x || col_y {
            out.remove(i);
        } else {
            i += 1;
        }
    }
    out
}

/// Ближайшая точка на отрезке: (расстояние от p до отрезка, точка на отрезке).
pub fn dist_point_seg_proj(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> (f32, [f32; 2]) {
    let vx = b[0] - a[0];
    let vy = b[1] - a[1];
    let wx = p[0] - a[0];
    let wy = p[1] - a[1];
    let len2 = vx * vx + vy * vy;
    let t = if len2 > 1e-9 {
        ((wx * vx + wy * vy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let c = [a[0] + vx * t, a[1] + vy * t];
    let dx = p[0] - c[0];
    let dy = p[1] - c[1];
    ((dx * dx + dy * dy).sqrt(), c)
}

/// Расстояние от точки до отрезка.
pub fn dist_point_seg(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    dist_point_seg_proj(p, a, b).0
}

fn dist2(a: [f32; 2], b: [f32; 2]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

fn polyline_len(pts: &[[f32; 2]]) -> f32 {
    pts.windows(2).map(|w| dist2(w[0], w[1])).sum()
}

/// Длина перекрытия двух отрезков на одной прямой (по одной оси).
fn overlap_1d(a0: f32, a1: f32, b0: f32, b1: f32) -> f32 {
    (a0.max(a1).min(b0.max(b1)) - a0.min(a1).max(b0.min(b1))).max(0.0)
}

/// Идут ли два отрезка параллельно на расстоянии меньше clear и перекрываются вдоль
/// (то есть новая трасса совпадает с существующим проводом).
fn segments_close_parallel(a: [f32; 2], b: [f32; 2], c: [f32; 2], d: [f32; 2], clear: f32) -> bool {
    let ah = (a[1] - b[1]).abs() < 0.5;
    let bh = (c[1] - d[1]).abs() < 0.5;
    let av = (a[0] - b[0]).abs() < 0.5;
    let bv = (c[0] - d[0]).abs() < 0.5;
    if ah && bh && (a[1] - c[1]).abs() < clear {
        overlap_1d(a[0], b[0], c[0], d[0]) > 0.5
    } else if av && bv && (a[0] - c[0]).abs() < clear {
        overlap_1d(a[1], b[1], c[1], d[1]) > 0.5
    } else {
        false
    }
}

/// Точка на ломаной на расстоянии off от начала.
fn point_at_offset(pts: &[[f32; 2]], off: f32) -> [f32; 2] {
    if pts.is_empty() {
        return [0.0, 0.0];
    }
    let mut left = off.max(0.0);
    for w in pts.windows(2) {
        let l = dist2(w[0], w[1]);
        if l < 1e-6 {
            continue;
        }
        if left <= l {
            let t = (left / l).clamp(0.0, 1.0);
            return [
                w[0][0] + (w[1][0] - w[0][0]) * t,
                w[0][1] + (w[1][1] - w[0][1]) * t,
            ];
        }
        left -= l;
    }
    *pts.last().unwrap()
}

/// Часть ломаной между расстояниями from_off и to_off от начала (с сохранением вершин).
fn slice_polyline(pts: &[[f32; 2]], from_off: f32, to_off: f32) -> Vec<[f32; 2]> {
    let mut out = vec![point_at_offset(pts, from_off)];
    let mut acc = 0.0f32;
    for w in pts.windows(2) {
        let l = dist2(w[0], w[1]);
        if l < 1e-6 {
            continue;
        }
        acc += l;
        if acc > from_off + 0.01 && acc < to_off - 0.01 {
            out.push(w[1]);
        }
    }
    out.push(point_at_offset(pts, to_off));
    clean_polyline(out)
}

/// Стык нового провода с существующим проводом у вывода или узла.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Trim {
    /// Разрезать существующий провод в точке pos; новый провод подключается к новому узлу.
    Split { wire: usize, pos: [f32; 2] },
    /// Присоединиться к существующему узлу на конце существующего провода.
    Reuse { node: u32, pos: [f32; 2] },
}

#[derive(Clone, Copy, Debug)]
struct TrimInfo {
    trim: Trim,
    /// Длина участка, на котором новый провод шёл бы вдоль существующего.
    overlap: f32,
    pos: [f32; 2],
}

#[derive(Clone, Debug)]
struct AutoWirePlan {
    route: Vec<[f32; 2]>,
    start: Option<Trim>,
    end: Option<Trim>,
    /// Трассу нужно сохранить в проводе (стыки или обход существующих проводов).
    manual: bool,
}

/// Предпросмотр автоматического провода: ломаная и признаки будущих узлов на концах.
#[derive(Clone, Debug, Default)]
pub struct WirePreview {
    pub pts: Vec<[f32; 2]>,
    /// Начало провода — узел на существующем проводе.
    pub start_node: bool,
    /// Конец провода — узел (существующий или будущий стык).
    pub end_node: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiny13_pins_on_grid() {
        let mut s = Schematic::default();
        let id = s.add_component(CompKind::Mcu { chip: Chip::Attiny13 }, [100.0, 100.0]);
        let c = s.comp(id).unwrap();
        let lay = s.layout(c);
        assert_eq!(lay.pins.len(), 8);
        for p in &lay.pins {
            let tx = c.pos[0] + p.x;
            let ty = c.pos[1] + p.y;
            assert_eq!(tx % 10.0, 0.0, "pin x {} off grid", tx);
            assert_eq!(ty % 10.0, 0.0, "pin y {} off grid", ty);
        }
        // DIP: вывод 1 сверху слева, вывод 5 снизу справа
        assert_eq!(lay.pins[0].x, -PIN_STUB);
        assert_eq!(lay.pins[0].y, 20.0);
        let l5 = &lay.pins[4];
        assert_eq!(l5.x, lay.w + PIN_STUB);
        assert_eq!(l5.y, lay.h - 20.0);
    }

    #[test]
    fn mega8_pin_roles() {
        let mut s = Schematic::default();
        let id = s.add_component(CompKind::Mcu { chip: Chip::Atmega8 }, [0.0, 0.0]);
        let c = s.comp(id).unwrap();
        assert_eq!(s.pin_role(c, 6), PinRole::Vcc); // pin 7 VCC
        assert_eq!(s.pin_role(c, 7), PinRole::Gnd); // pin 8 GND
        assert_eq!(s.pin_role(c, 3), PinRole::McuGpio(15)); // PD2
        assert_eq!(s.adc_channel(c, 22), Some(0)); // PC0/ADC0
        assert_eq!(s.pin_role(c, 9), PinRole::Passive); // PB7/XTAL2
    }

    #[test]
    fn wires_and_labels() {
        let mut s = Schematic::default();
        let mcu = s.add_component(CompKind::Mcu { chip: Chip::Attiny13 }, [0.0, 0.0]);
        let led = s.add_component(CompKind::Led { color: [255, 0, 0] }, [200.0, 40.0]);
        assert_eq!(s.comp(mcu).unwrap().label, "DD1");
        assert_eq!(s.comp(led).unwrap().label, "HL1");
        let a = PinRef { comp: mcu, pin: 4 }; // PB0
        let b = PinRef { comp: led, pin: 0 }; // A
        assert!(s.add_wire(a, b));
        assert!(!s.add_wire(b, a), "дубликат провода не добавляется");
        assert!(!s.add_wire(a, a));
        let pts = s.wire_points(&s.wires[0]);
        assert!(pts.len() >= 4);
        let mid = {
            let p = &pts[1];
            let q = &pts[2];
            [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0]
        };
        assert!(s.wire_at(mid, 2.0).is_some());
        s.remove_component(led);
        assert!(s.wires.is_empty());
    }

    #[test]
    fn project_roundtrip() {
        let mut s = Schematic::default();
        s.add_component(CompKind::Mcu { chip: Chip::Attiny13 }, [10.0, 20.0]);
        s.custom_defs.push(CustomDef {
            name: "Мой индикатор".into(),
            kind: CustomKind::Indicator { color: [0, 255, 0] },
        });
        s.add_component(CompKind::Custom { def: "Мой индикатор".into() }, [200.0, 60.0]);
        let mut p = Project::new(s);
        p.firmware_hex = ":00000001FF\n".into();
        let json = p.to_json();
        let p2 = Project::from_json(&json).unwrap();
        assert_eq!(p2.schematic.components.len(), 2);
        assert_eq!(p2.schematic.components[1].label, "HL1");
        assert_eq!(p2.firmware_hex, ":00000001FF\n");
        assert!(Project::from_json("{}").is_err());
    }

    #[test]
    fn junctions_connect_wires_and_persist() {
        let mut s = Schematic::default();
        let mcu = s.add_component(CompKind::Mcu { chip: Chip::Attiny13 }, [100.0, 100.0]);
        let led = s.add_component(CompKind::Led { color: [255, 0, 0] }, [300.0, 160.0]);
        assert!(s.add_wire(PinRef { comp: mcu, pin: 4 }, PinRef { comp: led, pin: 0 }));
        // Катод → узел 1 → узел 2 → GND
        let n1 = s.add_junction_at([270.0, 260.0]);
        let n2 = s.add_junction_at([240.0, 280.0]);
        assert!(s
            .add_wire_between(WireEnd::Pin(PinRef { comp: led, pin: 1 }), WireEnd::Node(n1))
            .is_some());
        assert!(s
            .add_wire_between(WireEnd::Node(n1), WireEnd::Node(n2))
            .is_some());
        assert!(s
            .add_wire_between(WireEnd::Node(n2), WireEnd::Pin(PinRef { comp: mcu, pin: 3 }))
            .is_some());
        assert_eq!(s.wires.len(), 4);
        assert_eq!(s.node_degree(n1), 2);
        assert_eq!(s.node_degree(n2), 2);
        // Нельзя соединить узел сам с собой или продублировать провод
        assert!(s.add_wire_between(WireEnd::Node(n1), WireEnd::Node(n1)).is_none());
        assert!(s
            .add_wire_between(WireEnd::Node(n2), WireEnd::Pin(PinRef { comp: mcu, pin: 3 }))
            .is_none());
        // Удаление узла с двумя проводами объединяет их в один
        s.remove_junction(n1);
        assert_eq!(s.wires.len(), 3, "два провода объединены в один");
        assert!(s.junction(n1).is_none());
        assert!(s.junction(n2).is_some());
        // Сериализация проекта сохраняет узлы и концы проводов
        let json = Project::new(s.clone()).to_json();
        let p2 = Project::from_json(&json).unwrap();
        assert_eq!(p2.schematic.junctions.len(), 1);
        assert_eq!(p2.schematic.wires.len(), 3);
        // Старый формат проекта (без узлов и route) читается
        let old = r#"{"app":"ATSim","version":1,"schematic":{"components":[{"id":1,"kind":{"Mcu":{"chip":"Attiny13"}},"pos":[0.0,0.0],"label":"DD1"},{"id":2,"kind":{"Led":{"color":[255,0,0]}},"pos":[200.0,0.0],"label":"HL1"}],"wires":[{"a":{"comp":1,"pin":4},"b":{"comp":2,"pin":0}}],"custom_defs":[],"next_id":3}}"#;
        let po = Project::from_json(old).unwrap();
        assert_eq!(po.schematic.wires.len(), 1);
        assert_eq!(
            po.schematic.wires[0].a,
            WireEnd::Pin(PinRef { comp: 1, pin: 4 })
        );
        assert!(po.schematic.wires[0].route.is_empty());
        assert!(po.schematic.junctions.is_empty());
        assert_eq!(po.schematic.next_junction_id, 1);
    }

    #[test]
    fn split_wire_preserves_route_and_connects() {
        let mut s = Schematic::default();
        let mcu = s.add_component(CompKind::Mcu { chip: Chip::Attiny13 }, [100.0, 100.0]);
        let led = s.add_component(CompKind::Led { color: [255, 0, 0] }, [330.0, 100.0]);
        assert!(s.add_wire(PinRef { comp: mcu, pin: 4 }, PinRef { comp: led, pin: 0 }));
        let pts = s.wire_points(&s.wires[0]);
        assert_eq!(pts.len(), 4, "автотрасса с изломами: {:?}", pts);
        let mid = [
            (pts[1][0] + pts[2][0]) * 0.5,
            (pts[1][1] + pts[2][1]) * 0.5,
        ];
        let first = pts[0];
        let last = *pts.last().unwrap();
        let nid = s.create_junction(&[0], mid);
        assert_eq!(s.wires.len(), 2, "провод разрезан на два");
        assert_eq!(s.junctions.len(), 1);
        assert_eq!(s.node_degree(nid), 2);
        assert_eq!(s.wires[0].b, WireEnd::Node(nid));
        assert_eq!(s.wires[1].a, WireEnd::Node(nid));
        let a = s.wire_points(&s.wires[0]);
        let b = s.wire_points(&s.wires[1]);
        assert!((a[0][0] - first[0]).abs() < 0.01 && (a[0][1] - first[1]).abs() < 0.01);
        let al = *a.last().unwrap();
        let bl = b[0];
        assert!((al[0] - mid[0]).abs() < 0.01 && (al[1] - mid[1]).abs() < 0.01, "{:?} vs {:?}", al, mid);
        assert!((bl[0] - mid[0]).abs() < 0.01 && (bl[1] - mid[1]).abs() < 0.01);
        let bend = *b.last().unwrap();
        assert!((bend[0] - last[0]).abs() < 0.01 && (bend[1] - last[1]).abs() < 0.01);
        // Удаление узла возвращает один провод
        s.remove_junction(nid);
        assert_eq!(s.wires.len(), 1);
        assert!(s.junctions.is_empty());
    }

    #[test]
    fn move_wire_segment_reshapes_route() {
        let mut s = Schematic::default();
        let mcu = s.add_component(CompKind::Mcu { chip: Chip::Attiny13 }, [100.0, 100.0]);
        let led = s.add_component(CompKind::Led { color: [255, 0, 0] }, [300.0, 160.0]);
        assert!(s.add_wire(PinRef { comp: mcu, pin: 4 }, PinRef { comp: led, pin: 0 }));
        let pts = s.wire_points(&s.wires[0]);
        assert_eq!(pts, vec![[230.0, 180.0], [280.0, 180.0]], "прямой провод");
        // Тянем прямой провод вверх (привязка к сетке 10): создаётся П-образный выступ
        let seg = s.move_wire_segment(0, 0, [255.0, 143.0]).expect("выступ");
        assert_eq!(seg, 1);
        assert_eq!(
            s.wire_points(&s.wires[0]),
            vec![[230.0, 180.0], [230.0, 140.0], [280.0, 140.0], [280.0, 180.0]]
        );
        // Тянем средний горизонтальный сегмент ещё выше
        let seg = s.move_wire_segment(0, seg, [250.0, 113.0]).expect("сдвиг");
        assert_eq!(seg, 1);
        let pts = s.wire_points(&s.wires[0]);
        assert_eq!(pts[1], [230.0, 110.0]);
        assert_eq!(pts[2], [280.0, 110.0]);
        // Тянем первый вертикальный сегмент влево: излом у начала
        let seg = s.move_wire_segment(0, 0, [204.0, 150.0]).expect("излом");
        assert_eq!(seg, 1);
        assert_eq!(
            s.wire_points(&s.wires[0]),
            vec![
                [230.0, 180.0],
                [200.0, 180.0],
                [200.0, 110.0],
                [280.0, 110.0],
                [280.0, 180.0]
            ]
        );
        // Тянем последний вертикальный сегмент вправо: излом у конца
        let last = s.wire_points(&s.wires[0]).len() - 2;
        let seg = s.move_wire_segment(0, last, [304.0, 150.0]).expect("излом у конца");
        assert_eq!(seg, last);
        assert_eq!(
            s.wire_points(&s.wires[0]),
            vec![
                [230.0, 180.0],
                [200.0, 180.0],
                [200.0, 110.0],
                [300.0, 110.0],
                [300.0, 180.0],
                [280.0, 180.0]
            ]
        );
        // Ручная трасса следует за перемещением компонента, сохраняя ортогональность
        s.comp_mut(led).unwrap().pos = [320.0, 160.0];
        let pts = s.wire_points(&s.wires[0]);
        assert_eq!(*pts.last().unwrap(), [300.0, 180.0]);
        assert_eq!(pts[4], [300.0, 180.0]);
        assert_eq!(pts[3], [300.0, 110.0]);
        // Сброс трассы возвращает автоматическую
        assert!(s.reset_wire_route(0));
        assert_eq!(s.wires[0].route.len(), 0);
        let auto = s.wire_points(&s.wires[0]);
        assert!(auto.len() >= 2);
    }

    #[test]
    fn auto_wire_attaches_to_existing_wire_at_junction() {
        let mut s = Schematic::default();
        let mcu = s.add_component(CompKind::Mcu { chip: Chip::Attiny13 }, [100.0, 100.0]);
        let led1 = s.add_component(CompKind::Led { color: [255, 0, 0] }, [330.0, 180.0]);
        let led2 = s.add_component(CompKind::Led { color: [0, 255, 0] }, [330.0, 60.0]);
        // Первый провод: катод HL1 → GND, подходит к выводу GND слева по y=180 (участок 60→80).
        assert!(s.add_wire(PinRef { comp: led1, pin: 1 }, PinRef { comp: mcu, pin: 3 }));
        let w0 = s.wires.len() - 1;
        s.wires[w0].route = vec![
            [400.0, 200.0],
            [480.0, 200.0],
            [480.0, 260.0],
            [60.0, 260.0],
            [60.0, 180.0],
            [80.0, 180.0],
        ];
        let gnd = WireEnd::Pin(PinRef { comp: mcu, pin: 3 });
        let from2 = WireEnd::Pin(PinRef { comp: led2, pin: 1 });
        // Предпросмотр показывает стык узлом прямо на изгибе существующего провода.
        let pv = s.preview_wire(&from2, &gnd, None);
        assert!(pv.end_node, "конец — будущий узел");
        assert_eq!(*pv.pts.last().unwrap(), [60.0, 180.0]);
        assert_eq!(s.junctions.len(), 0, "предпросмотр не меняет схему");
        // Второй провод автоматически не накладывается на первый, а стыкуется с ним узлом.
        let w1 = s.add_wire_auto(from2, gnd.clone()).expect("провод");
        assert_eq!(s.wires.len(), 3, "первый провод разрезан на две половины, плюс новый");
        assert_eq!(s.junctions.len(), 1);
        let j = &s.junctions[0];
        assert_eq!(j.pos, [60.0, 180.0]);
        assert_eq!(s.wires[w1].b, WireEnd::Node(j.id));
        assert_eq!(s.node_degree(j.id), 3);
        let p1 = s.wire_points(&s.wires[w1]);
        assert_eq!(*p1.last().unwrap(), [60.0, 180.0]);
        assert!(!p1.contains(&[80.0, 180.0]), "до вывода GND второй провод не идёт");
        // Существующий провод разрезан в узле: одна из половин заканчивается в нём.
        let p0 = s.wire_points(&s.wires[w0]);
        assert_eq!(*p0.last().unwrap(), [60.0, 180.0]);
        // Повторное добавление того же провода ничего не меняет.
        let before = Project::new(s.clone()).to_json();
        assert!(s.add_wire_auto(WireEnd::Pin(PinRef { comp: led2, pin: 1 }), gnd.clone()).is_none());
        assert_eq!(Project::new(s.clone()).to_json(), before);
        // Обычный автоматический провод без существующих проводов остаётся автотрассой.
        let led3 = s.add_component(CompKind::Led { color: [0, 0, 255] }, [330.0, 300.0]);
        let w2 = s
            .add_wire_auto(
                WireEnd::Pin(PinRef { comp: mcu, pin: 4 }),
                WireEnd::Pin(PinRef { comp: led3, pin: 0 }),
            )
            .expect("третий провод");
        assert!(s.wires[w2].route.is_empty(), "без стыков трасса автоматическая");
    }

    #[test]
    fn auto_wire_from_connected_pin_starts_at_junction() {
        let mut s = Schematic::default();
        let mcu = s.add_component(CompKind::Mcu { chip: Chip::Attiny13 }, [100.0, 100.0]);
        let led1 = s.add_component(CompKind::Led { color: [255, 0, 0] }, [330.0, 180.0]);
        let led2 = s.add_component(CompKind::Led { color: [0, 255, 0] }, [330.0, 60.0]);
        // Существующий провод от GND МК: сначала влево по y=180 (участок 80→60), затем вниз.
        assert!(s.add_wire(PinRef { comp: mcu, pin: 3 }, PinRef { comp: led1, pin: 1 }));
        let w0 = s.wires.len() - 1;
        s.wires[w0].route = vec![
            [80.0, 180.0],
            [60.0, 180.0],
            [60.0, 260.0],
            [480.0, 260.0],
            [480.0, 200.0],
            [400.0, 200.0],
        ];
        let gnd = WireEnd::Pin(PinRef { comp: mcu, pin: 3 });
        let a2 = WireEnd::Pin(PinRef { comp: led2, pin: 0 });
        // Новый провод от GND МК к аноду HL2: автотрасса сначала идёт влево вдоль
        // существующего провода (80→36), поэтому начинается в узле на изгибе (60; 180).
        let pv = s.preview_wire(&gnd, &a2, None);
        assert!(pv.start_node, "начало — будущий узел");
        assert_eq!(pv.pts[0], [60.0, 180.0]);
        let w1 = s.add_wire_auto(gnd.clone(), a2.clone()).expect("провод");
        assert_eq!(s.junctions.len(), 1);
        let j = &s.junctions[0];
        assert_eq!(j.pos, [60.0, 180.0]);
        assert_eq!(s.wires[w1].a, WireEnd::Node(j.id));
        assert_eq!(s.wires[w1].b, a2);
        assert_eq!(s.node_degree(j.id), 3);
        let p1 = s.wire_points(&s.wires[w1]);
        assert_eq!(p1[0], [60.0, 180.0]);
        assert_eq!(*p1.last().unwrap(), [310.0, 80.0]);
        assert!(!p1.contains(&[80.0, 180.0]), "от вывода GND новый провод не идёт");
        let p0 = s.wire_points(&s.wires[w0]);
        assert_eq!(p0[0], [80.0, 180.0]);
        assert_eq!(p0[1], [60.0, 180.0]);
    }

    #[test]
    fn auto_wire_reuses_existing_node_on_short_wire() {
        let mut s = Schematic::default();
        let mcu = s.add_component(CompKind::Mcu { chip: Chip::Attiny13 }, [100.0, 100.0]);
        let led1 = s.add_component(CompKind::Led { color: [255, 0, 0] }, [330.0, 180.0]);
        let led2 = s.add_component(CompKind::Led { color: [0, 255, 0] }, [330.0, 60.0]);
        assert!(s.add_wire(PinRef { comp: led1, pin: 1 }, PinRef { comp: mcu, pin: 3 }));
        let w0 = s.wires.len() - 1;
        s.wires[w0].route = vec![
            [400.0, 200.0],
            [480.0, 200.0],
            [480.0, 260.0],
            [60.0, 260.0],
            [60.0, 180.0],
            [80.0, 180.0],
        ];
        // Узел уже стоит на изгибе; провод «узел → GND» — короткий прямой отрезок 60→80.
        let nid = s.create_junction(&[w0], [60.0, 180.0]);
        let before = s.junctions.len();
        let w1 = s
            .add_wire_auto(
                WireEnd::Pin(PinRef { comp: led2, pin: 1 }),
                WireEnd::Pin(PinRef { comp: mcu, pin: 3 }),
            )
            .expect("провод");
        assert_eq!(s.junctions.len(), before, "новый узел не создаётся");
        assert_eq!(s.wires[w1].b, WireEnd::Node(nid), "провод подключён к существующему узлу");
        assert_eq!(s.node_degree(nid), 3);
        let pts = s.wire_points(&s.wires[w1]);
        assert_eq!(*pts.last().unwrap(), [60.0, 180.0]);
        assert!(!pts.contains(&[80.0, 180.0]));
    }

    #[test]
    fn pin_to_node_goes_around_own_body() {
        let mut s = Schematic::default();
        let mcu = s.add_component(CompKind::Mcu { chip: Chip::Attiny13 }, [100.0, 100.0]);
        // Корпус МК: x 100..210, y 100..200.
        let crosses_body = |pts: &[[f32; 2]]| {
            pts.windows(2).any(|seg| {
                let (p, q) = (seg[0], seg[1]);
                if (p[1] - q[1]).abs() < 0.5 {
                    p[1] > 100.5
                        && p[1] < 199.5
                        && p[0].min(q[0]) < 209.5
                        && p[0].max(q[0]) > 100.5
                } else {
                    p[0] > 100.5
                        && p[0] < 209.5
                        && p[1].min(q[1]) < 199.5
                        && p[1].max(q[1]) > 100.5
                }
            })
        };
        // PB0 (вывод справа, 230;180) → узел слева (40;160): обратный ход через корпус
        // заменяется обходом снизу.
        let nb = s.add_junction_at([40.0, 160.0]);
        let w = s
            .add_wire_auto(WireEnd::Pin(PinRef { comp: mcu, pin: 4 }), WireEnd::Node(nb))
            .expect("провод");
        let pts = s.wire_points(&s.wires[w]);
        assert!(!crosses_body(&pts), "трасса не проходит сквозь корпус: {:?}", pts);
        assert_eq!(*pts.last().unwrap(), [40.0, 160.0]);
        assert!(pts.iter().any(|p| p[1] > 200.0), "обход снизу корпуса: {:?}", pts);
        // GND (вывод слева, 80;180) → узел справа (320;140): обход сверху.
        let na = s.add_junction_at([320.0, 140.0]);
        let w2 = s
            .add_wire_auto(WireEnd::Pin(PinRef { comp: mcu, pin: 3 }), WireEnd::Node(na))
            .expect("провод");
        let pts2 = s.wire_points(&s.wires[w2]);
        assert!(!crosses_body(&pts2), "трасса не проходит сквозь корпус: {:?}", pts2);
        assert_eq!(*pts2.last().unwrap(), [320.0, 140.0]);
        assert!(pts2.iter().any(|p| p[1] < 100.0), "обход сверху корпуса: {:?}", pts2);
    }

    #[test]
    fn preview_at_start_point_is_empty() {
        let mut s = Schematic::default();
        let mcu = s.add_component(CompKind::Mcu { chip: Chip::Attiny13 }, [100.0, 100.0]);
        let from = WireEnd::Pin(PinRef { comp: mcu, pin: 4 });
        let start = s.endpoint_pos(&from).unwrap();
        // Курсор в самой точке начала — трасса не строится.
        assert!(s
            .preview_wire(&from, &WireEnd::Node(0), Some(start))
            .pts
            .is_empty());
        // Курсор в стороне — трасса появляется.
        let pv = s.preview_wire(
            &from,
            &WireEnd::Node(0),
            Some([start[0] + 60.0, start[1] - 40.0]),
        );
        assert!(pv.pts.len() >= 2);
        assert_eq!(*pv.pts.last().unwrap(), [start[0] + 60.0, start[1] - 40.0]);
        // То же для прокладки от узла.
        let n = s.add_junction_at([300.0, 300.0]);
        let pv2 = s.preview_wire(
            &WireEnd::Node(n),
            &WireEnd::Node(0),
            Some([300.0, 300.0]),
        );
        assert!(pv2.pts.is_empty());
    }

    fn assert_no_wire_overlap(s: &Schematic, idx: usize) {
        let np = s.wire_points(&s.wires[idx]);
        for (i, w) in s.wires.iter().enumerate() {
            if i == idx {
                continue;
            }
            let wp = s.wire_points(w);
            for a in np.windows(2) {
                for b in wp.windows(2) {
                    assert!(
                        !segments_close_parallel(a[0], a[1], b[0], b[1], 0.5),
                        "провод {} накладывается на провод {}: {:?} и {:?}",
                        idx,
                        i,
                        a,
                        b
                    );
                }
            }
        }
    }

    #[test]
    fn preview_and_wire_avoid_existing_traces() {
        let s = crate::app::examples::build_example(2).sch;
        let mcu = s.mcu().unwrap().id;
        // Призрачная трасса от PD3 (анод LED) к курсору в (100; 80) раньше шла вдоль шины VCC
        // по x=100; теперь она обходит существующие провода.
        let from = WireEnd::Pin(PinRef { comp: mcu, pin: 4 });
        let to = WireEnd::Node(0);
        let pv = s.preview_wire(&from, &to, Some([100.0, 80.0]));
        assert!(pv.pts.len() >= 2, "трасса построена");
        assert_eq!(*pv.pts.last().unwrap(), [100.0, 80.0]);
        for w in &s.wires {
            let wp = s.wire_points(w);
            for a in pv.pts.windows(2) {
                for b in wp.windows(2) {
                    assert!(
                        !segments_close_parallel(a[0], a[1], b[0], b[1], 0.5),
                        "предпросмотр идёт вдоль существующего провода: {:?} и {:?}",
                        a,
                        b
                    );
                }
            }
        }
        // Автоматический провод PD3 → PB1 (оба вывода уже подключены к проводам): новая
        // трасса не должна совпадать с существующими проводами.
        let mut s2 = s.clone();
        let w = s2
            .add_wire_auto(
                WireEnd::Pin(PinRef { comp: mcu, pin: 4 }),
                WireEnd::Pin(PinRef { comp: mcu, pin: 14 }),
            )
            .expect("провод");
        assert!(!s2.wires[w].route.is_empty(), "обход сохранён в трассе провода");
        assert_no_wire_overlap(&s2, w);
        assert!(s2.endpoints_connected(
            &WireEnd::Pin(PinRef { comp: mcu, pin: 4 }),
            &WireEnd::Pin(PinRef { comp: mcu, pin: 14 }),
        ));
    }

    fn assert_body_clearance(sch: &Schematic, pts: &[[f32; 2]], what: &str) {
        for c in &sch.components {
            let lay = sch.layout(c);
            let (x0, x1) = (c.pos[0] - TRACE_GAP + 0.5, c.pos[0] + lay.w + TRACE_GAP - 0.5);
            let (y0, y1) = (c.pos[1] - TRACE_GAP + 0.5, c.pos[1] + lay.h + TRACE_GAP - 0.5);
            for s in pts.windows(2) {
                let (p, q) = (s[0], s[1]);
                let hit = if (p[1] - q[1]).abs() < 0.5 {
                    p[1] > y0 && p[1] < y1 && p[0].min(q[0]) < x1 && p[0].max(q[0]) > x0
                } else {
                    p[0] > x0 && p[0] < x1 && p[1].min(q[1]) < y1 && p[1].max(q[1]) > y0
                };
                assert!(
                    !hit,
                    "{}: участок {:?}—{:?} подходит к корпусу {} ближе зазора трассировки ({})",
                    what, p, q, c.label, TRACE_GAP
                );
            }
        }
    }

    #[test]
    fn routes_keep_clearance_from_bodies() {
        let s = crate::app::examples::build_example(2).sch;
        let mcu = s.mcu().unwrap().id;
        // Призрачная трасса, которая раньше шла бы по границе корпуса/вдоль шины.
        for cur in [[100.0, 80.0], [60.0, 200.0], [300.0, 400.0], [40.0, 140.0]] {
            let pv = s.preview_wire(
                &WireEnd::Pin(PinRef { comp: mcu, pin: 4 }),
                &WireEnd::Node(0),
                Some(cur),
            );
            if pv.pts.len() >= 2 {
                assert_body_clearance(&s, &pv.pts, &format!("предпросмотр к {:?}", cur));
            }
        }
        // Автоматический провод, проложенный обходом, держит зазор от всех корпусов.
        let mut s2 = s.clone();
        let w = s2
            .add_wire_auto(
                WireEnd::Pin(PinRef { comp: mcu, pin: 4 }),
                WireEnd::Pin(PinRef { comp: mcu, pin: 14 }),
            )
            .expect("провод");
        let pts = s2.wire_points(&s2.wires[w]);
        assert_body_clearance(&s2, &pts, "провод PD3 → PB1");
        // И обычный автоматический провод между свободными выводами тоже.
        let mut s3 = s.clone();
        let w3 = s3
            .add_wire_auto(
                WireEnd::Pin(PinRef { comp: mcu, pin: 18 }), // PB5
                WireEnd::Pin(PinRef { comp: mcu, pin: 17 }), // PB4
            )
            .expect("провод");
        let pts3 = s3.wire_points(&s3.wires[w3]);
        assert_body_clearance(&s3, &pts3, "провод PB5 → PB4");
    }
}
