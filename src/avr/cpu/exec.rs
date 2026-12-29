//! Декодирование и выполнение инструкций AVR.

use super::*;

#[inline]
fn reg_d(op: u16) -> usize {
    ((op >> 4) & 0x1F) as usize
}
#[inline]
fn reg_r(op: u16) -> usize {
    (op & 0x0F) as usize | (((op >> 5) & 0x10) as usize)
}
#[inline]
fn imm_k(op: u16) -> u8 {
    (((op >> 4) & 0xF0) | (op & 0x0F)) as u8
}

/// Длина инструкции в словах.
pub fn instr_len(op: u16) -> usize {
    if (op & 0xFE0F) == 0x9000 || (op & 0xFE0F) == 0x9200 || (op & 0xFF0E) == 0x940C {
        2
    } else if (op & 0xFF0F) == 0x940C || (op & 0xFF0F) == 0x940E {
        2
    } else {
        1
    }
}

impl Cpu {
    fn skip_next(&mut self) -> u32 {
        let w = self.fetch(self.pc);
        let len = instr_len(w);
        self.pc += len;
        if len == 2 {
            3
        } else {
            2
        }
    }

    pub(crate) fn execute_one(&mut self) {
        let ipc = self.pc;
        let op = self.fetch(ipc);
        self.pc = ipc + 1;
        let top = op >> 12;
        let cyc: u32 = match top {
            0x0 => self.exec_0(op),
            0x1 => {
                let d = reg_d(op);
                let r = reg_r(op);
                match (op >> 10) & 3 {
                    0 => {
                        // CPSE
                        if self.data[d] == self.data[r] {
                            self.skip_next()
                        } else {
                            1
                        }
                    }
                    1 => {
                        // CP
                        let a = self.data[d];
                        let b = self.data[r];
                        self.sub_flags(a, b, 0, false);
                        1
                    }
                    2 => {
                        // SUB
                        let a = self.data[d];
                        let b = self.data[r];
                        self.data[d] = self.sub_flags(a, b, 0, false);
                        1
                    }
                    _ => {
                        // ADC
                        let a = self.data[d];
                        let b = self.data[r];
                        let c = (self.sreg & FLAG_C != 0) as u8;
                        self.data[d] = self.add_flags(a, b, c);
                        1
                    }
                }
            }
            0x2 => {
                let d = reg_d(op);
                let r = reg_r(op);
                match (op >> 10) & 3 {
                    0 => {
                        let res = self.data[d] & self.data[r];
                        self.data[d] = res;
                        self.logic_flags(res);
                    }
                    1 => {
                        let res = self.data[d] ^ self.data[r];
                        self.data[d] = res;
                        self.logic_flags(res);
                    }
                    2 => {
                        let res = self.data[d] | self.data[r];
                        self.data[d] = res;
                        self.logic_flags(res);
                    }
                    _ => self.data[d] = self.data[r],
                }
                1
            }
            0x3 => {
                // CPI
                let d = 16 + ((op >> 4) & 0x0F) as usize;
                let k = imm_k(op);
                let a = self.data[d];
                self.sub_flags(a, k, 0, false);
                1
            }
            0x4 => {
                // SBCI
                let d = 16 + ((op >> 4) & 0x0F) as usize;
                let k = imm_k(op);
                let a = self.data[d];
                let c = (self.sreg & FLAG_C != 0) as u8;
                self.data[d] = self.sub_flags(a, k, c, true);
                1
            }
            0x5 => {
                // SUBI
                let d = 16 + ((op >> 4) & 0x0F) as usize;
                let k = imm_k(op);
                let a = self.data[d];
                self.data[d] = self.sub_flags(a, k, 0, false);
                1
            }
            0x6 => {
                // ORI
                let d = 16 + ((op >> 4) & 0x0F) as usize;
                let res = self.data[d] | imm_k(op);
                self.data[d] = res;
                self.logic_flags(res);
                1
            }
            0x7 => {
                // ANDI
                let d = 16 + ((op >> 4) & 0x0F) as usize;
                let res = self.data[d] & imm_k(op);
                self.data[d] = res;
                self.logic_flags(res);
                1
            }
            0x8 | 0xA => {
                // LDD / STD с вытеснением q (Y+q / Z+q)
                let d = reg_d(op);
                let q = (((op >> 8) & 0x20) | ((op >> 7) & 0x18) | (op & 0x07)) as u16;
                // бит 3 = 1 → Y+q, бит 3 = 0 → Z+q
                let base = if op & 0x08 != 0 { self.y() } else { self.z() };
                let addr = base.wrapping_add(q);
                if op & 0x0200 == 0 {
                    let v = self.mem_read(addr);
                    self.data[d] = v;
                } else {
                    let v = self.data[d];
                    self.mem_write(addr, v);
                }
                2
            }
            0x9 => self.exec_9(op),
            0xB => {
                let a = (((op >> 5) & 0x30) | (op & 0x0F)) as u8;
                let d = reg_d(op);
                if op & 0x0800 == 0 {
                    // IN
                    self.data[d] = self.io_read(a);
                } else {
                    // OUT
                    let v = self.data[d];
                    self.io_write(a, v);
                }
                1
            }
            0xC => {
                // RJMP
                let k = sext12(op & 0x0FFF);
                self.pc = ((ipc as i64) + 1 + k as i64) as usize;
                2
            }
            0xD => {
                // RCALL
                let k = sext12(op & 0x0FFF);
                let target = ((ipc as i64) + 1 + k as i64) as usize;
                let ret = self.pc as u16;
                self.push_word(ret);
                self.pc = target;
                3
            }
            0xE => {
                // LDI
                let d = 16 + ((op >> 4) & 0x0F) as usize;
                self.data[d] = imm_k(op);
                1
            }
            0xF => {
                if (op & 0xF800) == 0xF000 {
                    // BRBS / BRBC
                    let s = (op & 7) as u8;
                    let k = sext7((op >> 3) & 0x7F);
                    let flag_set = self.sreg & (1 << s) != 0;
                    let take = if op & 0x0400 == 0 { flag_set } else { !flag_set };
                    if take {
                        self.pc = ((ipc as i64) + 1 + k as i64) as usize;
                        2
                    } else {
                        1
                    }
                } else if (op & 0xFE08) == 0xF800 {
                    // BLD
                    let d = reg_d(op);
                    let b = (op & 7) as u8;
                    if self.sreg & FLAG_T != 0 {
                        self.data[d] |= 1 << b;
                    } else {
                        self.data[d] &= !(1 << b);
                    }
                    1
                } else if (op & 0xFE08) == 0xFA00 {
                    // BST
                    let d = reg_d(op);
                    let b = (op & 7) as u8;
                    if self.data[d] & (1 << b) != 0 {
                        self.sreg |= FLAG_T;
                    } else {
                        self.sreg &= !FLAG_T;
                    }
                    1
                } else if (op & 0xFE08) == 0xFC00 {
                    // SBRC
                    let d = reg_d(op);
                    let b = (op & 7) as u8;
                    if self.data[d] & (1 << b) == 0 {
                        self.skip_next()
                    } else {
                        1
                    }
                } else {
                    // SBRS
                    let d = reg_d(op);
                    let b = (op & 7) as u8;
                    if self.data[d] & (1 << b) != 0 {
                        self.skip_next()
                    } else {
                        1
                    }
                }
            }
            _ => 1,
        };
        self.cycles += cyc as u64;
        self.total_instructions += 1;
        self.timers_tick(cyc);
        self.deliver_rx();
    }

