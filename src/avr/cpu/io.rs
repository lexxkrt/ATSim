//! Доступ к памяти данных и регистрам ввода-вывода (с побочными эффектами).

use super::*;

fn port_ios(chip: Chip) -> &'static [(u8, u8, u8)] {
    match chip {
        // (PINx, DDRx, PORTx) — адреса в пространстве ввода-вывода
        Chip::Attiny13 => &[(0x16, 0x17, 0x18)],
        // ATtiny2313: Port D (0x10..0x12), Port B (0x16..0x18), Port A (0x19..0x1B).
        Chip::Attiny2313 => &[(0x10, 0x11, 0x12), (0x16, 0x17, 0x18), (0x19, 0x1A, 0x1B)],
        Chip::Atmega8 => &[(0x10, 0x11, 0x12), (0x13, 0x14, 0x15), (0x16, 0x17, 0x18)],
    }
}

/// Есть ли у МК USART (ATmega8, ATtiny2313): UDR=0x0C, UCSRA=0x0B, UCSRB=0x0A.
fn has_usart(chip: Chip) -> bool {
    matches!(chip, Chip::Atmega8 | Chip::Attiny2313)
}

impl Cpu {
    #[inline]
    pub fn mem_read(&mut self, addr: u16) -> u8 {
        let a = addr as usize;
        if a < 0x20 {
            self.data[a]
        } else if a < 0x60 {
            self.io_read((a - 0x20) as u8)
        } else if a < self.data.len() {
            self.data[a]
        } else {
            0
        }
    }

    #[inline]
    pub fn mem_write(&mut self, addr: u16, val: u8) {
        let a = addr as usize;
        if a < 0x20 {
            self.data[a] = val;
        } else if a < 0x60 {
            self.io_write((a - 0x20) as u8, val);
        } else if a < self.data.len() {
            self.data[a] = val;
        }
    }

    /// Запись TWCR (I/O 0x36, адрес данных 0x56, только ATmega8).
    /// Реальная передача по шине выполняется в Sim::sync: команда ставится в очередь.
    /// Адреса TWI у ATmega8: TWBR=0x20, TWSR=0x21, TWAR=0x22, TWDR=0x23, TWCR=0x56.
    fn write_twcr(&mut self, val: u8) {
        let old = self.data[0x56];
        let twint_w = val & 0x80 != 0;
        let twen = val & 0x04 != 0;
        // Постоянно хранимые биты: TWEA (0x40), TWEN (0x04), TWIE (0x01).
        let mut nv = val & 0x45;
        if twint_w && twen {
            // START / повторный START / STOP / передача или приём байта
            self.twi_req = Some(val);
            self.data[0x56] = nv; // TWINT снимается; Sim выставит его по завершении команды
            self.pin_dirty = true; // разбудить цикл симуляции для синхронизации шины
        } else {
            // Запись 0 в TWINT не сбрасывает флаг; запись 1 при выключенном TWI — сбрасывает.
            if !twint_w {
                nv |= old & 0x80;
            }
            self.data[0x56] = nv;
        }
    }

    pub(crate) fn io_read(&mut self, io: u8) -> u8 {
        let a = 0x20 + io as usize;
        match io {
            0x3F => self.sreg,
            0x3D => self.sp as u8,
            0x3E => (self.sp >> 8) as u8,
            0x32 => self.t0_count as u8,
            0x24 if self.chip == Chip::Atmega8 => self.t2_count as u8,
            // TCNT1L/TCNT1H: у ATmega8 и ATtiny2313 это io 0x2C/0x2D (данные 0x4C/0x4D).
            0x2C if matches!(self.chip, Chip::Atmega8 | Chip::Attiny2313) => self.t1_count as u8,
            0x2D if matches!(self.chip, Chip::Atmega8 | Chip::Attiny2313) => (self.t1_count >> 8) as u8,
            0x0C if has_usart(self.chip) => {
                if self.rx_full {
                    self.rx_full = false;
                    self.data[0x2B] &= !0x80;
                    self.rx_byte
                } else {
                    self.data[a]
                }
            }
            // UCSRC/UBRRH: у ATmega8 общий адрес io 0x20 с битом URSEL,
            // у ATtiny2313 — отдельные регистры UBRRH (0x02) и UCSRC (0x03) без URSEL.
            0x20 if self.chip == Chip::Atmega8 => self.uart_ucsrc,
            0x02 if self.chip == Chip::Attiny2313 => self.uart_ubrrh,
            0x03 if self.chip == Chip::Attiny2313 => self.uart_ucsrc & 0x7F,
            _ => self.data[a],
        }
    }

