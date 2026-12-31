//! Интерпретатор системы команд AVR (AVRe, 16-битные инструкции).
//! Поддерживаются ATtiny13, ATtiny2313 и ATmega8: GPIO, таймеры/счётчики, АЦП
//! (ATtiny13/ATmega8), USART (ATtiny2313/ATmega8), EEPROM.

use crate::avr::{parse_intel_hex, Chip, DeviceInfo};
use std::collections::VecDeque;

mod exec;
mod io;
mod timers;

pub const FLAG_C: u8 = 0x01;
pub const FLAG_Z: u8 = 0x02;
pub const FLAG_N: u8 = 0x04;
pub const FLAG_V: u8 = 0x08;
pub const FLAG_S: u8 = 0x10;
pub const FLAG_H: u8 = 0x20;
pub const FLAG_T: u8 = 0x40;
pub const FLAG_I: u8 = 0x80;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Port {
    A,
    B,
    C,
    D,
}

#[derive(Clone, Copy, Debug)]
pub struct GpioId {
    pub port: Port,
    pub bit: u8,
    pub name: &'static str,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PinDrive {
    HighZ,
    PullUp,
    Low,
    High,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum IrqSrc {
    Int0,
    Int1,
    Pcint,
    Tim0Ovf,
    Tim0CompA,
    Tim0CompB,
    Tim1Capt,
    Tim1CompA,
    Tim1CompB,
    Tim1Ovf,
    Tim2Ovf,
    Tim2Comp,
    Adc,
    UartRx,
    UartUdre,
    UartTx,
    EeReady,
    Twi,
}

const fn bit(mask: u8, on: bool) -> u8 {
    if on {
        mask
    } else {
        0
    }
}

#[inline]
fn sext12(v: u16) -> i32 {
    (((v & 0x0FFF) << 4) as i16 >> 4) as i32
}
#[inline]
fn sext7(v: u16) -> i32 {
    (((v & 0x7F) << 9) as i16 >> 9) as i32
}

pub struct Cpu {
    pub chip: Chip,
    pub info: DeviceInfo,
    pub flash: Vec<u16>,
    pub flash_bytes: Vec<u8>,
    pub data: Vec<u8>,
    pub eeprom: Vec<u8>,
    pub pc: usize,
    pub cycles: u64,
    pub sreg: u8,
    pub sp: u16,
    pub pin_dirty: bool,
    pub gpio: Vec<GpioId>,
    prev_levels: Vec<bool>,
    /// Напряжения на аналоговых входах АЦП (каналы 0..15), В.
    pub analog: [f32; 16],

    t0_count: u16,
    t0_ps: u32,
    t0_down: bool,
    t2_count: u16,
    t2_ps: u32,
    t2_down: bool,
    t1_count: u16,
    t1_ps: u32,

    rx_queue: VecDeque<u8>,
    rx_byte: u8,
    rx_full: bool,
    uart_ucsrc: u8,
    uart_ubrrh: u8,
    tx_log: Vec<u8>,

