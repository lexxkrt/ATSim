//! Таймеры-счётчики: Timer0 (ATtiny13 / ATmega8), Timer1 и Timer2 (ATmega8).

use super::*;

#[inline]
fn prescale(cs: u8) -> u32 {
    match cs {
        1 => 1,
        2 => 8,
        3 => 64,
        4 => 256,
        5 => 1024,
        _ => 0,
    }
}

impl Cpu {
    pub(crate) fn timers_tick(&mut self, cycles: u32) {
        self.tick_timer0(cycles);
        if self.chip == Chip::Atmega8 {
            self.tick_timer2(cycles);
            self.tick_timer1(cycles);
        }
    }

    fn tick_timer0(&mut self, cycles: u32) {
        if self.chip == Chip::Attiny13 {
            let period = prescale(self.data[0x53] & 0x07);
            if period == 0 {
                return;
            }
            self.t0_ps += cycles;
            while self.t0_ps >= period {
                self.t0_ps -= period;
                self.t13_timer0_tick();
            }
        } else {
            let period = prescale(self.data[0x53] & 0x07);
            if period == 0 {
                return;
            }
            self.t0_ps += cycles;
            while self.t0_ps >= period {
                self.t0_ps -= period;
                self.m8_timer0_tick();
            }
        }
    }

    fn t13_timer0_tick(&mut self) {
        let tccra = self.data[0x4F];
        let tccrb = self.data[0x53];
        let wgm = (((tccrb >> 3) & 1) << 2) | (tccra & 3);
        let ocra = self.data[0x56];
        let ocrb = self.data[0x49];
        let mut c = self.t0_count as u8;
        let mut tov = false;
        let mut ocfa = false;
        let mut ocfb = false;
        match wgm {
            0 | 3 | 4 | 6 => {
                c = c.wrapping_add(1);
                if c == 0 {
                    tov = true;
                }
                if c == ocra {
                    ocfa = true;
                }
                if c == ocrb {
                    ocfb = true;
                }
            }
            2 => {
                // CTC, TOP = OCR0A
                c = c.wrapping_add(1);
                if ocra == 0 {
                    c = 0;
                    ocfa = true;
                } else if c >= ocra {
                    c = 0;
                    ocfa = true;
                } else if c == ocrb {
                    ocfb = true;
                }
            }
            1 => {
                // phase correct, TOP = 0xFF
                if !self.t0_down {
                    c = c.wrapping_add(1);
                    if c == ocra {
                        ocfa = true;
                    }
                    if c == ocrb {
                        ocfb = true;
                    }
                    if c == 0xFF {
                        self.t0_down = true;
                    }
                } else {
                    c = c.wrapping_sub(1);
                    if c == ocra {
                        ocfa = true;
                    }
                    if c == ocrb {
                        ocfb = true;
                    }
                    if c == 0 {
                        self.t0_down = false;
                        tov = true;
                    }
                }
            }
            5 => {
                // phase correct, TOP = OCR0A
                let top = ocra.max(1);
                if !self.t0_down {
                    c = c.wrapping_add(1);
                    if c >= top {
                        c = top;
                        self.t0_down = true;
                        ocfa = true;
                    }
                    if c == ocrb {
                        ocfb = true;
                    }
                } else {
                    c = c.wrapping_sub(1);
                    if c == 0 {
                        self.t0_down = false;
                        tov = true;
                    }
                    if c == ocra {
                        ocfa = true;
                    }
                    if c == ocrb {
                        ocfb = true;
                    }
                }
            }
            7 => {
                // fast PWM, TOP = OCR0A
                let top = ocra.max(1);
                c = c.wrapping_add(1);
                if c >= top {
                    c = 0;
                    tov = true;
                }
                if c == ocrb {
                    ocfb = true;
                }
            }
            _ => {}
        }
        self.t0_count = c as u16;
        if tov {
            self.data[0x58] |= 0x02; // TOV0
        }
        if ocfa {
            self.data[0x58] |= 0x04; // OCF0A
        }
        if ocfb {
            self.data[0x58] |= 0x08; // OCF0B
        }
    }

