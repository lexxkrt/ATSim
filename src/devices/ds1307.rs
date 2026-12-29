//! DS1307: часы реального времени (RTC) с интерфейсом I2C, 56 байт ОЗУ и выходом SQW/OUT.
//!
//! Модель поддерживает два способа подключения к МК:
//!  * аппаратный TWI (ATmega8) — обмен на уровне транзакций (см. `Sim::process_twi`);
//!  * программный I2C на любых выводах («бит-бэнг») — пофронтовый I2C-слейв (`update_pins`),
//!    который видит уровни линий SCL/SDA через электрическую модель схемы.

/// 7-битный адрес DS1307 на шине I2C (байт записи 0xD0, чтения 0xD1).
pub const DS1307_ADDR: u8 = 0x68;
pub const DS1307_RAM_LEN: usize = 56;

fn to_bcd(v: u8) -> u8 {
    ((v / 10) << 4) | (v % 10)
}

fn bcd_clamp(v: u8, max: u8) -> u8 {
    let tens = ((v >> 4) & 0x0F).min(9);
    let ones = (v & 0x0F).min(9);
    (tens * 10 + ones).min(max)
}

fn days_in_month(month: u8, year: u16) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if year % 4 == 0 {
                29
            } else {
                28
            }
        }
        _ => 31,
    }
}

/// Состояние аппаратного I2C-слейва (программный I2C на выводах GPIO).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum BusState {
    Idle,
    Addr,
    AddrAck,
    RxPtr,
    RxPtrAck,
    RxData,
    RxDataAck,
    TxData,
    TxAck,
}

#[derive(Clone, Debug)]
pub struct Ds1307 {
    // --- календарь и время (канонические значения) ---
    pub year: u16, // 2000..=2099
    pub month: u8, // 1..=12
    pub date: u8,  // 1..=31
    pub day: u8,   // день недели 1..=7 (1 = понедельник)
    pub hour: u8,  // 0..=23
    pub min: u8,   // 0..=59
    pub sec: u8,   // 0..=59
    /// CH = 1: генератор остановлен, регистры времени не идут.
    pub halted: bool,
    /// Формат часов в регистре 0x02: true — 12-часовой с AM/PM.
    pub mode12: bool,
    /// Регистр управления 0x07 (OUT, SQWE, RS1, RS0).
    pub control: u8,
    /// Указатель регистров (0x00..0x3F).
    pub ptr: u8,
    /// Пользовательское ОЗУ 0x08..0x3F (56 байт).
    pub ram: [u8; DS1307_RAM_LEN],

    // --- учёт времени по тактам симуляции ---
    ns_acc: u64,
    last_cycles: u64,

    // --- статистика для панели свойств/модулей ---
    pub transactions: u64,
    pub writes: u64,
    pub reads: u64,

    // --- пофронтовый I2C-слейв ---
    state: BusState,
    prev_scl: bool,
    prev_sda: bool,
    bit_idx: u8,
    shift: u8,
    rw: bool,
    sda_low: bool,
    tx_byte: u8,
    master_ack: bool,
}

impl Ds1307 {
    /// Новый экземпляр: часы остановлены (CH=1), 00:00:00 01.01.2026, четверг.
    pub fn new(id: u32) -> Self {
        let _ = id;
        Ds1307 {
            year: 2026,
            month: 1,
            date: 1,
            day: 4,
            hour: 0,
            min: 0,
            sec: 0,
            halted: true,
            mode12: false,
            control: 0,
            ptr: 0,
            ram: [0; DS1307_RAM_LEN],
            ns_acc: 0,
            last_cycles: 0,
            transactions: 0,
            writes: 0,
            reads: 0,
            state: BusState::Idle,
            prev_scl: true,
            prev_sda: true,
            bit_idx: 0,
            shift: 0,
            rw: false,
            sda_low: false,
            tx_byte: 0,
            master_ack: false,
        }
    }

    // ------------------------------------------------------------------
    // Время и календарь
    // ------------------------------------------------------------------

    fn tick_second(&mut self) {
        self.sec = self.sec.wrapping_add(1);
        if self.sec >= 60 {
            self.sec = 0;
            self.min = self.min.wrapping_add(1);
            if self.min >= 60 {
                self.min = 0;
                self.hour = self.hour.wrapping_add(1);
                if self.hour >= 24 {
                    self.hour = 0;
                    self.advance_date();
                }
            }
        }
    }