    pub(crate) eemwe_cycle: Option<u64>,
    irq_block: bool,
    pub total_instructions: u64,
    /// Отложенная команда аппаратного TWI (запись TWCR с TWINT=1 и TWEN=1).
    /// Обрабатывается в Sim::sync, где доступны шина и устройства на ней.
    twi_req: Option<u8>,
}

impl Cpu {
    pub fn new(chip: Chip) -> Self {
        let info = chip.info();
        let mut gpio = Vec::new();
        let names: &[(&str, Port, u8)] = match chip {
            Chip::Attiny13 => &[
                ("PB0", Port::B, 0),
                ("PB1", Port::B, 1),
                ("PB2", Port::B, 2),
                ("PB3", Port::B, 3),
                ("PB4", Port::B, 4),
                ("PB5", Port::B, 5),
            ],
            Chip::Attiny2313 => &[
                ("PB0", Port::B, 0),
                ("PB1", Port::B, 1),
                ("PB2", Port::B, 2),
                ("PB3", Port::B, 3),
                ("PB4", Port::B, 4),
                ("PB5", Port::B, 5),
                ("PB6", Port::B, 6),
                ("PB7", Port::B, 7),
                ("PD0", Port::D, 0),
                ("PD1", Port::D, 1),
                ("PD2", Port::D, 2),
                ("PD3", Port::D, 3),
                ("PD4", Port::D, 4),
                ("PD5", Port::D, 5),
                ("PD6", Port::D, 6),
                ("PA0", Port::A, 0),
                ("PA1", Port::A, 1),
                ("PA2", Port::A, 2),
            ],
            Chip::Atmega8 => &[
                ("PB0", Port::B, 0),
                ("PB1", Port::B, 1),
                ("PB2", Port::B, 2),
                ("PB3", Port::B, 3),
                ("PB4", Port::B, 4),
                ("PB5", Port::B, 5),
                ("PC0", Port::C, 0),
                ("PC1", Port::C, 1),
                ("PC2", Port::C, 2),
                ("PC3", Port::C, 3),
                ("PC4", Port::C, 4),
                ("PC5", Port::C, 5),
                ("PC6", Port::C, 6),
                ("PD0", Port::D, 0),
                ("PD1", Port::D, 1),
                ("PD2", Port::D, 2),
                ("PD3", Port::D, 3),
                ("PD4", Port::D, 4),
                ("PD5", Port::D, 5),
                ("PD6", Port::D, 6),
                ("PD7", Port::D, 7),
            ],
        };
        for (name, port, b) in names {
            gpio.push(GpioId {
                port: *port,
                bit: *b,
                name,
            });
        }
        let mut cpu = Cpu {
            chip,
            info,
            flash: vec![0xFFFF; info.flash_words],
            flash_bytes: vec![0xFF; info.flash_bytes],
            data: vec![0; 0x60 + info.sram_size],
            eeprom: vec![0xFF; info.eeprom_size],
            pc: 0,
            cycles: 0,
            sreg: 0,
            sp: info.ramend,
            pin_dirty: true,
            prev_levels: vec![false; gpio.len()],
            gpio,
            analog: [0.0; 16],
            t0_count: 0,
            t0_ps: 0,
            t0_down: false,
            t2_count: 0,
            t2_ps: 0,
            t2_down: false,
            t1_count: 0,
            t1_ps: 0,
            rx_queue: VecDeque::new(),
            rx_byte: 0,
            rx_full: false,
            uart_ucsrc: 0x06,
            uart_ubrrh: 0,
            tx_log: Vec::new(),
            eemwe_cycle: None,
            irq_block: false,
            total_instructions: 0,
            twi_req: None,
        };
        cpu.reset();
        cpu
    }

    /// Сброс МК (flash и EEPROM сохраняются).
    pub fn reset(&mut self) {
        for b in self.data.iter_mut() {
            *b = 0;
        }
        self.pc = 0;
        self.cycles = 0;
        self.sreg = 0;
        self.sp = self.info.ramend;
        self.pin_dirty = true;
        self.prev_levels.iter_mut().for_each(|v| *v = false);
        self.analog = [0.0; 16];
        self.t0_count = 0;
        self.t0_ps = 0;
        self.t0_down = false;
        self.t2_count = 0;
        self.t2_ps = 0;
        self.t2_down = false;
        self.t1_count = 0;
        self.t1_ps = 0;
        self.rx_queue.clear();
        self.rx_byte = 0;
        self.rx_full = false;
        self.uart_ucsrc = 0x06;
        self.uart_ubrrh = 0;
        self.tx_log.clear();
        self.eemwe_cycle = None;
        self.irq_block = false;
        self.total_instructions = 0;
        self.twi_req = None;
        if matches!(self.chip, Chip::Atmega8 | Chip::Attiny2313) {
            // UCSRA: UDRE = 1 после сброса
            self.data[0x2B] = 0x20;
        }
        if self.chip == Chip::Atmega8 {
            // TWI (ATmega8): TWBR=0x20, TWSR=0x21, TWAR=0x22, TWDR=0x23, TWCR=0x56
            self.data[0x20] = 0x00;
            self.data[0x21] = 0xF8;
            self.data[0x22] = 0xFE;
            self.data[0x23] = 0xFF;
            self.data[0x56] = 0x00;
        }
    }

    pub fn load_hex(&mut self, text: &str) -> Result<usize, String> {
        let mut bytes = vec![0xFFu8; self.info.flash_bytes];
        let n = parse_intel_hex(text, &mut bytes)?;
        self.flash_bytes = bytes;
        self.rebuild_flash();
        Ok(n)
    }

