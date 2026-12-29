//! Модель цифрового датчика температуры DS18B20 (шина 1-Wire, до 12 бит).
//!
//! Датчик реагирует на временные диаграммы линии DQ: импульс сброса/присутствия,
//! запись/чтение битов, команды ROM (Skip/Match/Read) и функции
//! Convert T (0x44), Read Scratchpad (0xBE), Write Scratchpad (0x4E) и др.

#[derive(Clone, Debug, PartialEq, Eq)]
enum Stage {
    RomCmd,
    FuncCmd,
    Transmit,
    RxScratch,
    RxMatchRom,
    Ignore,
}

#[derive(Clone, Debug)]
pub struct Ds18b20 {
    pub rom: [u8; 8],
    /// Температура, установленная пользователем (будет получена при следующем Convert T).
    pub temp_c: f32,
    pub resolution: u8, // 9..=12
    /// Текущее содержимое scratchpad (8 байт, без CRC).
    pub scratch: [u8; 8],
    pub present_ok: bool,
    pub reset_count: u64,
    pub read_count: u64,
    pub convert_count: u64,
    pub last_error_read: bool,

    eeprom: [u8; 3],
    ext_high_prev: bool,
    low_start: u64,
    pull_low: bool,
    presence_release: Option<u64>,
    pull_release: Option<u64>,
    converting_until: Option<u64>,
    pending_raw: i16,
    pending_config: u8,

    stage: Stage,
    rx_byte: u8,
    rx_bits: u8,
    tx_bits: Vec<bool>,
    tx_pos: usize,
    buf: Vec<u8>,
}

pub fn crc8(data: &[u8]) -> u8 {
    let mut crc = 0u8;
    for &b in data {
        let mut inb = b;
        for _ in 0..8 {
            let mix = (crc ^ inb) & 1;
            crc >>= 1;
            if mix != 0 {
                crc ^= 0x8C;
            }
            inb >>= 1;
        }
    }
    crc
}

pub fn conv_ms(res: u8) -> u32 {
    match res {
        9 => 94,
        10 => 188,
        11 => 375,
        _ => 750,
    }
}

pub fn config_for_res(res: u8) -> u8 {
    ((res.clamp(9, 12) - 9) << 5) | 0x1F
}

impl Ds18b20 {
    pub fn new(id: u32) -> Self {
        let mut rom = [
            0x28u8,
            (0xA0u8.wrapping_add((id & 0x1F) as u8)),
            ((id >> 5) & 0xFF) as u8,
            0x11,
            0x22,
            0x33,
            0x44,
            0x00,
        ];
        rom[7] = crc8(&rom[..7]);
        let mut ds = Ds18b20 {
            rom,
            temp_c: 25.0,
            resolution: 12,
            scratch: [0; 8],
            present_ok: false,
            reset_count: 0,
            read_count: 0,
            convert_count: 0,
            last_error_read: false,
            eeprom: [0x4B, 0x46, 0x7F],
            ext_high_prev: true,
            low_start: 0,
            pull_low: false,
            presence_release: None,
            pull_release: None,
            converting_until: None,
            pending_raw: 0,
            pending_config: 0x7F,
            stage: Stage::RomCmd,
            rx_byte: 0,
            rx_bits: 0,
            tx_bits: Vec::new(),
            tx_pos: 0,
            buf: Vec::new(),
        };
        ds.reset();
        ds
    }

    /// Сброс датчика (степень сброса МК). Температура-уставка и разрядность сохраняются.
    pub fn reset(&mut self) {
        let cfg = config_for_res(self.resolution);
        // Значения после включения питания: +85.0 C, TH=75, TL=70
        self.scratch = [0x50, 0x05, 0x4B, 0x46, cfg, 0xFF, 0x0C, 0x10];
        self.eeprom = [0x4B, 0x46, cfg];
        self.present_ok = false;
        self.reset_count = 0;
        self.read_count = 0;
        self.convert_count = 0;
        self.last_error_read = false;
        self.ext_high_prev = true;
        self.low_start = 0;
        self.pull_low = false;
        self.presence_release = None;
        self.pull_release = None;
        self.converting_until = None;
        self.pending_raw = 0;
        self.pending_config = cfg;
        self.stage = Stage::RomCmd;
        self.rx_byte = 0;
        self.rx_bits = 0;
        self.tx_bits.clear();
        self.tx_pos = 0;
        self.buf.clear();
    }

