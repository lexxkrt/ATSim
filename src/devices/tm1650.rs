//! Модель TM1650: драйвер 4-разрядного 7-сегментного индикатора (8 сегментов, включая
//! десятичную точку) с клавиатурной матрицей 4×7.
//!
//! Двухпроводной интерфейс SCL/SDA (с подтяжкой к питанию): старт и стоп как в I2C, байты
//! передаются старшим битом вперёд, после каждого байта TM1650 подтверждает приём (ACK).
//! Команды: 0x48 — управление (яркость, режим 7/8 сегментов, вкл/выкл); 0x68, 0x6A, 0x6C,
//! 0x6E — запись сегментов DIG1…DIG4; 0x4F (или 0x49) — чтение кода клавиши.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pending {
    None,
    Control,
    Digit(usize),
    ReadCmd,
    Ignore,
}

#[derive(Clone, Debug)]
pub struct Tm1650 {
    /// Сегменты DIG1…DIG4: бит 0 — A, … бит 6 — G, бит 7 — DP (общий катод).
    pub ram: [u8; 4],
    /// Последний байт команды управления (0x48).
    pub ctrl: u8,
    /// Счётчики для отладки/панели данных.
    pub bytes_rx: u64,
    pub transactions: u64,
    pub ack_errors: u32,
    /// Нажатая сейчас клавиша: (строка KI 0…6, столбец DIG 0…3).
    pub key_down: Option<(u8, u8)>,
    /// Последний нажатый код (с битом 0x40) — из него формируется код отпускания.
    last_key: Option<u8>,

    // Декодер шины.
    scl_prev: bool,
    sda_prev: bool,
    in_txn: bool,
    bit_cnt: u8,
    cur_byte: u8,
    rx_count: u8,
    pending: Pending,
    ack_active: bool,
    read_next: bool,
    read_active: bool,
    read_shift: u8,
    read_bits: u8,
    sda_low_out: bool,
}

impl Tm1650 {
    pub fn new() -> Self {
        let mut t = Tm1650 {
            ram: [0; 4],
            ctrl: 0,
            bytes_rx: 0,
            transactions: 0,
            ack_errors: 0,
            key_down: None,
            last_key: None,
            scl_prev: true,
            sda_prev: true,
            in_txn: false,
            bit_cnt: 0,
            cur_byte: 0,
            rx_count: 0,
            pending: Pending::None,
            ack_active: false,
            read_next: false,
            read_active: false,
            read_shift: 0,
            read_bits: 0,
            sda_low_out: false,
        };
        t.reset();
        t
    }

    pub fn reset(&mut self) {
        self.ram = [0; 4];
        self.ctrl = 0;
        self.bytes_rx = 0;
        self.transactions = 0;
        self.ack_errors = 0;
        self.key_down = None;
        self.last_key = None;
        self.scl_prev = true;
        self.sda_prev = true;
        self.in_txn = false;
        self.bit_cnt = 0;
        self.cur_byte = 0;
        self.rx_count = 0;
        self.pending = Pending::None;
        self.ack_active = false;
        self.read_next = false;
        self.read_active = false;
        self.read_shift = 0;
        self.read_bits = 0;
        self.sda_low_out = false;
    }

    /// Отпустить все клавиши (сброс МК / потеря фокуса).
    pub fn release_keys(&mut self) {
        self.key_down = None;
        self.last_key = None;
    }

    /// Притягивает ли TM1650 линию SDA к земле (ACK или нулевой бит при чтении клавиши).
    pub fn pull_sda_low(&self) -> bool {
        self.ack_active || self.sda_low_out
    }

    pub fn display_on(&self) -> bool {
        (self.ctrl & 0x01) != 0 && (self.ctrl & 0x04) == 0
    }

    pub fn standby(&self) -> bool {
        (self.ctrl & 0x04) != 0
    }

    /// Режим 7 сегментов (бит 3 = 1): десятичные точки недоступны и горят постоянно.
    pub fn seg7(&self) -> bool {
        (self.ctrl & 0x08) != 0
    }

    /// Уровень яркости 1…8 (код 0 в битах 6…4 — максимальная яркость, 8 уровень).
    pub fn bright_level(&self) -> u8 {
        let c = (self.ctrl >> 4) & 0x07;
        if c == 0 {
            8
        } else {
            c
        }
    }

    /// Реально горящие сегменты DIG1…DIG4 (с учётом включения, режима и яркости).
    pub fn segments(&self) -> [u8; 4] {
        if !self.display_on() {
            return [0; 4];
        }
        let mut s = self.ram;
        if self.seg7() {
            // В 7-сегментном режиме выходы DP не управляются и точки горят постоянно.
            for b in &mut s {
                *b |= 0x80;
            }
        }
        s
    }

    /// Текстовая расшифровка индикатора (для панели данных и свойств).
    pub fn text(&self) -> String {
        let mut s = String::new();
        for seg in self.segments() {
            s.push(crate::devices::tm1637::seg_to_char(seg & 0x7F));
            if seg & 0x80 != 0 {
                s.push('.');
            }
        }
        s.trim_end_matches([' ', '.']).to_string()
    }