    pub fn load_bin(&mut self, bytes: &[u8]) -> Result<usize, String> {
        if bytes.len() > self.info.flash_bytes {
            return Err(format!(
                "Файл ({} байт) больше памяти программ {} ({} байт)",
                bytes.len(),
                self.chip.name(),
                self.info.flash_bytes
            ));
        }
        let mut buf = vec![0xFFu8; self.info.flash_bytes];
        buf[..bytes.len()].copy_from_slice(bytes);
        let n = bytes.len();
        self.flash_bytes = buf;
        self.rebuild_flash();
        Ok(n)
    }

    pub fn clear_flash(&mut self) {
        self.flash_bytes.iter_mut().for_each(|b| *b = 0xFF);
        self.rebuild_flash();
    }

    fn rebuild_flash(&mut self) {
        let words = self.info.flash_words;
        self.flash.resize(words, 0xFFFF);
        for i in 0..words {
            let lo = self.flash_bytes[2 * i] as u16;
            let hi = self.flash_bytes[2 * i + 1] as u16;
            self.flash[i] = lo | (hi << 8);
        }
    }

    /// Есть ли загруженная программа (не все 0xFF).
    pub fn has_program(&self) -> bool {
        self.flash_bytes.iter().any(|b| *b != 0xFF)
    }

    #[inline]
    fn fetch(&self, addr: usize) -> u16 {
        self.flash.get(addr).copied().unwrap_or(0x0000)
    }

    #[inline]
    fn flash_byte(&self, z: u16) -> u8 {
        self.flash_bytes.get(z as usize).copied().unwrap_or(0xFF)
    }

    // ---- регистры X/Y/Z ----
    #[inline]
    fn x(&self) -> u16 {
        self.data[26] as u16 | ((self.data[27] as u16) << 8)
    }
    #[inline]
    fn y(&self) -> u16 {
        self.data[28] as u16 | ((self.data[29] as u16) << 8)
    }
    #[inline]
    fn z(&self) -> u16 {
        self.data[30] as u16 | ((self.data[31] as u16) << 8)
    }
    #[inline]
    fn set_x(&mut self, v: u16) {
        self.data[26] = v as u8;
        self.data[27] = (v >> 8) as u8;
    }
    #[inline]
    fn set_y(&mut self, v: u16) {
        self.data[28] = v as u8;
        self.data[29] = (v >> 8) as u8;
    }
    #[inline]
    fn set_z(&mut self, v: u16) {
        self.data[30] = v as u8;
        self.data[31] = (v >> 8) as u8;
    }
    #[inline]
    fn word_reg(&self, d: usize) -> u16 {
        self.data[d] as u16 | ((self.data[d + 1] as u16) << 8)
    }

    fn push_byte(&mut self, v: u8) {
        self.sp = self.sp.wrapping_sub(1);
        let sp = self.sp as usize;
        if sp < self.data.len() {
            self.data[sp] = v;
        }
    }
    fn pop_byte(&mut self) -> u8 {
        let sp = self.sp as usize;
        let v = if sp < self.data.len() { self.data[sp] } else { 0 };
        self.sp = self.sp.wrapping_add(1);
        v
    }
    fn push_word(&mut self, w: u16) {
        self.push_byte((w >> 8) as u8);
        self.push_byte(w as u8);
    }
    fn pop_word(&mut self) -> u16 {
        let lo = self.pop_byte() as u16;
        let hi = self.pop_byte() as u16;
        lo | (hi << 8)
    }

    // ---- флаги и АЛУ ----
    #[inline]
    fn set_zsnhvc(&mut self, n: bool, z: bool, s: bool, h: bool, v: bool, c: bool) {
        self.sreg = (self.sreg & !0x3F)
            | bit(FLAG_C, c)
            | bit(FLAG_Z, z)
            | bit(FLAG_N, n)
            | bit(FLAG_V, v)
            | bit(FLAG_S, s)
            | bit(FLAG_H, h);
    }

    #[inline]
    fn logic_flags(&mut self, res: u8) -> bool {
        let n = res & 0x80 != 0;
        let z = res == 0;
        self.sreg = (self.sreg & !(FLAG_Z | FLAG_N | FLAG_V | FLAG_S))
            | bit(FLAG_Z, z)
            | bit(FLAG_N, n)
            | bit(FLAG_S, n);
        false
    }