    fn advance_date(&mut self) {
        self.day = if (1..=7).contains(&self.day) {
            self.day % 7 + 1
        } else {
            1
        };
        self.date = self.date.saturating_add(1);
        let dim = days_in_month(self.month, self.year);
        if self.date > dim {
            self.date = 1;
            self.month += 1;
            if self.month > 12 {
                self.month = 1;
                self.year += 1;
                if self.year > 2099 {
                    self.year = 2000;
                }
            }
        }
    }

    /// Продвинуть часы по текущему номеру такта симуляции (с учётом clock_hz).
    pub fn advance(&mut self, now_cycles: u64, clock_hz: u32) {
        let dt = now_cycles.saturating_sub(self.last_cycles);
        self.last_cycles = now_cycles;
        if self.halted || dt == 0 {
            return;
        }
        let hz = clock_hz.max(1) as u128;
        let ns = (dt as u128 * 1_000_000_000u128) / hz;
        let mut acc = self.ns_acc as u128 + ns;
        while acc >= 1_000_000_000 {
            acc -= 1_000_000_000;
            self.tick_second();
        }
        self.ns_acc = acc as u64;
    }

    /// Задать дату и время (без изменения режима CH). Секунды начинаются с нуля дробной части.
    pub fn set_datetime(&mut self, year: u16, month: u8, date: u8, hour: u8, min: u8, sec: u8) {
        self.year = year.clamp(2000, 2099);
        self.month = month.clamp(1, 12);
        self.date = date.clamp(1, 31);
        self.hour = hour.min(23);
        self.min = min.min(59);
        self.sec = sec.min(59);
        self.ns_acc = 0;
    }

    /// Установить часы по локальному времени ПК (часы при этом запускаются).
    pub fn set_pc_time(&mut self) {
        let (y, mo, d, h, mi, s, wd) = pc_local_now();
        self.set_datetime(y, mo, d, h, mi, s);
        self.day = wd;
        self.halted = false;
    }

    /// Запустить (false) или остановить (true) генератор (бит CH).
    pub fn set_halted(&mut self, halted: bool) {
        if self.halted && !halted {
            self.ns_acc = 0;
        }
        self.halted = halted;
    }

    pub fn time_string(&self) -> String {
        format!("{:02}:{:02}:{:02}", self.hour, self.min, self.sec)
    }

    pub fn date_string(&self) -> String {
        format!("{:02}.{:02}.{:04}", self.date, self.month, self.year)
    }

    pub fn datetime_string(&self) -> String {
        format!("{} {}", self.time_string(), self.date_string())
    }