    /// Нажать/отпустить клавишу матрицы 4×7 (строка KI 0…6, столбец DIG 0…3).
    pub fn set_key(&mut self, row: u8, col: u8, down: bool) {
        let row = row.min(6);
        let col = col.min(3);
        if down {
            self.key_down = Some((row, col));
            self.last_key = Some(0x44 | (row << 3) | col);
        } else if self.key_down == Some((row, col)) {
            self.key_down = None;
        }
    }

    /// Код нажатой клавиши (с битом 0x40) или None.
    pub fn pressed_code(&self) -> Option<u8> {
        self.key_down.map(|(r, c)| 0x44 | ((r & 7) << 3) | (c & 3))
    }

    /// Код, который TM1650 выдаёт при чтении (команда 0x4F): код нажатой клавиши
    /// (бит 6 = 1), код последней отпущенной клавиши (бит 6 = 0) или 0x2E после сброса.
    pub fn key_data(&self) -> u8 {
        if let Some(code) = self.pressed_code() {
            code
        } else if let Some(k) = self.last_key {
            k & !0x40
        } else {
            0x2E
        }
    }

    fn on_byte_received(&mut self) {
        self.rx_count = self.rx_count.saturating_add(1);
        if self.rx_count == 1 {
            self.pending = match self.cur_byte {
                0x48 => Pending::Control,
                0x68 => Pending::Digit(0),
                0x6A => Pending::Digit(1),
                0x6C => Pending::Digit(2),
                0x6E => Pending::Digit(3),
                0x4F | 0x49 => {
                    self.read_next = true;
                    Pending::ReadCmd
                }
                _ => Pending::Ignore,
            };
        } else {
            match self.pending {
                Pending::Control => self.ctrl = self.cur_byte,
                Pending::Digit(d) if d < 4 => self.ram[d] = self.cur_byte,
                _ => {}
            }
            self.pending = Pending::Ignore;
        }
    }

    fn finish_txn(&mut self) {
        if self.rx_count > 0 {
            self.transactions += 1;
        }
        self.in_txn = false;
        self.ack_active = false;
        self.read_next = false;
        self.read_active = false;
        self.read_bits = 0;
        self.sda_low_out = false;
        self.bit_cnt = 0;
        self.cur_byte = 0;
        self.rx_count = 0;
        self.pending = Pending::None;
    }

    /// Обновление по уровням внешних линий (без учёта собственного выхода SDA).
    /// Возвращает true, если изменилось состояние линии SDA со стороны TM1650.
    pub fn update(&mut self, ext_scl: bool, ext_sda: bool) -> bool {
        let out_before = self.pull_sda_low();
        let scl_rise = !self.scl_prev && ext_scl;
        let scl_fall = self.scl_prev && !ext_scl;
        let sda_fall = self.sda_prev && !ext_sda;
        let sda_rise = !self.sda_prev && ext_sda;

        if !self.in_txn {
            if self.scl_prev && ext_scl && sda_fall {
                // START: SDA падает при высоком SCL.
                self.in_txn = true;
                self.bit_cnt = 0;
                self.cur_byte = 0;
                self.rx_count = 0;
                self.pending = Pending::None;
                self.ack_active = false;
                self.read_next = false;
                self.read_active = false;
                self.read_bits = 0;
                self.sda_low_out = false;
            }
        } else if self.read_active {
            // Мастер тактирует биты кода клавиши (MSB-first), затем ACK/NACK и STOP.
            if scl_rise {
                self.read_bits = self.read_bits.saturating_add(1);
            } else if scl_fall {
                if self.read_bits < 8 {
                    let bit = (self.read_shift >> (7 - self.read_bits)) & 1;
                    self.sda_low_out = bit == 0;
                } else {
                    // 9-й такт: отпускаем линию (мастер шлёт NACK).
                    self.sda_low_out = false;
                }
            }
            if self.scl_prev && ext_scl && sda_rise {
                self.finish_txn();
            }
        } else if scl_fall && self.ack_active && self.bit_cnt >= 8 {
            // 9-й спад SCL: конец ACK; для команды чтения начинаем выдачу кода клавиши.
            self.ack_active = false;
            self.bit_cnt = 0;
            self.cur_byte = 0;
            if self.read_next {
                self.read_next = false;
                self.read_active = true;
                self.read_shift = self.key_data();
                self.read_bits = 0;
                self.sda_low_out = (self.read_shift & 0x80) == 0;
            }
        } else if self.scl_prev && ext_scl && sda_rise {
            // STOP: SDA растёт при высоком SCL.
            if self.ack_active {
                self.ack_errors += 1;
            }
            self.finish_txn();
        } else if scl_rise && self.in_txn {
            if self.bit_cnt < 8 {
                self.cur_byte = (self.cur_byte << 1) | (ext_sda as u8);
                self.bit_cnt += 1;
                if self.bit_cnt == 8 {
                    self.bytes_rx += 1;
                    self.on_byte_received();
                }
            }
        } else if scl_fall && self.in_txn {
            if self.bit_cnt >= 8 && !self.ack_active {
                // 8-й спад CLK после байта: выдаём ACK.
                self.ack_active = true;
            }
        }
        self.scl_prev = ext_scl;
        self.sda_prev = ext_sda;
        self.pull_sda_low() != out_before
    }
}

impl Default for Tm1650 {
    fn default() -> Self {
        Self::new()
    }
}