    /// Сложение с переносом. Возвращает результат.
    fn add_flags(&mut self, d: u8, r: u8, carry: u8) -> u8 {
        let sum = d as u16 + r as u16 + carry as u16;
        let res = sum as u8;
        let h = ((d & 0x0F) as u16 + (r & 0x0F) as u16 + carry as u16) > 0x0F;
        let v = ((d ^ res) & (r ^ res) & 0x80) != 0;
        let c = sum > 0xFF;
        let n = res & 0x80 != 0;
        let z = res == 0;
        self.set_zsnhvc(n, z, n ^ v, h, v, c);
        res
    }

    /// Вычитание с заёмом. keep_z — для SBC/SBCI/CPC (Z = old_Z & (res==0)).
    fn sub_flags(&mut self, d: u8, r: u8, carry: u8, keep_z: bool) -> u8 {
        let sub = r as u16 + carry as u16;
        let res = (d as u16).wrapping_sub(sub) as u8;
        let h = ((d & 0x0F) as u16) < ((r & 0x0F) as u16 + carry as u16);
        let v = ((d ^ r) & (d ^ res) & 0x80) != 0;
        let c = (d as u16) < sub;
        let n = res & 0x80 != 0;
        let z = res == 0 && (!keep_z || (self.sreg & FLAG_Z) != 0);
        self.set_zsnhvc(n, z, n ^ v, h, v, c);
        res
    }