    /// Название дня недели (1 = понедельник … 7 = воскресенье).
    pub fn weekday_ru(&self) -> &'static str {
        match self.day {
            1 => "Пн",
            2 => "Вт",
            3 => "Ср",
            4 => "Чт",
            5 => "Пт",
            6 => "Сб",
            7 => "Вс",
            _ => "—",
        }
    }

    // ------------------------------------------------------------------
    // Регистры DS1307
    // ------------------------------------------------------------------

    /// Значение регистра `addr` (0x00..0x3F) с учётом текущего времени.
    pub fn reg(&self, addr: u8) -> u8 {
        match addr & 0x3F {
            0x00 => {
                let mut v = to_bcd(self.sec % 60);
                if self.halted {
                    v |= 0x80;
                }
                v
            }
            0x01 => to_bcd(self.min % 60),
            0x02 => {
                if self.mode12 {
                    let h12 = match self.hour % 12 {
                        0 => 12,
                        h => h,
                    };
                    let pm = if self.hour >= 12 { 0x20 } else { 0 };
                    0x40 | pm | to_bcd(h12)
                } else {
                    to_bcd(self.hour % 24) & 0x3F
                }
            }
            0x03 => self.day & 0x07,
            0x04 => to_bcd(self.date % 32),
            0x05 => to_bcd(self.month % 13),
            0x06 => to_bcd((self.year % 100) as u8),
            0x07 => self.control & 0x93,
            a => self.ram[(a - 8) as usize],
        }
    }

    /// Записать регистр `addr` (0x00..0x3F).
    pub fn write_reg(&mut self, addr: u8, val: u8) {
        match addr & 0x3F {
            0x00 => {
                self.halted = val & 0x80 != 0;
                self.sec = bcd_clamp(val & 0x7F, 59);
                self.ns_acc = 0;
            }
            0x01 => self.min = bcd_clamp(val & 0x7F, 59),
            0x02 => {
                if val & 0x40 != 0 {
                    // 12-часовой режим: бит 5 — PM, биты 4:0 — часы 1..12
                    self.mode12 = true;
                    let pm = val & 0x20 != 0;
                    let h12 = bcd_clamp(val & 0x1F, 12).max(1);
                    self.hour = match (h12, pm) {
                        (12, false) => 0,
                        (12, true) => 12,
                        (h, false) => h,
                        (h, true) => h + 12,
                    };
                } else {
                    self.mode12 = false;
                    self.hour = bcd_clamp(val & 0x3F, 23);
                }
            }
            0x03 => {
                let d = val & 0x07;
                self.day = if (1..=7).contains(&d) { d } else { 1 };
            }
            0x04 => self.date = bcd_clamp(val & 0x3F, 31).max(1),
            0x05 => self.month = bcd_clamp(val & 0x1F, 12).max(1),
            0x06 => self.year = 2000 + bcd_clamp(val, 99) as u16,
            0x07 => self.control = val & 0x93,
            a => self.ram[(a - 8) as usize] = val,
        }
    }

    /// Установить указатель регистров (первый байт после SLA+W).
    pub fn set_pointer(&mut self, p: u8) {
        self.ptr = p & 0x3F;
    }

    /// Прочитать текущий регистр и сдвинуть указатель (для аппаратного TWI-мастера).
    pub fn read_inc(&mut self) -> u8 {
        let v = self.reg(self.ptr);
        self.ptr = (self.ptr + 1) & 0x3F;
        self.reads += 1;
        v
    }

    /// Записать текущий регистр и сдвинуть указатель (для аппаратного TWI-мастера).
    pub fn write_inc(&mut self, val: u8) {
        let p = self.ptr;
        self.write_reg(p, val);
        self.ptr = (p + 1) & 0x3F;
        self.writes += 1;
    }

    // ------------------------------------------------------------------
    // Выход SQW/OUT (открытый коллектор: низкий уровень = притягиваем к земле)
    // ------------------------------------------------------------------

    /// Частота меандра на SQW при SQWE=1, Гц.
    pub fn sqw_freq_hz(&self) -> Option<u32> {
        if self.control & 0x10 == 0 {
            return None;
        }
        Some(match self.control & 0x03 {
            0 => 1,
            1 => 4096,
            2 => 8192,
            _ => 32768,
        })
    }

    /// Притягивает ли DS1307 вывод SQW/OUT к земле в данный момент.
    pub fn sqw_low(&self, now_cycles: u64, clock_hz: u32) -> bool {
        if self.control & 0x10 == 0 {
            // SQWE=0: на выходе логический уровень бита OUT (0 — низкий, 1 — отпущено)
            return self.control & 0x80 == 0;
        }
        if self.halted {
            return false;
        }
        let hz = clock_hz.max(1) as f64;
        let freq = self.sqw_freq_hz().unwrap_or(1) as f64;
        let phase = ((now_cycles as f64 / hz) * freq).fract();
        phase < 0.5
    }

    /// Ближайший момент смены уровня SQW в тактах (нужен только для 1 Гц,
    /// чтобы шина обновлялась без постоянной синхронизации).
    pub fn next_sqw_deadline(&self, now_cycles: u64, clock_hz: u32) -> Option<u64> {
        if self.halted || self.sqw_freq_hz() != Some(1) {
            return None;
        }
        let half = (clock_hz.max(1) as u64) / 2;
        if half == 0 {
            return None;
        }
        Some((now_cycles / half + 1) * half)
    }

    // ------------------------------------------------------------------
    // Программный I2C (пофронтовый слейв на выводах SCL/SDA)
    // ------------------------------------------------------------------

    pub fn pull_sda_low(&self) -> bool {
        self.sda_low
    }

    /// Сброс состояния шины (при сбросе МК); время, регистры и ОЗУ сохраняются.
    pub fn bus_reset(&mut self) {
        self.state = BusState::Idle;
        self.prev_scl = true;
        self.prev_sda = true;
        self.bit_idx = 0;
        self.shift = 0;
        self.sda_low = false;
        self.master_ack = false;
    }

    /// Обработать новые уровни линий (без учёта собственного притяжения SDA к земле).
    /// Возвращает true, если изменилось собственное состояние выхода SDA.
    pub fn update_pins(&mut self, ext_scl: bool, ext_sda: bool) -> bool {
        let old_low = self.sda_low;
        let prev_scl = self.prev_scl;
        let prev_sda = self.prev_sda;
        let mut st = self.state;

        if ext_scl && prev_scl {
            // SDA изменилась при высоком SCL: START или STOP
            if prev_sda && !ext_sda {
                st = BusState::Addr;
                self.bit_idx = 0;
                self.shift = 0;
                self.sda_low = false;
                self.transactions += 1;
            } else if !prev_sda && ext_sda {
                st = BusState::Idle;
                self.bit_idx = 0;
                self.sda_low = false;
            }
        } else if !prev_scl && ext_scl {
            // фронт SCL (рост): выборка SDA
            match st {
                BusState::Addr | BusState::RxPtr | BusState::RxData => {
                    self.shift = (self.shift << 1) | (ext_sda as u8);
                    self.bit_idx = self.bit_idx.saturating_add(1);
                }
                BusState::TxAck => {
                    self.master_ack = !ext_sda; // 0 = ACK от мастера
                }
                BusState::TxData => {
                    self.bit_idx = self.bit_idx.saturating_add(1);
                }
                _ => {}
            }
        } else if prev_scl && !ext_scl {
            // спад SCL: смена бита/состояния
            match st {
                BusState::Addr => {
                    if self.bit_idx == 8 {
                        let byte = self.shift;
                        if (byte >> 1) == DS1307_ADDR {
                            self.rw = byte & 1 != 0;
                            self.sda_low = true; // ACK
                            st = BusState::AddrAck;
                        } else {
                            st = BusState::Idle;
                            self.sda_low = false;
                        }
                    }
                }
                BusState::AddrAck => {
                    self.sda_low = false;
                    if self.rw {
                        self.tx_byte = self.read_inc();
                        self.bit_idx = 0;
                        self.sda_low = (self.tx_byte & 0x80) == 0;
                        st = BusState::TxData;
                    } else {
                        self.bit_idx = 0;
                        self.shift = 0;
                        st = BusState::RxPtr;
                    }
                }
                BusState::RxPtr => {
                    if self.bit_idx == 8 {
                        self.set_pointer(self.shift);
                        self.sda_low = true; // ACK
                        st = BusState::RxPtrAck;
                    }
                }
                BusState::RxPtrAck => {
                    self.sda_low = false;
                    self.bit_idx = 0;
                    self.shift = 0;
                    st = BusState::RxData;
                }
                BusState::RxData => {
                    if self.bit_idx == 8 {
                        self.write_inc(self.shift);
                        self.sda_low = true; // ACK
                        st = BusState::RxDataAck;
                    }
                }
                BusState::RxDataAck => {
                    self.sda_low = false;
                    self.bit_idx = 0;
                    self.shift = 0;
                    st = BusState::RxData;
                }
                BusState::TxData => {
                    if self.bit_idx >= 8 {
                        // байт передан: отпускаем SDA для ACK/NACK мастера
                        self.sda_low = false;
                        st = BusState::TxAck;
                    } else {
                        let bit = (self.tx_byte >> (7 - self.bit_idx)) & 1;
                        self.sda_low = bit == 0;
                    }
                }
                BusState::TxAck => {
                    if self.master_ack {
                        self.tx_byte = self.read_inc();
                        self.bit_idx = 0;
                        self.sda_low = (self.tx_byte & 0x80) == 0;
                        st = BusState::TxData;
                    } else {
                        self.sda_low = false;
                        st = BusState::Idle;
                    }
                }
                BusState::Idle => {
                    self.sda_low = false;
                }
            }
        }

        self.state = st;
        self.prev_scl = ext_scl;
        self.prev_sda = ext_sda;
        self.sda_low != old_low
    }
}