    fn m8_timer0_tick(&mut self) {
        let tccr = self.data[0x53];
        let wgm = (((tccr >> 3) & 1) << 1) | ((tccr >> 6) & 1);
        let ocr = self.data[0x5C];
        let mut c = self.t0_count as u8;
        let mut tov = false;
        match wgm {
            0 | 3 => {
                c = c.wrapping_add(1);
                if c == 0 {
                    tov = true;
                }
            }
            2 => {
                c = c.wrapping_add(1);
                if ocr == 0 {
                    c = 0;
                } else if c >= ocr {
                    c = 0;
                }
            }
            1 => {
                if !self.t0_down {
                    c = c.wrapping_add(1);
                    if c == 0xFF {
                        self.t0_down = true;
                    }
                } else {
                    c = c.wrapping_sub(1);
                    if c == 0 {
                        self.t0_down = false;
                        tov = true;
                    }
                }
            }
            _ => {}
        }
        self.t0_count = c as u16;
        if tov {
            self.data[0x58] |= 0x01; // TOV0
        }
    }

    fn tick_timer2(&mut self, cycles: u32) {
        let period = prescale(self.data[0x45] & 0x07);
        if period == 0 {
            return;
        }
        self.t2_ps += cycles;
        while self.t2_ps >= period {
            self.t2_ps -= period;
            self.m8_timer2_tick();
        }
    }

    fn m8_timer2_tick(&mut self) {
        let tccr = self.data[0x45];
        let wgm = (((tccr >> 3) & 1) << 1) | ((tccr >> 6) & 1);
        let ocr = self.data[0x43];
        let mut c = self.t2_count as u8;
        let mut tov = false;
        let mut ocf = false;
        match wgm {
            0 | 3 => {
                c = c.wrapping_add(1);
                if c == 0 {
                    tov = true;
                    if ocr == 0 {
                        ocf = true;
                    }
                } else if c == ocr {
                    ocf = true;
                }
            }
            2 => {
                c = c.wrapping_add(1);
                if ocr == 0 {
                    c = 0;
                    ocf = true;
                } else if c >= ocr {
                    c = 0;
                    ocf = true;
                }
            }
            1 => {
                if !self.t2_down {
                    c = c.wrapping_add(1);
                    if c == ocr {
                        ocf = true;
                    }
                    if c == 0xFF {
                        self.t2_down = true;
                    }
                } else {
                    c = c.wrapping_sub(1);
                    if c == ocr {
                        ocf = true;
                    }
                    if c == 0 {
                        self.t2_down = false;
                        tov = true;
                    }
                }
            }
            _ => {}
        }
        self.t2_count = c as u16;
        if tov {
            self.data[0x58] |= 0x40; // TOV2
        }
        if ocf {
            self.data[0x58] |= 0x80; // OCF2
        }
    }

    fn tick_timer1(&mut self, cycles: u32) {
        let period = prescale(self.data[0x4E] & 0x07);
        if period == 0 {
            return;
        }
        self.t1_ps += cycles;
        while self.t1_ps >= period {
            self.t1_ps -= period;
            self.m8_timer1_tick();
        }
    }

    fn m8_timer1_tick(&mut self) {
        let tccra = self.data[0x4F];
        let tccrb = self.data[0x4E];
        let wgm = (((tccrb >> 3) & 3) << 2) | (tccra & 3);
        let ocr1a = self.word_reg(0x4A);
        let ocr1b = self.word_reg(0x48);
        let icr1 = self.word_reg(0x46);
        let top: u16 = match wgm {
            1 | 5 => 0x00FF,
            2 | 6 => 0x01FF,
            3 | 7 => 0x03FF,
            4 => ocr1a,
            8 | 10 | 12 | 13 | 14 => icr1,
            9 | 11 | 15 => ocr1a,
            _ => 0xFFFF,
        };
        let top = top.max(1);
        let ctc = wgm == 4 || wgm == 12;
        let normal = wgm == 0;
        let old = self.t1_count;
        let next = old.wrapping_add(1);
        let mut c = next;
        let mut wrapped = false;
        if normal {
            if next == 0 {
                wrapped = true;
            }
        } else if old >= top {
            c = 0;
            wrapped = true;
        }
        let mut tov = false;
        let mut ocfa = false;
        let mut ocfb = false;
        if !wrapped {
            if c == ocr1a {
                ocfa = true;
            }
            if c == ocr1b {
                ocfb = true;
            }
        } else if ctc {
            if wgm == 4 {
                ocfa = true;
            }
            if ocr1b == 0 {
                ocfb = true;
            }
        } else {
            tov = true;
            if ocr1a == 0 {
                ocfa = true;
            }
            if ocr1b == 0 {
                ocfb = true;
            }
        }
        self.t1_count = c;
        if tov {
            self.data[0x58] |= 0x04; // TOV1
        }
        if ocfa {
            self.data[0x58] |= 0x10; // OCF1A
        }
        if ocfb {
            self.data[0x58] |= 0x08; // OCF1B
        }
    }
}