    fn exec_0(&mut self, op: u16) -> u32 {
        let hi = op & 0xFF00;
        if hi == 0x0100 {
            // MOVW
            let d = (((op >> 4) & 0x0F) * 2) as usize;
            let r = ((op & 0x0F) * 2) as usize;
            self.data[d] = self.data[r];
            self.data[d + 1] = self.data[r + 1];
            return 1;
        }
        if hi == 0x0200 {
            // MULS
            let d = 16 + ((op >> 4) & 0x0F) as usize;
            let r = 16 + (op & 0x0F) as usize;
            let res = ((self.data[d] as i8 as i16) * (self.data[r] as i8 as i16)) as u16;
            self.data[0] = res as u8;
            self.data[1] = (res >> 8) as u8;
            let c = res & 0x8000 != 0;
            let z = res == 0;
            self.sreg = (self.sreg & !(FLAG_C | FLAG_Z)) | bit(FLAG_C, c) | bit(FLAG_Z, z);
            return 2;
        }
        if hi == 0x0300 {
            // MULSU / FMUL / FMULS / FMULSU
            let d = 16 + ((op >> 4) & 7) as usize;
            let r = 16 + (op & 7) as usize;
            let bit7 = op & 0x80 != 0;
            let bit3 = op & 0x08 != 0;
            // MULSU(0,0): s×u, FMUL(0,1): u×u, FMULS(1,0): s×s, FMULSU(1,1): s×u
            let fractional = bit7 || bit3;
            let d_signed = fractional || (!bit7 && !bit3);
            let r_signed = bit7;
            let a = self.data[d] as i16;
            let b = self.data[r] as i16;
            let sa = if d_signed && a >= 128 { a - 256 } else { a };
            let sb = if r_signed && b >= 128 { b - 256 } else { b };
            let prod = sa * sb;
            let (res, c) = if fractional {
                let shifted = (prod as u32) << 1;
                ((shifted & 0xFFFF) as u16, (prod as u16) & 0x8000 != 0)
            } else {
                (prod as u16, false)
            };
            self.data[0] = res as u8;
            self.data[1] = (res >> 8) as u8;
            let z = res == 0;
            self.sreg = (self.sreg & !(FLAG_C | FLAG_Z)) | bit(FLAG_C, c) | bit(FLAG_Z, z);
            return 2;
        }
        match (op >> 10) & 3 {
            0 => 1, // NOP
            1 => {
                // CPC
                let d = reg_d(op);
                let r = reg_r(op);
                let (a, b) = (self.data[d], self.data[r]);
                let c = (self.sreg & FLAG_C != 0) as u8;
                self.sub_flags(a, b, c, true);
                1
            }
            2 => {
                // SBC
                let d = reg_d(op);
                let r = reg_r(op);
                let (a, b) = (self.data[d], self.data[r]);
                let c = (self.sreg & FLAG_C != 0) as u8;
                self.data[d] = self.sub_flags(a, b, c, true);
                1
            }
            _ => {
                // ADD
                let d = reg_d(op);
                let r = reg_r(op);
                let (a, b) = (self.data[d], self.data[r]);
                self.data[d] = self.add_flags(a, b, 0);
                1
            }
        }
    }

