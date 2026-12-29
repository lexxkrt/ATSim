//! Дизассемблер AVR (для панели отладки).

#[inline]
fn rd(op: u16) -> usize {
    ((op >> 4) & 0x1F) as usize
}
#[inline]
fn rr(op: u16) -> usize {
    (op & 0x0F) as usize | (((op >> 5) & 0x10) as usize)
}
#[inline]
fn k8(op: u16) -> u8 {
    (((op >> 4) & 0xF0) | (op & 0x0F)) as u8
}
fn sext12(op: u16) -> i32 {
    (((op & 0x0FFF) << 4) as i16 >> 4) as i32
}
fn sext7(op: u16) -> i32 {
    ((((op >> 3) & 0x7F) << 9) as i16 >> 9) as i32
}

/// Возвращает (текст, длина в словах).
pub fn disassemble(op: u16, next: u16, pc_word: usize) -> (String, usize) {
    let d = rd(op);
    let r = rr(op);
    let next_pc = pc_word as i64 + 1;
    let abs_target = |k: i64| -> String { format!("0x{:04X}", ((next_pc + k) * 2).max(0) as u32) };
    let hex8 = |v: u32| format!("0x{:02X}", v);
    let s: String;
    let mut len = 1usize;
    let top = op >> 12;
    match top {
        0x0 => {
            let hi = op & 0xFF00;
            if hi == 0x0100 {
                s = format!("movw r{}, r{}", ((op >> 4) & 0x0F) * 2, (op & 0x0F) * 2);
            } else if hi == 0x0200 {
                s = format!("muls r{}, r{}", 16 + ((op >> 4) & 0x0F), 16 + (op & 0x0F));
            } else if hi == 0x0300 {
                let dd = 16 + ((op >> 4) & 7);
                let rrr = 16 + (op & 7);
                let m = match ((op >> 7) & 1, (op >> 3) & 1) {
                    (0, 0) => "mulsu",
                    (0, 1) => "fmul",
                    (1, 0) => "fmuls",
                    _ => "fmulsu",
                };
                s = format!("{} r{}, r{}", m, dd, rrr);
            } else {
                match (op >> 10) & 3 {
                    0 => match op {
                        0x0000 => s = "nop".into(),
                        _ => s = format!(".word 0x{:04X}", op),
                    },
                    1 => s = format!("cpc r{}, r{}", d, r),
                    2 => s = format!("sbc r{}, r{}", d, r),
                    _ => s = format!("add r{}, r{}", d, r),
                }
            }
        }
        0x1 => {
            let (m, lo) = match (op >> 10) & 3 {
                0 => ("cpse", "cpse"),
                1 => ("cp", "cp"),
                2 => ("sub", "sub"),
                _ => ("adc", "adc"),
            };
            let _ = lo;
            if m == "cpse" {
                let target = next_pc + 1 + 2 - 1; // длина пропускаемой инструкции учтена вызывающим
                let _ = target;
            }
            s = format!("{} r{}, r{}", m, d, r);
        }
        0x2 => {
            let m = match (op >> 10) & 3 {
                0 => "and",
                1 => "eor",
                2 => "or",
                _ => "mov",
            };
            s = format!("{} r{}, r{}", m, d, r);
        }
        0x3 => s = format!("cpi r{}, {}", 16 + ((op >> 4) & 0x0F), hex8(k8(op) as u32)),
        0x4 => s = format!("sbci r{}, {}", 16 + ((op >> 4) & 0x0F), hex8(k8(op) as u32)),
        0x5 => s = format!("subi r{}, {}", 16 + ((op >> 4) & 0x0F), hex8(k8(op) as u32)),
        0x6 => s = format!("ori r{}, {}", 16 + ((op >> 4) & 0x0F), hex8(k8(op) as u32)),
        0x7 => s = format!("andi r{}, {}", 16 + ((op >> 4) & 0x0F), hex8(k8(op) as u32)),
        0x8 | 0xA => {
            let q = ((op >> 8) & 0x20) | ((op >> 7) & 0x18) | (op & 0x07);
            let base = if op & 0x08 != 0 { "Y" } else { "Z" };
            if op & 0x0200 == 0 {
                s = format!("ldd r{}, {}+{}", d, base, q);
            } else {
                s = format!("std {}+{}, r{}", base, q, d);
            }
        }
        0x9 => {
            let (txt, l) = disasm_9(op, next);
            s = txt;
            len = l;
        }
        0xB => {
            let a = ((op >> 5) & 0x30) | (op & 0x0F);
            if op & 0x0800 == 0 {
                s = format!("in r{}, 0x{:02X}", d, a);
            } else {
                s = format!("out 0x{:02X}, r{}", a, d);
            }
        }
        0xC => s = format!("rjmp {}", abs_target(sext12(op) as i64)),
        0xD => s = format!("rcall {}", abs_target(sext12(op) as i64)),
        0xE => s = format!("ldi r{}, {}", 16 + ((op >> 4) & 0x0F), hex8(k8(op) as u32)),
        0xF => {
            if (op & 0xF800) == 0xF000 {
                let sfx = (op & 7) as usize;
                let names_set = ["brcs", "breq", "brmi", "brvs", "brlt", "brhs", "brts", "brie"];
                let names_clr = ["brcc", "brne", "brpl", "brvc", "brge", "brhc", "brtc", "brid"];
                let m = if op & 0x0400 == 0 { names_set[sfx] } else { names_clr[sfx] };
                s = format!("{} {}", m, abs_target(sext7(op) as i64));
            } else {
                let b = op & 7;
                match op & 0xFE08 {
                    0xF800 => s = format!("bld r{}, {}", d, b),
                    0xFA00 => s = format!("bst r{}, {}", d, b),
                    0xFC00 => s = format!("sbrc r{}, {}", d, b),
                    _ => s = format!("sbrs r{}, {}", d, b),
                }
            }
        }
        _ => s = format!(".word 0x{:04X}", op),
    }
    (s, len)
}

