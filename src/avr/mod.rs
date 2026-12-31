//! Ядро эмуляции 8-битных AVR: ATtiny13, ATtiny2313 и ATmega8.
pub mod cpu;
pub mod disasm;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Chip {
    Attiny13,
    Attiny2313,
    Atmega8,
}

impl Chip {
    pub fn name(self) -> &'static str {
        match self {
            Chip::Attiny13 => "ATtiny13",
            Chip::Attiny2313 => "ATtiny2313",
            Chip::Atmega8 => "ATmega8",
        }
    }
    pub fn info(self) -> DeviceInfo {
        match self {
            Chip::Attiny13 => DeviceInfo {
                name: "ATtiny13",
                flash_words: 512,
                flash_bytes: 1024,
                sram_size: 64,
                eeprom_size: 64,
                ramend: 0x9F,
                default_clock: 1_200_000,
            },
            Chip::Attiny2313 => DeviceInfo {
                name: "ATtiny2313",
                flash_words: 1024,
                flash_bytes: 2048,
                sram_size: 128,
                eeprom_size: 128,
                ramend: 0xDF,
                // Заводская частота: внутренний генератор 8 МГц с делителем на 8.
                default_clock: 1_000_000,
            },
            Chip::Atmega8 => DeviceInfo {
                name: "ATmega8",
                flash_words: 4096,
                flash_bytes: 8192,
                sram_size: 1024,
                eeprom_size: 512,
                ramend: 0x45F,
                default_clock: 8_000_000,
            },
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct DeviceInfo {
    pub name: &'static str,
    pub flash_words: usize,
    pub flash_bytes: usize,
    pub sram_size: usize,
    pub eeprom_size: usize,
    pub ramend: u16,
    pub default_clock: u32,
}

/// Разбор Intel HEX. Возвращает количество загруженных байт.
pub fn parse_intel_hex(text: &str, flash_bytes: &mut [u8]) -> Result<usize, String> {
    let mut base: u32 = 0;
    let mut count = 0usize;
    let mut eof = false;
    for (ln, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if !line.starts_with(':') {
            return Err(format!("Строка {}: запись не начинается с ':'", ln + 1));
        }
        let hex = &line[1..];
        if hex.len() % 2 != 0 {
            return Err(format!("Строка {}: нечётное число hex-символов", ln + 1));
        }
        let mut bytes = Vec::with_capacity(hex.len() / 2);
        let hb = hex.as_bytes();
        for i in (0..hb.len()).step_by(2) {
            let s = std::str::from_utf8(&hb[i..i + 2]).map_err(|_| "некорректный UTF-8".to_string())?;
            let b = u8::from_str_radix(s, 16)
                .map_err(|_| format!("Строка {}: некорректный hex-байт '{}'", ln + 1, s))?;
            bytes.push(b);
        }
        if bytes.len() < 5 {
            return Err(format!("Строка {}: слишком короткая запись", ln + 1));
        }
        let len = bytes[0] as usize;
        if bytes.len() != len + 5 {
            return Err(format!("Строка {}: длина записи не совпадает с заголовком", ln + 1));
        }
        let sum: u8 = bytes.iter().fold(0u8, |a, b| a.wrapping_add(*b));
        if sum != 0 {
            return Err(format!("Строка {}: ошибка контрольной суммы", ln + 1));
        }
        let addr = ((bytes[1] as u32) << 8) | bytes[2] as u32;
        let rtype = bytes[3];
        let payload = &bytes[4..4 + len];
        match rtype {
            0x00 => {
                for (i, b) in payload.iter().enumerate() {
                    let a = (base + addr + i as u32) as usize;
                    if a < flash_bytes.len() {
                        flash_bytes[a] = *b;
                        count += 1;
                    } else if *b != 0xFF {
                        return Err(format!(
                            "Строка {}: адрес 0x{:04X} вне памяти программ ({} байт)",
                            ln + 1,
                            a,
                            flash_bytes.len()
                        ));
                    }
                }
            }
            0x01 => {
                eof = true;
                break;
            }
            0x02 => {
                if payload.len() >= 2 {
                    base = (((payload[0] as u32) << 8) | payload[1] as u32) << 4;
                }
            }
            0x04 => {
                if payload.len() >= 2 {
                    base = (((payload[0] as u32) << 8) | payload[1] as u32) << 16;
                }
            }
            0x03 | 0x05 => {}
            _ => {}
        }
    }
    if !eof && count == 0 {
        return Err("Файл не содержит данных".into());
    }
    Ok(count)
}