    pub(crate) fn io_write(&mut self, io: u8, val: u8) {
        let a = 0x20 + io as usize;

        // GPIO: PINx (toggle), DDRx, PORTx
        for &(pin_io, ddr_io, port_io) in port_ios(self.chip) {
            if io == pin_io {
                self.data[0x20 + port_io as usize] ^= val;
                self.pin_dirty = true;
                return;
            }
            if io == ddr_io || io == port_io {
                self.data[a] = val;
                self.pin_dirty = true;
                return;
            }
        }

        match io {
            0x3F => self.sreg = val,
            0x3D => self.sp = (self.sp & 0xFF00) | val as u16,
            0x3E => self.sp = (self.sp & 0x00FF) | ((val as u16) << 8),
            0x3A => {
                // GIFR: сброс флагов записью единицы
                let mask = match self.chip {
                    Chip::Attiny13 => 0x60,
                    Chip::Attiny2313 => 0xE0, // INTF1, INTF0, PCIF
                    Chip::Atmega8 => 0xC0,
                };
                self.data[0x5A] &= !(val & mask);
            }
            0x38 => {
                // TIFR: сброс флагов записью единицы
                self.data[0x58] &= !val;
            }
            0x32 => self.t0_count = val as u16,
            0x24 if self.chip == Chip::Atmega8 => self.t2_count = val as u16,
            0x2C if matches!(self.chip, Chip::Atmega8 | Chip::Attiny2313) => {
                self.t1_count = (self.t1_count & 0xFF00) | val as u16;
            }
            0x2D if matches!(self.chip, Chip::Atmega8 | Chip::Attiny2313) => {
                self.t1_count = (self.t1_count & 0x00FF) | ((val as u16) << 8);
            }
            // ADCSRA есть только у ATtiny13 и ATmega8; у ATtiny2313 по адресу io 0x06 — CLKPR.
            0x06 if self.chip != Chip::Attiny2313 => {
                // ADCSRA
                let old = self.data[0x26];
                let mut nv = val & !0x10;
                let mut adif = (old & 0x10 != 0) && (val & 0x10 == 0);
                if val & 0x80 != 0 && val & 0x40 != 0 {
                    self.start_adc(self.data[0x27]);
                    adif = true;
                    nv &= !0x40; // ADSC сбрасывается по завершении преобразования
                }
                if adif {
                    nv |= 0x10;
                }
                self.data[0x26] = nv;
            }
            0x0C if has_usart(self.chip) => {
                // UDR
                self.data[0x2C] = val;
                let txen = self.data[0x2A] & 0x08 != 0;
                if txen {
                    self.data[0x2B] |= 0x60; // UDRE | TXC
                    if self.tx_log.len() < (1 << 20) {
                        self.tx_log.push(val);
                    }
                }
            }
            0x0B if has_usart(self.chip) => {
                // UCSRA: TXC сбрасывается записью 1; U2X доступен для записи; остальные флаги только для чтения
                let old = self.data[0x2B];
                let mut nv = old & !(0x02 | 0x40);
                nv |= val & 0x02;
                if old & 0x40 != 0 && val & 0x40 == 0 {
                    nv |= 0x40;
                }
                self.data[0x2B] = nv;
            }
            0x0A if has_usart(self.chip) => {
                self.data[0x2A] = val;
            }
            0x20 if self.chip == Chip::Atmega8 => {
                // UCSRC / UBRRH (ATmega8): общий адрес, выбор по биту URSEL (7)
                if val & 0x80 != 0 {
                    self.uart_ucsrc = val;
                } else {
                    self.uart_ubrrh = val;
                }
            }
            0x02 if self.chip == Chip::Attiny2313 => {
                // UBRRH (ATtiny2313): младшие 4 бита UBRR[11:8] (отдельный адрес, без URSEL).
                self.uart_ubrrh = val & 0x0F;
            }
            0x03 if self.chip == Chip::Attiny2313 => {
                // UCSRC (ATtiny2313): формат кадра (отдельный адрес, без URSEL).
                self.uart_ucsrc = val & 0x7F;
            }
            0x1C => self.write_eecr(val),
            // TWI (только ATmega8): TWBR=0x20, TWSR=0x21, TWAR=0x22, TWDR=0x23, TWCR=0x56
            0x01 if self.chip == Chip::Atmega8 => {
                // TWSR: программно доступны только биты предделителя TWPS1:0
                self.data[0x21] = (self.data[0x21] & 0xF8) | (val & 0x03);
            }
            0x36 if self.chip == Chip::Atmega8 => self.write_twcr(val),
            _ => self.data[a] = val,
        }
    }