fn disasm_9(op: u16, next: u16) -> (String, usize) {
    let d = rd(op);
    let sub = op & 0x0F;
    let hex = |v: u16| format!("0x{:04X}", v);
    if (op & 0xFE00) == 0x9000 {
        match sub {
            0x0 => return (format!("lds r{}, {}", d, hex(next)), 2),
            0x1 => return (format!("ld r{}, Z+", d), 1),
            0x2 => return (format!("ld r{}, -Z", d), 1),
            0x4 => return (format!("lpm r{}, Z", d), 1),
            0x5 => return (format!("lpm r{}, Z+", d), 1),
            0x6 => return (format!("elpm r{}, Z", d), 1),
            0x7 => return (format!("elpm r{}, Z+", d), 1),
            0x9 => return (format!("ld r{}, Y+", d), 1),
            0xA => return (format!("ld r{}, -Y", d), 1),
            0xC => return (format!("ld r{}, X", d), 1),
            0xD => return (format!("ld r{}, X+", d), 1),
            0xE => return (format!("ld r{}, -X", d), 1),
            0xF => return (format!("pop r{}", d), 1),
            _ => return (format!(".word 0x{:04X}", op), 1),
        }
    }
    if (op & 0xFE00) == 0x9200 {
        match sub {
            0x0 => return (format!("sts {}, r{}", hex(next), d), 2),
            0x1 => return (format!("st Z+, r{}", d), 1),
            0x2 => return (format!("st -Z, r{}", d), 1),
            0x4 => return (format!("xch Z, r{}", d), 1),
            0x5 => return (format!("las Z, r{}", d), 1),
            0x6 => return (format!("lac Z, r{}", d), 1),
            0x7 => return (format!("lat Z, r{}", d), 1),
            0x9 => return (format!("st Y+, r{}", d), 1),
            0xA => return (format!("st -Y, r{}", d), 1),
            0xC => return (format!("st X, r{}", d), 1),
            0xD => return (format!("st X+, r{}", d), 1),
            0xE => return (format!("st -X, r{}", d), 1),
            0xF => return (format!("push r{}", d), 1),
            _ => return (format!(".word 0x{:04X}", op), 1),
        }
    }
    if (op & 0xFF0F) == 0x9408 {
        let s = (op >> 4) & 7;
        let names = ["sec", "sez", "sen", "sev", "ses", "seh", "set", "sei"];
        return (names[s as usize].to_string(), 1);
    }
    if (op & 0xFF0F) == 0x9488 {
        let s = (op >> 4) & 7;
        let names = ["clc", "clz", "cln", "clv", "cls", "clh", "clt", "cli"];
        return (names[s as usize].to_string(), 1);
    }
    if (op & 0xFE0F) == 0x9400 {
        let m = match sub {
            0x0 => "com",
            0x1 => "neg",
            0x2 => "swap",
            0x3 => "inc",
            0x5 => "asr",
            0x6 => "lsr",
            0x7 => "ror",
            0xA => "dec",
            _ => return (format!(".word 0x{:04X}", op), 1),
        };
        return (format!("{} r{}", m, d), 1);
    }
    match op {
        0x9508 => return ("ret".into(), 1),
        0x9518 => return ("reti".into(), 1),
        0x9588 => return ("sleep".into(), 1),
        0x9598 => return ("break".into(), 1),
        0x95A8 => return ("wdr".into(), 1),
        0x95C8 => return ("lpm".into(), 1),
        0x95D8 => return ("elpm".into(), 1),
        0x95E8 => return ("spm".into(), 1),
        0x95F8 => return ("spm Z+".into(), 1),
        0x9409 => return ("ijmp".into(), 1),
        0x9419 => return ("eijmp".into(), 1),
        0x9509 => return ("icall".into(), 1),
        0x9519 => return ("eicall".into(), 1),
        _ => {}
    }
    if (op & 0xFF0E) == 0x940C || (op & 0xFF0E) == 0x940E {
        let target = (((op & 0x01F0) as u32) << 13) | (((op & 1) as u32) << 16) | next as u32;
        let m = if (op & 0xFF0E) == 0x940E { "call" } else { "jmp" };
        return (format!("{} 0x{:04X}", m, target * 2), 2);
    }
    if (op & 0xFF00) == 0x9600 || (op & 0xFF00) == 0x9700 {
        let d = 24 + ((op >> 4) & 3) * 2;
        let k = ((op >> 2) & 0x30) | (op & 0x0F);
        let m = if (op & 0xFF00) == 0x9600 { "adiw" } else { "sbiw" };
        return (format!("{} r{}:r{}, {}", m, d + 1, d, k), 1);
    }
    if (op & 0xFC00) == 0x9800 {
        let a = (op >> 3) & 0x1F;
        let b = op & 7;
        let m = match (op >> 8) & 3 {
            0 => "cbi",
            1 => "sbic",
            2 => "sbi",
            _ => "sbis",
        };
        return (format!("{} 0x{:02X}, {}", m, a, b), 1);
    }
    if (op & 0xFC00) == 0x9C00 {
        return (format!("mul r{}, r{}", d, rr(op)), 1);
    }
    (format!(".word 0x{:04X}", op), 1)
}