// ---------------------------------------------------------------------------
// Текущее локальное время ПК (для кнопки «Установить время ПК»)
// ---------------------------------------------------------------------------

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    // Алгоритм Говарда Хиннанта: z — число дней от 1970-01-01.
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m as u32, d as u32)
}

#[cfg(windows)]
fn local_utc_offset_minutes() -> Option<i32> {
    #[repr(C)]
    struct SystemTime16 {
        w_year: u16,
        w_month: u16,
        w_day_of_week: u16,
        w_day: u16,
        w_hour: u16,
        w_minute: u16,
        w_second: u16,
        w_milliseconds: u16,
    }
    #[repr(C)]
    struct TzInfo {
        bias: i32,
        standard_name: [u16; 32],
        standard_date: SystemTime16,
        standard_bias: i32,
        daylight_name: [u16; 32],
        daylight_date: SystemTime16,
        daylight_bias: i32,
    }
    extern "system" {
        fn GetTimeZoneInformation(lp_time_zone_information: *mut TzInfo) -> u32;
    }
    // Возвращает смещение локального времени от UTC в минутах.
    let mut tz: TzInfo = unsafe { std::mem::zeroed() };
    let r = unsafe { GetTimeZoneInformation(&mut tz) };
    let bias = if r == 2 {
        tz.bias.wrapping_add(tz.daylight_bias)
    } else {
        tz.bias.wrapping_add(tz.standard_bias)
    };
    Some(-bias)
}