    fn write_eecr(&mut self, val: u8) {
        // EEMWE (бит 2) разрешает запись EEWE (бит 1) в течение 4 тактов
        if val & 0x04 != 0 {
            self.eemwe_cycle = Some(self.cycles);
        }
        let mut wrote = false;
        if val & 0x02 != 0 {
            if let Some(c) = self.eemwe_cycle {
                if self.cycles.wrapping_sub(c) <= 4 {
                    let ea = self.ee_address();
                    let ed = self.data[0x3D];
                    if let Some(cell) = self.eeprom.get_mut(ea) {
                        *cell = ed;
                    }
                    wrote = true;
                }
            }
            self.eemwe_cycle = None;
        } else if val & 0x04 == 0 {
            self.eemwe_cycle = None;
        }
        if val & 0x01 != 0 {
            let ea = self.ee_address();
            self.data[0x3D] = self.eeprom.get(ea).copied().unwrap_or(0xFF);
        }
        // EEWE и EERE всегда читаются как 0 (операция завершается мгновенно)
        self.data[0x3C] = if wrote { val & 0x08 } else { val & 0x0C };
    }

    fn ee_address(&self) -> usize {
        if matches!(self.chip, Chip::Attiny13 | Chip::Attiny2313) {
            // Один регистр EEAR (io 0x1E): 64 Б у ATtiny13, 128 Б у ATtiny2313.
            (self.data[0x3E] as usize) & (self.eeprom.len() - 1)
        } else {
            (((self.data[0x3F] as usize) << 8) | self.data[0x3E] as usize) & (self.eeprom.len() - 1)
        }
    }

    fn start_adc(&mut self, admux: u8) {
        let (mux, vref): (u8, f32) = match self.chip {
            Chip::Attiny13 => (
                admux & 0x03,
                if admux & 0x40 != 0 { 1.1 } else { 5.0 },
            ),
            // У ATtiny2313 нет АЦП; запись ADCSRA для него не обрабатывается (CLKPR).
            Chip::Attiny2313 => (0, 5.0),
            Chip::Atmega8 => (
                admux & 0x0F,
                if (admux >> 6) & 3 == 3 { 2.56 } else { 5.0 },
            ),
        };
        let v = match self.chip {
            Chip::Atmega8 if mux == 14 => 1.22,
            Chip::Atmega8 if mux == 15 => 0.0,
            _ => self.analog.get(mux as usize).copied().unwrap_or(0.0),
        };
        let res = ((v.max(0.0) / vref) * 1024.0).round().clamp(0.0, 1023.0) as u16;
        if admux & 0x20 != 0 {
            // ADLAR: выравнивание влево
            self.data[0x24] = ((res << 6) & 0xFF) as u8;
            self.data[0x25] = (res >> 2) as u8;
        } else {
            self.data[0x24] = res as u8;
            self.data[0x25] = (res >> 8) as u8;
        }
    }
}