    // ---- прерывания ----
    fn pending_irq(&self) -> Option<(usize, IrqSrc)> {
        match self.chip {
            Chip::Attiny13 => {
                let gimsk = self.data[0x5B];
                let gifr = self.data[0x5A];
                if gimsk & 0x40 != 0 && gifr & 0x40 != 0 {
                    return Some((1, IrqSrc::Int0));
                }
                if gimsk & 0x20 != 0 && gifr & 0x20 != 0 {
                    return Some((2, IrqSrc::Pcint));
                }
                let timsk = self.data[0x59];
                let tifr = self.data[0x58];
                if timsk & 0x02 != 0 && tifr & 0x02 != 0 {
                    return Some((3, IrqSrc::Tim0Ovf));
                }
                if self.data[0x3C] & 0x08 != 0 {
                    return Some((4, IrqSrc::EeReady));
                }
                if timsk & 0x04 != 0 && tifr & 0x04 != 0 {
                    return Some((6, IrqSrc::Tim0CompA));
                }
                if timsk & 0x08 != 0 && tifr & 0x08 != 0 {
                    return Some((7, IrqSrc::Tim0CompB));
                }
                let adcsra = self.data[0x26];
                if adcsra & 0x08 != 0 && adcsra & 0x10 != 0 {
                    return Some((9, IrqSrc::Adc));
                }
                None
            }
            Chip::Atmega8 => {
                let gicr = self.data[0x5B];
                let gifr = self.data[0x5A];
                if gicr & 0x40 != 0 && gifr & 0x40 != 0 {
                    return Some((1, IrqSrc::Int0));
                }
                if gicr & 0x80 != 0 && gifr & 0x80 != 0 {
                    return Some((2, IrqSrc::Int1));
                }
                let timsk = self.data[0x59];
                let tifr = self.data[0x58];
                if timsk & 0x80 != 0 && tifr & 0x80 != 0 {
                    return Some((3, IrqSrc::Tim2Comp));
                }
                if timsk & 0x40 != 0 && tifr & 0x40 != 0 {
                    return Some((4, IrqSrc::Tim2Ovf));
                }
                if timsk & 0x20 != 0 && tifr & 0x20 != 0 {
                    return Some((5, IrqSrc::Tim1Capt));
                }
                if timsk & 0x10 != 0 && tifr & 0x10 != 0 {
                    return Some((6, IrqSrc::Tim1CompA));
                }
                if timsk & 0x08 != 0 && tifr & 0x08 != 0 {
                    return Some((7, IrqSrc::Tim1CompB));
                }
                if timsk & 0x04 != 0 && tifr & 0x04 != 0 {
                    return Some((8, IrqSrc::Tim1Ovf));
                }
                if timsk & 0x01 != 0 && tifr & 0x01 != 0 {
                    return Some((9, IrqSrc::Tim0Ovf));
                }
                let ucsra = self.data[0x2B];
                let ucsrb = self.data[0x2A];
                if ucsrb & 0x80 != 0 && ucsra & 0x80 != 0 {
                    return Some((11, IrqSrc::UartRx));
                }
                if ucsrb & 0x20 != 0 && ucsra & 0x20 != 0 {
                    return Some((12, IrqSrc::UartUdre));
                }
                if ucsrb & 0x40 != 0 && ucsra & 0x40 != 0 {
                    return Some((13, IrqSrc::UartTx));
                }
                let adcsra = self.data[0x26];
                if adcsra & 0x08 != 0 && adcsra & 0x10 != 0 {
                    return Some((14, IrqSrc::Adc));
                }
                if self.data[0x3C] & 0x08 != 0 {
                    return Some((15, IrqSrc::EeReady));
                }
                // TWI (вектор 17 в avr-libc → адрес слова 17): TWIE и TWINT
                if self.data[0x56] & 0x01 != 0 && self.data[0x56] & 0x80 != 0 {
                    return Some((17, IrqSrc::Twi));
                }
                None
            }
            Chip::Attiny2313 => {
                // Векторы ATtiny2313: INT0=1, INT1=2, TIMER1_CAPT=3, TIMER1_COMPA=4,
                // TIMER1_OVF=5, TIMER0_OVF=6, USART_RX=7, USART_UDRE=8, USART_TX=9,
                // ANA_COMP=10, PCINT=11, TIMER1_COMPB=12, TIMER0_COMPA=13,
                // TIMER0_COMPB=14, USI_START=15, USI_OVERFLOW=16, EEPROM_READY=17.
                let gimsk = self.data[0x5B];
                let gifr = self.data[0x5A];
                if gimsk & 0x40 != 0 && gifr & 0x40 != 0 {
                    return Some((1, IrqSrc::Int0));
                }
                if gimsk & 0x80 != 0 && gifr & 0x80 != 0 {
                    return Some((2, IrqSrc::Int1));
                }
                let timsk = self.data[0x59];
                let tifr = self.data[0x58];
                if timsk & 0x40 != 0 && tifr & 0x40 != 0 {
                    return Some((4, IrqSrc::Tim1CompA));
                }
                if timsk & 0x80 != 0 && tifr & 0x80 != 0 {
                    return Some((5, IrqSrc::Tim1Ovf));
                }
                if timsk & 0x02 != 0 && tifr & 0x02 != 0 {
                    return Some((6, IrqSrc::Tim0Ovf));
                }
                let ucsra = self.data[0x2B];
                let ucsrb = self.data[0x2A];
                if ucsrb & 0x80 != 0 && ucsra & 0x80 != 0 {
                    return Some((7, IrqSrc::UartRx));
                }
                if ucsrb & 0x20 != 0 && ucsra & 0x20 != 0 {
                    return Some((8, IrqSrc::UartUdre));
                }
                if ucsrb & 0x40 != 0 && ucsra & 0x40 != 0 {
                    return Some((9, IrqSrc::UartTx));
                }
                if gimsk & 0x20 != 0 && gifr & 0x20 != 0 {
                    return Some((11, IrqSrc::Pcint));
                }
                if timsk & 0x20 != 0 && tifr & 0x20 != 0 {
                    return Some((12, IrqSrc::Tim1CompB));
                }
                if timsk & 0x01 != 0 && tifr & 0x01 != 0 {
                    return Some((13, IrqSrc::Tim0CompA));
                }
                if timsk & 0x04 != 0 && tifr & 0x04 != 0 {
                    return Some((14, IrqSrc::Tim0CompB));
                }
                if self.data[0x3C] & 0x08 != 0 {
                    return Some((17, IrqSrc::EeReady));
                }
                None
            }
        }
    }