#[cfg(not(windows))]
fn local_utc_offset_minutes() -> Option<i32> {
    None
}

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let doy = ((153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1) as u64;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

/// День недели для даты (1 = понедельник … 7 = воскресенье).
pub fn weekday_from_date(year: u16, month: u8, date: u8) -> u8 {
    let days = days_from_civil(year as i64, month.clamp(1, 12) as u32, date.clamp(1, 31) as u32);
    ((days + 3).rem_euclid(7) + 1) as u8
}

/// Локальные дата и время ПК: (год, месяц, число, часы, минуты, секунды, день недели 1..7).
pub fn pc_local_now() -> (u16, u8, u8, u8, u8, u8, u8) {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0) as i64;
    let offset = local_utc_offset_minutes().unwrap_or(0) as i64;
    let local = secs + offset * 60;
    let days = local.div_euclid(86_400);
    let sod = local.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    let hour = (sod / 3600) as u8;
    let min = ((sod % 3600) / 60) as u8;
    let sec = (sod % 60) as u8;
    // 1970-01-01 — четверг; нумерация 1 = понедельник … 7 = воскресенье.
    let dow = ((days + 3).rem_euclid(7) + 1) as u8;
    let year = y.clamp(2000, 2099) as u16;
    (year, m as u8, d as u8, hour, min, sec, dow)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bcd_roundtrip() {
        for v in [0u8, 1, 9, 10, 23, 42, 59] {
            assert_eq!(bcd_clamp(to_bcd(v), 99), v);
        }
        assert_eq!(bcd_clamp(0x7B, 59), 59); // защита от неверного BCD
    }

    #[test]
    fn tick_and_calendar_rollover() {
        let mut d = Ds1307::new(1);
        d.set_datetime(2026, 12, 27, 23, 59, 58);
        d.day = 7; // воскресенье
        d.set_halted(false);
        let hz = 1_000_000u32;
        d.advance(1_000_000, hz); // +1 с
        assert_eq!(d.time_string(), "23:59:59");
        assert_eq!(d.date_string(), "27.12.2026");
        d.advance(2_000_000, hz); // +1 с → новые сутки
        assert_eq!(d.time_string(), "00:00:00");
        assert_eq!(d.date_string(), "28.12.2026");
        assert_eq!(d.day, 1, "день недели 7 → 1");
    }

    #[test]
    fn leap_year_february() {
        let mut d = Ds1307::new(1);
        d.set_datetime(2028, 2, 28, 23, 59, 59);
        d.set_halted(false);
        d.advance(1_000_000_000, 1_000_000); // +1000 с
        assert_eq!(d.date_string(), "29.02.2028");
        assert_eq!(d.time_string(), "00:16:39");
        // 2026 — не високосный: 28.02 → 01.03
        d.set_datetime(2026, 2, 28, 23, 59, 59);
        d.advance(2_000_000_000, 1_000_000);
        assert_eq!(d.date_string(), "01.03.2026");
    }

    #[test]
    fn clock_halt_freezes_time() {
        let mut d = Ds1307::new(1);
        d.set_datetime(2026, 1, 1, 10, 0, 0);
        assert!(d.halted, "новый DS1307 остановлен (CH=1)");
        d.advance(5_000_000, 1_000_000);
        assert_eq!(d.time_string(), "10:00:00");
        d.set_halted(false);
        d.advance(6_000_000, 1_000_000);
        assert_eq!(d.time_string(), "10:00:01");
    }

    #[test]
    fn registers_and_formats() {
        let mut d = Ds1307::new(1);
        // Запись как от прошивки: 27.12.2026, вс, 12:34:56, CH=0
        d.write_reg(0x00, 0x56);
        d.write_reg(0x01, 0x34);
        d.write_reg(0x02, 0x12);
        d.write_reg(0x03, 0x07);
        d.write_reg(0x04, 0x27);
        d.write_reg(0x05, 0x12);
        d.write_reg(0x06, 0x26);
        assert!(!d.halted);
        assert_eq!(d.datetime_string(), "12:34:56 27.12.2026");
        assert_eq!(d.day, 7);
        assert_eq!(d.reg(0x00), 0x56);
        assert_eq!(d.reg(0x02), 0x12);
        assert_eq!(d.reg(0x06), 0x26);
        // 12-часовой режим: 12:34:56 = 12:34:56 PM → регистр 0x02 = 0x40|0x20|0x12
        d.mode12 = true;
        assert_eq!(d.reg(0x02), 0x72);
        d.write_reg(0x02, 0x40 | 0x20 | 0x12); // 12 PM
        assert_eq!(d.hour, 12);
        d.write_reg(0x02, 0x40 | 0x12); // 12 AM
        assert_eq!(d.hour, 0);
        d.write_reg(0x02, 0x40 | 0x20 | 0x01); // 1 PM
        assert_eq!(d.hour, 13);
        // CH останавливает часы
        d.write_reg(0x00, 0x80 | 0x30);
        assert!(d.halted);
        assert_eq!(d.sec, 30);
        assert_eq!(d.reg(0x00), 0xB0);
        // ОЗУ и управление
        d.write_reg(0x07, 0xFF);
        assert_eq!(d.reg(0x07), 0x93);
        d.write_reg(0x08, 0xA5);
        d.write_reg(0x3F, 0x5A);
        assert_eq!(d.reg(0x08), 0xA5);
        assert_eq!(d.reg(0x3F), 0x5A);
        assert_eq!(d.ram[55], 0x5A);
    }

    #[test]
    fn pointer_autoincrement_and_wrap() {
        let mut d = Ds1307::new(1);
        d.set_pointer(0x3E);
        d.write_inc(0x11);
        d.write_inc(0x22);
        assert_eq!(d.ptr, 0, "указатель переходит с 0x3F на 0x00");
        assert_eq!(d.ram[54], 0x11);
        assert_eq!(d.ram[55], 0x22);
        assert_eq!(d.sec, 0, "байт по адресу 0x00 — регистр секунд");
    }

    #[test]
    fn sqw_open_drain_and_pc_time() {
        let mut d = Ds1307::new(1);
        d.write_reg(0x07, 0x00); // SQWE=0, OUT=0 → низкий
        assert_eq!(d.sqw_freq_hz(), None);
        assert!(d.sqw_low(0, 8_000_000));
        d.write_reg(0x07, 0x80); // OUT=1 → отпущено
        assert!(!d.sqw_low(0, 8_000_000));
        d.set_halted(false);
        d.write_reg(0x07, 0x10); // SQWE=1, RS=00 → 1 Гц
        assert_eq!(d.sqw_freq_hz(), Some(1));
        let hz = 8_000_000u64;
        assert!(d.sqw_low(0, hz as u32));
        assert!(!d.sqw_low(hz / 2 + 10, hz as u32));
        assert!(d.sqw_low(hz + 10, hz as u32));
        assert_eq!(d.next_sqw_deadline(0, hz as u32), Some(hz / 2));
        let (y, mo, dd, h, mi, s, wd) = pc_local_now();
        assert!((2024..=2099).contains(&y));
        assert!((1..=12).contains(&mo) && (1..=31).contains(&dd));
        assert!(h < 24 && mi < 60 && s < 60 && (1..=7).contains(&wd));
        assert_eq!(weekday_from_date(2026, 1, 1), 4, "01.01.2026 — четверг");
        assert_eq!(weekday_from_date(2026, 12, 27), 7, "27.12.2026 — воскресенье");
        assert_eq!(weekday_from_date(2024, 2, 29), 4, "29.02.2024 — четверг");
    }
}