    pub fn pull_low(&self) -> bool {
        self.pull_low
    }

    pub fn next_deadline(&self) -> Option<u64> {
        match (self.presence_release, self.pull_release) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        }
    }

    pub fn raw(&self) -> i16 {
        (self.scratch[0] as u16 | ((self.scratch[1] as u16) << 8)) as i16
    }

    /// Температура по текущему содержимому scratchpad, °C.
    pub fn scratch_temp_c(&self) -> f32 {
        self.raw() as f32 / 16.0
    }

    pub fn set_resolution(&mut self, res: u8) {
        self.resolution = res.clamp(9, 12);
        let cfg = config_for_res(self.resolution);
        self.scratch[4] = cfg;
        self.eeprom[2] = cfg;
    }

    pub fn scratch_full(&self) -> [u8; 9] {
        let mut out = [0u8; 9];
        out[..8].copy_from_slice(&self.scratch);
        out[8] = crc8(&self.scratch);
        out
    }

    fn apply_config(&mut self, cfg: u8) {
        self.resolution = 9 + ((cfg >> 5) & 3);
        self.scratch[4] = (cfg & 0x60) | 0x1F;
        self.eeprom[2] = self.scratch[4];
    }

    fn encode_temp(&self, res: u8) -> i16 {
        let mut raw = (self.temp_c * 16.0).round() as i32;
        raw = raw.clamp(-2048, 2047);
        let shift = 12i32 - res.clamp(9, 12) as i32;
        if shift > 0 {
            raw = (raw >> shift) << shift;
        }
        (raw & 0xFFFF) as u16 as i16
    }

    fn start_conversion(&mut self, now: u64, clock_hz: u32) {
        let res = self.resolution.clamp(9, 12);
        self.pending_raw = self.encode_temp(res);
        self.pending_config = config_for_res(res);
        let cycles = conv_ms(res) as u64 * clock_hz as u64 / 1000;
        self.converting_until = Some(now + cycles.max(1));
        self.convert_count += 1;
    }

    fn complete_if_due(&mut self, now: u64) {
        if let Some(t) = self.converting_until {
            if now >= t {
                self.scratch[0] = self.pending_raw as u8;
                self.scratch[1] = ((self.pending_raw as u16) >> 8) as u8;
                self.scratch[4] = self.pending_config;
                self.converting_until = None;
            }
        }
    }

    /// Обработка событий по таймеру (окончание импульса присутствия / слота чтения).
    /// Возвращает true, если изменилось состояние линии (pull_low).
    pub fn advance(&mut self, now: u64) -> bool {
        self.complete_if_due(now);
        let before = self.pull_low;
        if let Some(t) = self.presence_release {
            if now >= t {
                self.presence_release = None;
                self.pull_low = false;
            }
        }
        if let Some(t) = self.pull_release {
            if now >= t {
                self.pull_release = None;
                if self.presence_release.is_none() {
                    self.pull_low = false;
                }
            }
        }
        self.pull_low != before
    }

    /// Обновление по внешнему уровню линии DQ (без учёта собственной подтяжки датчика к земле).
    /// Возвращает true, если изменилось состояние линии (pull_low).
    pub fn update(&mut self, now: u64, clock_hz: u32, ext_high: bool) -> bool {
        let before = self.pull_low;
        let us = |u: u64| -> u64 { (u * clock_hz as u64 / 1_000_000).max(1) };
        let low_started = self.ext_high_prev && !ext_high;
        let released = !self.ext_high_prev && ext_high;

        if low_started {
            self.low_start = now;
            if self.presence_release.is_some() {
                // мастер начал слот, не дождавшись конца присутствия
                self.presence_release = None;
                self.pull_low = false;
            }
            if self.stage == Stage::Transmit {
                // Слот чтения: датчик выставляет бит (0 — притягивает линию к земле)
                let bit = self.tx_bits.get(self.tx_pos).copied().unwrap_or(true);
                self.tx_pos += 1;
                if !bit {
                    self.pull_low = true;
                    self.pull_release = Some(now + us(45));
                }
            }
        } else if released {
            let dur = now.saturating_sub(self.low_start);
            if dur >= us(350) {
                // Сброс: мастер удерживал линию низкой >= 350 мкс
                self.reset_count += 1;
                self.present_ok = true;
                self.presence_release = Some(now + us(120));
                self.pull_release = None;
                self.pull_low = true;
                self.rx_byte = 0;
                self.rx_bits = 0;
                self.tx_bits.clear();
                self.tx_pos = 0;
                self.buf.clear();
                self.stage = Stage::RomCmd;
            } else if self.stage != Stage::Transmit {
                // Слот записи: 0 — удержание >= 25 мкс, 1 — короткий импульс
                let bit = if dur < us(25) { 1u8 } else { 0u8 };
                self.rx_byte = (self.rx_byte >> 1) | (bit << 7);
                self.rx_bits += 1;
                if self.rx_bits == 8 {
                    let b = self.rx_byte;
                    self.rx_byte = 0;
                    self.rx_bits = 0;
                    self.process_byte(b, now, clock_hz);
                }
            }
        }
        self.ext_high_prev = ext_high;
        self.pull_low != before
    }

    fn prepare_tx(&mut self, bytes: &[u8]) {
        self.tx_bits.clear();
        for &b in bytes {
            for i in 0..8 {
                self.tx_bits.push((b >> i) & 1 != 0);
            }
        }
        self.tx_pos = 0;
    }

    fn process_byte(&mut self, b: u8, now: u64, clock_hz: u32) {
        match self.stage {
            Stage::RomCmd => match b {
                0xCC => {
                    // Skip ROM
                    self.stage = Stage::FuncCmd;
                }
                0x55 => {
                    // Match ROM
                    self.buf.clear();
                    self.stage = Stage::RxMatchRom;
                }
                0x33 => {
                    // Read ROM
                    let rom = self.rom;
                    self.prepare_tx(&rom);
                    self.stage = Stage::Transmit;
                }
                0xF0 => {
                    // Search ROM (упрощённо: выдача ROM)
                    let rom = self.rom;
                    self.prepare_tx(&rom);
                    self.stage = Stage::Transmit;
                }
                _ => self.stage = Stage::Ignore,
            },
            Stage::RxMatchRom => {
                self.buf.push(b);
                if self.buf.len() == 8 {
                    if self.buf[..] == self.rom[..] {
                        self.stage = Stage::FuncCmd;
                    } else {
                        self.stage = Stage::Ignore;
                    }
                }
            }
            Stage::FuncCmd => match b {
                0x44 => {
                    // Convert T
                    self.start_conversion(now, clock_hz);
                    self.stage = Stage::Ignore;
                }
                0xBE => {
                    // Read Scratchpad
                    self.complete_if_due(now);
                    let data = self.scratch_full();
                    self.prepare_tx(&data);
                    self.read_count += 1;
                    self.last_error_read = false;
                    self.stage = Stage::Transmit;
                }
                0x4E => {
                    // Write Scratchpad: TH, TL, config
                    self.buf.clear();
                    self.stage = Stage::RxScratch;
                }
                0x48 => {
                    // Copy Scratchpad
                    self.eeprom[0] = self.scratch[2];
                    self.eeprom[1] = self.scratch[3];
                    self.eeprom[2] = self.scratch[4];
                    self.stage = Stage::Ignore;
                }
                0xB8 => {
                    // Recall E2
                    self.scratch[2] = self.eeprom[0];
                    self.scratch[3] = self.eeprom[1];
                    let cfg = self.eeprom[2];
                    self.apply_config(cfg);
                    self.stage = Stage::Ignore;
                }
                0xB4 => {
                    // Read Power Supply: внешнее питание => 1
                    self.tx_bits = vec![true; 8];
                    self.tx_pos = 0;
                    self.stage = Stage::Transmit;
                }
                _ => self.stage = Stage::Ignore,
            },
            Stage::RxScratch => {
                self.buf.push(b);
                if self.buf.len() == 3 {
                    self.scratch[2] = self.buf[0];
                    self.scratch[3] = self.buf[1];
                    let cfg = self.buf[2];
                    self.apply_config(cfg);
                    self.buf.clear();
                    self.stage = Stage::Ignore;
                }
            }
            Stage::Transmit | Stage::Ignore => {}
        }
    }
}