    fn ack_irq(&mut self, src: IrqSrc) {
        // Биты флагов TIFR зависят от модели МК (см. iotn13.h, iotn2313.h, iom8.h).
        let tifr_bit = |bit: u8| -> u8 {
            match self.chip {
                Chip::Attiny13 => match bit {
                    0 => 0x02, // TOV0
                    1 => 0x04, // OCF0A
                    2 => 0x08, // OCF0B
                    _ => 0,
                },
                Chip::Attiny2313 => match bit {
                    0 => 0x02, // TOV0
                    1 => 0x01, // OCF0A
                    2 => 0x04, // OCF0B
                    3 => 0x08, // ICF1
                    4 => 0x40, // OCF1A
                    5 => 0x20, // OCF1B
                    6 => 0x80, // TOV1
                    _ => 0,
                },
                Chip::Atmega8 => match bit {
                    0 => 0x01, // TOV0
                    3 => 0x20, // ICF1
                    4 => 0x10, // OCF1A
                    5 => 0x08, // OCF1B
                    6 => 0x04, // TOV1
                    _ => 0,
                },
            }
        };
        match src {
            IrqSrc::Int0 => self.data[0x5A] &= !0x40,
            IrqSrc::Int1 => self.data[0x5A] &= !0x80,
            IrqSrc::Pcint => self.data[0x5A] &= !0x20,
            IrqSrc::Tim0Ovf => self.data[0x58] &= !tifr_bit(0),
            IrqSrc::Tim0CompA => self.data[0x58] &= !tifr_bit(1),
            IrqSrc::Tim0CompB => self.data[0x58] &= !tifr_bit(2),
            IrqSrc::Tim2Ovf => self.data[0x58] &= !0x40,
            IrqSrc::Tim2Comp => self.data[0x58] &= !0x80,
            IrqSrc::Tim1Capt => self.data[0x58] &= !tifr_bit(3),
            IrqSrc::Tim1CompA => self.data[0x58] &= !tifr_bit(4),
            IrqSrc::Tim1CompB => self.data[0x58] &= !tifr_bit(5),
            IrqSrc::Tim1Ovf => self.data[0x58] &= !tifr_bit(6),
            IrqSrc::Adc => self.data[0x26] &= !0x10,
            IrqSrc::UartTx => self.data[0x2B] &= !0x40,
            IrqSrc::EeReady => self.data[0x3C] &= !0x08,
            // TWINT снимается программно записью 1 в TWCR (в обработчике прерывания)
            IrqSrc::Twi => {}
            IrqSrc::UartRx | IrqSrc::UartUdre => {}
        }
    }

    /// Выполнить одну инструкцию (или войти в обработчик прерывания).
    pub fn step(&mut self) {
        if self.irq_block {
            self.irq_block = false;
        } else if self.sreg & FLAG_I != 0 {
            if let Some((vec, src)) = self.pending_irq() {
                self.ack_irq(src);
                let ret = self.pc as u16;
                self.push_word(ret);
                self.pc = vec;
                self.sreg &= !FLAG_I;
                self.cycles += 4;
                self.total_instructions += 1;
                self.timers_tick(4);
                self.deliver_rx();
                return;
            }
        }
        self.execute_one();
    }

    // ---- аппаратный TWI (ATmega8): обмен с Sim ----
    /// Забрать отложенную команду TWI (значение TWCR) для обработки на шине.
    pub fn take_twi_request(&mut self) -> Option<u8> {
        self.twi_req.take()
    }

    // ---- вывод UART ----
    pub fn take_tx(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.tx_log)
    }
    pub fn push_rx(&mut self, bytes: &[u8]) {
        for b in bytes {
            if self.rx_queue.len() < 4096 {
                self.rx_queue.push_back(*b);
            }
        }
        self.deliver_rx();
    }
    pub(crate) fn deliver_rx(&mut self) {
        if !self.rx_full && matches!(self.chip, Chip::Atmega8 | Chip::Attiny2313) {
            let ucsrb = self.data[0x2A];
            if ucsrb & 0x10 != 0 {
                if let Some(b) = self.rx_queue.pop_front() {
                    self.rx_byte = b;
                    self.rx_full = true;
                    self.data[0x2B] |= 0x80;
                }
            }
        }
    }
    pub fn rx_queue_len(&self) -> usize {
        self.rx_queue.len()
    }

    // ---- GPIO ----
    pub fn pin_drive(&self, idx: usize) -> PinDrive {
        let g = self.gpio[idx];
        let Some((_, ddr_a, port_a)) = self.port_regs(g.port) else {
            return PinDrive::HighZ;
        };
        let mask = 1u8 << g.bit;
        let ddr = self.data[ddr_a as usize] & mask != 0;
        let port = self.data[port_a as usize] & mask != 0;
        match (ddr, port) {
            (true, true) => PinDrive::High,
            (true, false) => PinDrive::Low,
            (false, true) => PinDrive::PullUp,
            (false, false) => PinDrive::HighZ,
        }
    }

