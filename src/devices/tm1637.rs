//! Модель драйвера TM1637 (4-разрядный 7-сегментный индикатор, 2-проводной интерфейс).
//!
//! CLK/DIO — линии с подтяжкой к питанию. DIO дополнительно притягивается микросхемой
//! к земле на 9-м такте (ACK). Команды и данные принимаются, пока мастер «отпускает» DIO.

#[derive(Clone, Debug)]
pub struct Tm1637 {
    pub ram: [u8; 6],
    pub on: bool,
    pub brightness: u8,
    pub auto_inc: bool,
    pub clock_colon: bool,
    /// Счётчики для отладки/панели данных
    pub bytes_rx: u64,
    pub transactions: u64,
    pub ack_errors: u32,

    // декодер шины
    clk_prev: bool,
    dio_prev: bool,
    in_txn: bool,
    bit_cnt: u8,
    cur_byte: u8,
    rx_bytes: Vec<u8>,
    ack_active: bool,
    addr: u8,
    data_mode: bool,
}

impl Tm1637 {
    pub fn new() -> Self {
        let mut t = Tm1637 {
            ram: [0; 6],
            on: false,
            brightness: 7,
            auto_inc: true,
            clock_colon: false,
            bytes_rx: 0,
            transactions: 0,
            ack_errors: 0,
            clk_prev: true,
            dio_prev: true,
            in_txn: false,
            bit_cnt: 0,
            cur_byte: 0,
            rx_bytes: Vec::new(),
            ack_active: false,
            addr: 0,
            data_mode: false,
        };
        t.reset();
        t
    }

    pub fn reset(&mut self) {
        self.ram = [0; 6];
        self.on = false;
        self.brightness = 7;
        self.auto_inc = true;
        self.bytes_rx = 0;
        self.transactions = 0;
        self.ack_errors = 0;
        self.clk_prev = true;
        self.dio_prev = true;
        self.in_txn = false;
        self.bit_cnt = 0;
        self.cur_byte = 0;
        self.rx_bytes.clear();
        self.ack_active = false;
        self.addr = 0;
        self.data_mode = false;
    }

    /// Притягивает ли TM1637 линию DIO к земле (ACK).
    pub fn pull_dio_low(&self) -> bool {
        self.ack_active
    }

    /// Обновление по уровням внешних линий (без учёта собственного ACK).
    /// Возвращает true, если изменилось состояние ACK.
    pub fn update(&mut self, ext_clk: bool, ext_dio: bool) -> bool {
        let ack_before = self.ack_active;
        let clk_rise = !self.clk_prev && ext_clk;
        let clk_fall = self.clk_prev && !ext_clk;
        let dio_fall = self.dio_prev && !ext_dio;
        let dio_rise = !self.dio_prev && ext_dio;

        if !self.in_txn {
            if self.clk_prev && ext_clk && dio_fall {
                // START: DIO падает при высоком CLK
                self.in_txn = true;
                self.bit_cnt = 0;
                self.cur_byte = 0;
                self.rx_bytes.clear();
                self.ack_active = false;
                self.data_mode = false;
            }
        } else if clk_fall && self.ack_active && self.bit_cnt >= 8 {
            // 9-й спад CLK: конец ACK, начинаем приём следующего байта
            self.ack_active = false;
            self.bit_cnt = 0;
            self.cur_byte = 0;
        } else if self.clk_prev && ext_clk && dio_rise {
            // STOP: DIO растёт при высоком CLK
            if self.ack_active {
                self.ack_errors += 1;
            }
            self.process_txn();
            self.in_txn = false;
            self.ack_active = false;
            self.bit_cnt = 0;
            self.data_mode = false;
        } else if clk_rise && self.in_txn {
            if self.bit_cnt < 8 {
                if ext_dio {
                    self.cur_byte |= 1 << self.bit_cnt;
                }
                self.bit_cnt += 1;
                if self.bit_cnt == 8 {
                    self.rx_bytes.push(self.cur_byte);
                    self.bytes_rx += 1;
                }
            }
        } else if clk_fall && self.in_txn {
            if self.bit_cnt >= 8 && !self.ack_active {
                // 8-й спад CLK после байта: выдаём ACK
                self.ack_active = true;
            }
        }
        self.clk_prev = ext_clk;
        self.dio_prev = ext_dio;
        self.ack_active != ack_before
    }

    fn process_txn(&mut self) {
        if self.rx_bytes.is_empty() {
            return;
        }
        self.transactions += 1;
        let bytes = std::mem::take(&mut self.rx_bytes);
        let mut data_mode = false;
        for b in bytes {
            if !data_mode {
                match b {
                    0x40..=0x4F => {
                        // команда данных
                        self.auto_inc = (b & 0x02) == 0;
                    }
                    0xC0..=0xC5 => {
                        self.addr = (b & 0x07).min(5);
                        data_mode = true;
                    }
                    0x88..=0x8F => {
                        self.on = true;
                        self.brightness = b & 0x07;
                    }
                    0x80..=0x87 => {
                        self.on = false;
                        self.brightness = b & 0x07;
                    }
                    _ => {
                        // данные без команды адреса в этом же транзакте
                        data_mode = true;
                        self.write_data(b);
                    }
                }
            } else {
                self.write_data(b);
            }
        }
    }

    fn write_data(&mut self, b: u8) {
        let a = self.addr as usize;
        if a < self.ram.len() {
            self.ram[a] = b;
        }
        if self.auto_inc {
            self.addr = (self.addr + 1) % 6;
        }
    }

    /// Текстовая расшифровка знакомест (для панели данных и свойств).
    /// На типовом 4-разрядном модуле двоеточие подключено к биту 7 второго знакоместа,
    /// поэтому `ram[1] & 0x80` отображается как ':' (остальные — как точка).
    pub fn text(&self) -> String {
        let mut s = String::new();
        for i in 0..4 {
            let seg = self.ram[i];
            let ch = seg_to_char(seg & 0x7F);
            s.push(ch);
            if seg & 0x80 != 0 {
                if i == 1 {
                    s.push(':');
                } else {
                    s.push('.');
                }
            }
        }
        s.trim_end().to_string()
    }
}

pub fn seg_to_char(seg: u8) -> char {
    match seg & 0x7F {
        0x00 => ' ',
        0x3F => '0',
        0x06 => '1',
        0x5B => '2',
        0x4F => '3',
        0x66 => '4',
        0x6D => '5',
        0x7D => '6',
        0x07 => '7',
        0x7F => '8',
        0x6F => '9',
        0x77 => 'A',
        0x7C => 'b',
        0x39 => 'C',
        0x5E => 'd',
        0x79 => 'E',
        0x71 => 'F',
        0x3D => 'G',
        0x76 => 'H',
        0x30 => 'I',
        0x1E => 'J',
        0x70 => 'L',
        0x37 => 'M',
        0x54 => 'n',
        0x5C => 'o',
        0x73 => 'P',
        0x50 => 'r',
        0x78 => 't',
        0x3E => 'U',
        0x1C => 'y',
        0x40 => '-',
        0x08 => '_',
        _ => '*',
    }
}