    fn exec_9(&mut self, op: u16) -> u32 {
        let d = reg_d(op);
        let sub = op & 0x0F;
        if (op & 0xFE00) == 0x9000 {
            // Загрузки (LDS, LD, LPM, POP)
            return match sub {
                0x0 => {
                    let k = self.fetch(self.pc);
                    self.pc += 1;
                    let v = self.mem_read(k);
                    self.data[d] = v;
                    2
                }
                0x1 => {
                    let z = self.z();
                    let v = self.mem_read(z);
                    self.data[d] = v;
                    self.set_z(z.wrapping_add(1));
                    2
                }
                0x2 => {
                    let z = self.z().wrapping_sub(1);
                    self.set_z(z);
                    let v = self.mem_read(z);
                    self.data[d] = v;
                    2
                }
                0x4 => {
                    self.data[d] = self.flash_byte(self.z());
                    3
                }
                0x5 => {
                    let z = self.z();
                    let v = self.flash_byte(z);
                    self.data[d] = v;
                    self.set_z(z.wrapping_add(1));
                    3
                }
                0x6 => {
                    self.data[d] = self.flash_byte(self.z());
                    3
                }
                0x7 => {
                    let z = self.z();
                    let v = self.flash_byte(z);
                    self.data[d] = v;
                    self.set_z(z.wrapping_add(1));
                    3
                }
                0x9 => {
                    let y = self.y();
                    let v = self.mem_read(y);
                    self.data[d] = v;
                    self.set_y(y.wrapping_add(1));
                    2
                }
                0xA => {
                    let y = self.y().wrapping_sub(1);
                    self.set_y(y);
                    let v = self.mem_read(y);
                    self.data[d] = v;
                    2
                }
                0xC => {
                    let x = self.x();
                    let v = self.mem_read(x);
                    self.data[d] = v;
                    2
                }
                0xD => {
                    let x = self.x();
                    let v = self.mem_read(x);
                    self.data[d] = v;
                    self.set_x(x.wrapping_add(1));
                    2
                }
                0xE => {
                    let x = self.x().wrapping_sub(1);
                    self.set_x(x);
                    let v = self.mem_read(x);
                    self.data[d] = v;
                    2
                }
                0xF => {
                    let sp = self.sp;
                    let v = self.mem_read(sp);
                    self.sp = sp.wrapping_add(1);
                    self.data[d] = v;
                    2
                }
                _ => 1,
            };
        }
        if (op & 0xFE00) == 0x9200 {
            // Сохранения (STS, ST, XCH/LAS/LAC/LAT, PUSH)
            return match sub {
                0x0 => {
                    let k = self.fetch(self.pc);
                    self.pc += 1;
                    let v = self.data[d];
                    self.mem_write(k, v);
                    2
                }
                0x1 => {
                    let z = self.z();
                    let v = self.data[d];
                    self.mem_write(z, v);
                    self.set_z(z.wrapping_add(1));
                    2
                }
                0x2 => {
                    let z = self.z().wrapping_sub(1);
                    self.set_z(z);
                    let v = self.data[d];
                    self.mem_write(z, v);
                    2
                }
                0x4 => {
                    let z = self.z();
                    let old = self.mem_read(z);
                    let v = self.data[d];
                    self.mem_write(z, v);
                    self.data[d] = old;
                    2
                }
                0x5 => {
                    let z = self.z();
                    let old = self.mem_read(z);
                    let v = self.data[d];
                    self.mem_write(z, old | v);
                    self.data[d] = old;
                    2
                }
                0x6 => {
                    let z = self.z();
                    let old = self.mem_read(z);
                    let v = self.data[d];
                    self.mem_write(z, old & !v);
                    self.data[d] = old;
                    2
                }
                0x7 => {
                    let z = self.z();
                    let old = self.mem_read(z);
                    let v = self.data[d];
                    self.mem_write(z, old ^ v);
                    self.data[d] = old;
                    2
                }
                0x9 => {
                    let y = self.y();
                    let v = self.data[d];
                    self.mem_write(y, v);
                    self.set_y(y.wrapping_add(1));
                    2
                }
                0xA => {
                    let y = self.y().wrapping_sub(1);
                    self.set_y(y);
                    let v = self.data[d];
                    self.mem_write(y, v);
                    2
                }
                0xC => {
                    let x = self.x();
                    let v = self.data[d];
                    self.mem_write(x, v);
                    2
                }
                0xD => {
                    let x = self.x();
                    let v = self.data[d];
                    self.mem_write(x, v);
                    self.set_x(x.wrapping_add(1));
                    2
                }
                0xE => {
                    let x = self.x().wrapping_sub(1);
                    self.set_x(x);
                    let v = self.data[d];
                    self.mem_write(x, v);
                    2
                }
                0xF => {
                    let v = self.data[d];
                    let sp = self.sp.wrapping_sub(1);
                    self.sp = sp;
                    self.mem_write(sp, v);
                    2
                }
                _ => 1,
            };
        }
        // BSET / BCLR
        if (op & 0xFF0F) == 0x9408 {
            let s = (op >> 4) & 7;
            self.sreg |= 1 << s;
            if s == 7 {
                self.irq_block = true;
            }
            return 1;
        }
        if (op & 0xFF0F) == 0x9488 {
            let s = (op >> 4) & 7;
            self.sreg &= !(1 << s);
            return 1;
        }
        // Группа 1001 010d dddd xxxx (арифметика/сдвиги над одним регистром)
        if (op & 0xFE00) == 0x9400 && matches!(sub, 0x0..=0x7 | 0xA) {
            match sub {
                0x0 => {
                    // COM
                    let res = !self.data[d];
                    self.data[d] = res;
                    self.logic_flags(res);
                    self.sreg |= FLAG_C;
                    return 1;
                }
                0x1 => {
                    // NEG
                    let a = self.data[d];
                    let res = (0u8).wrapping_sub(a);
                    self.data[d] = res;
                    let h = (res | a) & 0x08 != 0;
                    let v = res == 0x80;
                    let c = res != 0;
                    let n = res & 0x80 != 0;
                    let z = res == 0;
                    self.set_zsnhvc(n, z, n ^ v, h, v, c);
                    return 1;
                }
                0x2 => {
                    // SWAP
                    let a = self.data[d];
                    self.data[d] = (a << 4) | (a >> 4);
                    return 1;
                }
                0x3 => {
                    // INC
                    let a = self.data[d];
                    let res = a.wrapping_add(1);
                    self.data[d] = res;
                    let v = a == 0x7F;
                    let n = res & 0x80 != 0;
                    let z = res == 0;
                    self.sreg = (self.sreg & !(FLAG_Z | FLAG_N | FLAG_V | FLAG_S))
                        | (self.sreg & (FLAG_C | FLAG_H))
                        | bit(FLAG_N, n)
                        | bit(FLAG_Z, z)
                        | bit(FLAG_V, v)
                        | bit(FLAG_S, n ^ v);
                    return 1;
                }
                0x5 => {
                    // ASR
                    let a = self.data[d];
                    let res = (a >> 1) | (a & 0x80);
                    self.data[d] = res;
                    let c = a & 1 != 0;
                    let n = res & 0x80 != 0;
                    let z = res == 0;
                    let v = n ^ c;
                    let h = self.sreg & FLAG_H != 0;
                    self.set_zsnhvc(n, z, n ^ v, h, v, c);
                    return 1;
                }
                0x6 => {
                    // LSR
                    let a = self.data[d];
                    let res = a >> 1;
                    self.data[d] = res;
                    let c = a & 1 != 0;
                    let z = res == 0;
                    let h = self.sreg & FLAG_H != 0;
                    self.set_zsnhvc(false, z, c, h, c, c);
                    return 1;
                }
                0x7 => {
                    // ROR
                    let a = self.data[d];
                    let cin = (self.sreg & FLAG_C != 0) as u8;
                    let res = (a >> 1) | (cin << 7);
                    self.data[d] = res;
                    let c = a & 1 != 0;
                    let n = res & 0x80 != 0;
                    let z = res == 0;
                    let v = n ^ c;
                    let h = self.sreg & FLAG_H != 0;
                    self.set_zsnhvc(n, z, n ^ v, h, v, c);
                    return 1;
                }
                0xA => {
                    // DEC
                    let a = self.data[d];
                    let res = a.wrapping_sub(1);
                    self.data[d] = res;
                    let v = a == 0x80;
                    let n = res & 0x80 != 0;
                    let z = res == 0;
                    self.sreg = (self.sreg & !(FLAG_Z | FLAG_N | FLAG_V | FLAG_S))
                        | (self.sreg & (FLAG_C | FLAG_H))
                        | bit(FLAG_N, n)
                        | bit(FLAG_Z, z)
                        | bit(FLAG_V, v)
                        | bit(FLAG_S, n ^ v);
                    return 1;
                }
                _ => return 1,
            }
        }
        match op {
            0x9508 => {
                // RET
                let addr = self.pop_word();
                self.pc = addr as usize;
                return 4;
            }
            0x9518 => {
                // RETI
                let addr = self.pop_word();
                self.pc = addr as usize;
                self.sreg |= FLAG_I;
                self.irq_block = true;
                return 4;
            }
            0x9588 | 0x9598 | 0x95A8 => return 1, // SLEEP, BREAK, WDR
            0x95C8 | 0x95D8 => {
                // LPM / ELPM r0, Z
                self.data[0] = self.flash_byte(self.z());
                return 3;
            }
            0x95E8 | 0x95F8 => {
                // SPM — имитация: сбрасываем управляющий регистр
                self.data[0x57] = 0;
                return 4;
            }
            _ => {}
        }
        if (op & 0xFF0E) == 0x940C || (op & 0xFF0E) == 0x940E {
            // JMP / CALL
            let k = self.fetch(self.pc);
            self.pc += 1;
            let target = (((op & 0x01F0) as u32) << 13) | (((op & 1) as u32) << 16) | k as u32;
            if (op & 0xFF0E) == 0x940E {
                let ret = self.pc as u16;
                self.push_word(ret);
                self.pc = (target as usize) & 0xFFFF;
                return 4;
            } else {
                self.pc = (target as usize) & 0xFFFF;
                return 3;
            }
        }
        if op == 0x9409 || op == 0x9419 {
            // IJMP / EIJMP
            self.pc = self.z() as usize;
            return 2;
        }
        if op == 0x9509 || op == 0x9519 {
            // ICALL / EICALL
            let ret = self.pc as u16;
            self.push_word(ret);
            self.pc = self.z() as usize;
            return 3;
        }
        if (op & 0xFF00) == 0x9600 || (op & 0xFF00) == 0x9700 {
            // ADIW / SBIW
            let d = 24 + (((op >> 4) & 3) * 2) as usize;
            let k = (((op >> 2) & 0x30) | (op & 0x0F)) as u16;
            let val = self.word_reg(d);
            if (op & 0xFF00) == 0x9600 {
                let res = val.wrapping_add(k);
                self.data[d] = res as u8;
                self.data[d + 1] = (res >> 8) as u8;
                let v = (val & 0x8000 == 0) && (res & 0x8000 != 0);
                let n = res & 0x8000 != 0;
                let z = res == 0;
                let c = (val & 0x8000 != 0) && (res & 0x8000 == 0);
                self.set_zsnhvc(n, z, n ^ v, self.sreg & FLAG_H != 0, v, c);
            } else {
                let res = val.wrapping_sub(k);
                self.data[d] = res as u8;
                self.data[d + 1] = (res >> 8) as u8;
                let v = (val & 0x8000 != 0) && (res & 0x8000 == 0);
                let n = res & 0x8000 != 0;
                let z = res == 0;
                let c = (res & 0x8000 != 0) && (val & 0x8000 == 0);
                self.set_zsnhvc(n, z, n ^ v, self.sreg & FLAG_H != 0, v, c);
            }
            return 2;
        }
        if (op & 0xFC00) == 0x9800 {
            // CBI / SBIC / SBI / SBIS
            let a = ((op >> 3) & 0x1F) as u8;
            let b = (op & 7) as u8;
            match (op >> 8) & 3 {
                0 => {
                    let v = self.io_read(a) & !(1 << b);
                    self.io_write(a, v);
                    2
                }
                1 => {
                    if self.io_read(a) & (1 << b) == 0 {
                        self.skip_next()
                    } else {
                        1
                    }
                }
                2 => {
                    let v = self.io_read(a) | (1 << b);
                    self.io_write(a, v);
                    2
                }
                _ => {
                    if self.io_read(a) & (1 << b) != 0 {
                        self.skip_next()
                    } else {
                        1
                    }
                }
            }
        } else if (op & 0xFC00) == 0x9C00 {
            // MUL
            let r = reg_r(op);
            let res = (self.data[d] as u16).wrapping_mul(self.data[r] as u16);
            self.data[0] = res as u8;
            self.data[1] = (res >> 8) as u8;
            let c = res & 0x8000 != 0;
            let z = res == 0;
            self.sreg = (self.sreg & !(FLAG_C | FLAG_Z)) | bit(FLAG_C, c) | bit(FLAG_Z, z);
            2
        } else {
            1
        }
    }
}