    fn port_regs(&self, port: Port) -> Option<(u16, u16, u16)> {
        match (self.chip, port) {
            (_, Port::B) => Some((0x36, 0x37, 0x38)),
            (Chip::Atmega8, Port::C) => Some((0x33, 0x34, 0x35)),
            (Chip::Atmega8, Port::D) | (Chip::Attiny2313, Port::D) => Some((0x30, 0x31, 0x32)),
            (Chip::Attiny2313, Port::A) => Some((0x39, 0x3A, 0x3B)),
            _ => None,
        }
    }

    /// Подать на входы МК уровни, полученные из электрической модели схемы.
    pub fn apply_pin_levels(&mut self, levels: &[bool]) {
        let mut pa = 0u8;
        let mut pb = 0u8;
        let mut pc = 0u8;
        let mut pd = 0u8;
        for (i, g) in self.gpio.iter().enumerate() {
            let hi = levels.get(i).copied().unwrap_or(false);
            if !hi {
                continue;
            }
            match g.port {
                Port::A => pa |= 1 << g.bit,
                Port::B => pb |= 1 << g.bit,
                Port::C => pc |= 1 << g.bit,
                Port::D => pd |= 1 << g.bit,
            }
        }
        self.data[0x36] = pb;
        self.data[0x30] = pd;
        if self.chip == Chip::Atmega8 {
            // PINC есть только у ATmega8; у ATtiny2313 по адресу 0x33 — GPIOR0.
            self.data[0x33] = pc;
        }
        if self.chip == Chip::Attiny2313 {
            self.data[0x39] = pa; // PINA
        }

        let old: Vec<bool> = self.prev_levels.clone();
        self.prev_levels.clear();
        self.prev_levels.extend_from_slice(levels);

        match self.chip {
            Chip::Attiny13 => {
                for i in 0..self.gpio.len() {
                    if i >= levels.len() {
                        break;
                    }
                    let new = levels[i];
                    let was = old.get(i).copied().unwrap_or(false);
                    if new != was {
                        // PCINT0..5 = PB0..PB5; PCMSK (io 0x15) => адрес данных 0x35
                        if self.data[0x35] & (1 << i) != 0 {
                            self.data[0x5A] |= 0x20;
                        }
                    }
                }
                // INT0 = PB1
                let level = levels.get(1).copied().unwrap_or(false);
                let was = old.get(1).copied().unwrap_or(false);
                let isc = self.data[0x55] & 0x03;
                let trig = match isc {
                    0 => !level,
                    1 => level != was,
                    2 => was && !level,
                    _ => !was && level,
                };
                if trig {
                    self.data[0x5A] |= 0x40;
                }
            }
            Chip::Atmega8 => {
                // INT0 = PD2 (индекс 15), INT1 = PD3 (индекс 16)
                for (pin_idx, flag, isc_shift) in [(15usize, 0x40u8, 0u8), (16usize, 0x80u8, 2u8)] {
                    let level = levels.get(pin_idx).copied().unwrap_or(false);
                    let was = old.get(pin_idx).copied().unwrap_or(false);
                    let isc = (self.data[0x55] >> isc_shift) & 0x03;
                    let trig = match isc {
                        0 => !level,
                        1 => level != was,
                        2 => was && !level,
                        _ => !was && level,
                    };
                    if trig {
                        self.data[0x5A] |= flag;
                    }
                }
            }
            Chip::Attiny2313 => {
                // PCINT0..7 = PB0..PB7 (индексы GPIO 0..7); PCMSK — io 0x20 (данные 0x40).
                for i in 0..8 {
                    let new = levels.get(i).copied().unwrap_or(false);
                    let was = old.get(i).copied().unwrap_or(false);
                    if new != was && self.data[0x40] & (1 << i) != 0 {
                        self.data[0x5A] |= 0x20; // PCIF
                    }
                }
                // INT0 = PD2 (индекс 10), INT1 = PD3 (индекс 11).
                for (pin_idx, flag, isc_shift) in [(10usize, 0x40u8, 0u8), (11usize, 0x80u8, 2u8)] {
                    let level = levels.get(pin_idx).copied().unwrap_or(false);
                    let was = old.get(pin_idx).copied().unwrap_or(false);
                    let isc = (self.data[0x55] >> isc_shift) & 0x03;
                    let trig = match isc {
                        0 => !level,
                        1 => level != was,
                        2 => was && !level,
                        _ => !was && level,
                    };
                    if trig {
                        self.data[0x5A] |= flag;
                    }
                }
            }
        }
    }
}
