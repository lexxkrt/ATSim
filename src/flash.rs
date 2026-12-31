//! Прошивка реальных микроконтроллеров через программатор USBasp.
//!
//! ATSim не обращается к USB напрямую: команда формирует вызов `avrdude`
//! (`-c usbasp -p <МК> -U flash:w:firmware.hex:i`), который общается с USBasp.
//! Загруженная в сессию прошивка (`firmware_hex`) сохраняется в
//! `%LOCALAPPDATA%\ATSim\flash\firmware.hex`, поэтому в микроконтроллер записывается
//! ровно тот же образ, что выполняется в симуляторе. Файл передаётся avrdude по
//! относительному имени (рабочий каталог процесса — каталог прошивки), чтобы
//! двоеточие в пути `C:\...` не путало разбор `-U`.

use crate::avr::Chip;
use std::path::{Path, PathBuf};

/// Программатор для avrdude (`-c`).
pub const PROGRAMMER: &str = "usbasp";
/// Переменная окружения с путём к avrdude.exe (проверяется при автопоиске).
pub const AVRDUDE_ENV: &str = "ATSIM_AVRDUDE";
/// Страница загрузок avrdude (подсказка, если программа не найдена).
pub const AVRDUDE_RELEASES_URL: &str = "https://github.com/avrdudes/avrdude/releases";
/// Скорость ISP по умолчанию: ATtiny13 с заводской частотой 1,2 МГц не отвечает
/// на быстрый SCK USBasp, а 125 кГц надёжно работают для ATtiny13, ATtiny2313 и ATmega8.
pub const DEFAULT_SCK: &str = "125kHz";
/// Имя файла, в который сохраняется прошивка перед вызовом avrdude.
pub const HEX_FILE_NAME: &str = "firmware.hex";

/// Обозначение микроконтроллера для avrdude (`-p`).
pub fn part_for_chip(chip: Chip) -> &'static str {
    match chip {
        Chip::Attiny13 => "t13",
        Chip::Attiny2313 => "t2313",
        Chip::Atmega8 => "m8",
    }
}

/// Каталог для HEX-файла, передаваемого avrdude: `%LOCALAPPDATA%\ATSim\flash`.
pub fn flash_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("ATSim").join("flash")
}

/// Найти исполняемый файл avrdude: явно указанный путь, переменная окружения
/// `ATSIM_AVRDUDE`, `PATH`, затем типичные каталоги установки (Arduino IDE и др.).
pub fn find_avrdude(configured: Option<&str>) -> Option<PathBuf> {
    if let Some(p) = configured.and_then(resolve_avrdude) {
        return Some(p);
    }
    if let Some(env) = std::env::var_os(AVRDUDE_ENV) {
        if let Some(p) = resolve_avrdude(&env.to_string_lossy()) {
            return Some(p);
        }
    }
    if let Some(p) = search_in_path("avrdude.exe") {
        return Some(p);
    }
    common_avrdude_paths().into_iter().find(|p| p.is_file())
}

/// Разрешить строку из поля настроек: путь к файлу или имя программы в `PATH`.
/// Пустая строка и несуществующий файл дают `None`.
pub fn resolve_avrdude(input: &str) -> Option<PathBuf> {
    let t = input.trim().trim_matches('"').trim();
    if t.is_empty() {
        return None;
    }
    let p = Path::new(t);
    let has_dir = p.components().count() > 1 || p.is_absolute();
    if has_dir {
        return if p.is_file() { Some(p.to_path_buf()) } else { None };
    }
    search_in_path(t)
}

fn search_in_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let lower = name.to_ascii_lowercase();
    let names: Vec<String> = if lower.ends_with(".exe") {
        vec![name.to_string()]
    } else {
        vec![name.to_string(), format!("{}.exe", name)]
    };
    for dir in std::env::split_paths(&path) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        for n in &names {
            let cand = dir.join(n);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

/// Типичные места установки avrdude (Arduino IDE / Arduino15).
fn common_avrdude_paths() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let program_files = std::env::var_os("ProgramFiles").map(PathBuf::from);
    let program_files_x86 = std::env::var_os("ProgramFiles(x86)").map(PathBuf::from);
    // Arduino IDE 1.8: <Program Files>\Arduino\hardware\tools\avr\bin\avrdude.exe
    for base in [program_files.as_ref(), program_files_x86.as_ref()].into_iter().flatten() {
        out.push(base.join("Arduino").join("hardware").join("tools").join("avr").join("bin").join("avrdude.exe"));
    }
    // Arduino IDE 2.x / Arduino CLI: %LOCALAPPDATA%\Arduino15\packages\arduino\tools\avrdude\<версия>\bin\avrdude.exe
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let root = PathBuf::from(local)
            .join("Arduino15")
            .join("packages")
            .join("arduino")
            .join("tools")
            .join("avrdude");
        if let Ok(entries) = std::fs::read_dir(&root) {
            let mut dirs: Vec<PathBuf> = entries
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.is_dir())
                .collect();
            dirs.sort();
            for d in dirs {
                out.push(d.join("bin").join("avrdude.exe"));
            }
        }
    }
    out
}

/// Найти `avrdude.conf` рядом с avrdude.exe: в том же каталоге или в соседнем `etc`
/// (так устроены сборки Arduino: `bin\avrdude.exe` и `etc\avrdude.conf`).
pub fn find_conf(avrdude: &Path) -> Option<PathBuf> {
    let dir = avrdude.parent()?;
    let mut candidates = vec![dir.join("avrdude.conf"), dir.join("etc").join("avrdude.conf")];
    if let Some(parent) = dir.parent() {
        candidates.push(parent.join("etc").join("avrdude.conf"));
    }
    candidates.into_iter().find(|p| p.is_file())
}

/// Проверить и нормализовать скорость ISP для `-B`:
/// частота (`125kHz`, `1MHz`, регистр не важен) или период в микросекундах (`10`).
/// Пустая строка — скорость avrdude по умолчанию (параметр не передаётся).
pub fn validate_sck(s: &str) -> Result<String, String> {
    let t = s.trim();
    if t.is_empty() {
        return Ok(String::new());
    }
    let lower = t.to_ascii_lowercase();
    let (num, suffix) = if let Some(n) = lower.strip_suffix("khz") {
        (n, Some("kHz"))
    } else if let Some(n) = lower.strip_suffix("mhz") {
        (n, Some("MHz"))
    } else {
        (lower.as_str(), None)
    };
    let num = num.trim();
    if num.is_empty() || !num.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return Err(
            "Некорректная скорость ISP: укажите частоту (например, 125kHz) или период в микросекундах (например, 10)".into(),
        );
    }
    let v: f64 = num
        .parse()
        .map_err(|_| "Некорректная скорость ISP: не удалось прочитать число".to_string())?;
    if !v.is_finite() || v <= 0.0 {
        return Err("Скорость ISP должна быть больше нуля".into());
    }
    Ok(match suffix {
        Some(sfx) => format!("{}{}", num, sfx),
        None => num.to_string(),
    })
}

/// Аргументы avrdude для записи (и, по желанию, проверки) прошивки.
/// Файл передаётся по имени в рабочем каталоге процесса (см. `HEX_FILE_NAME`).
pub fn build_args(part: &str, verify: bool, sck: &str) -> Vec<String> {
    let mut a: Vec<String> = vec!["-c".into(), PROGRAMMER.into(), "-p".into(), part.into()];
    let sck = sck.trim();
    if !sck.is_empty() {
        a.push("-B".into());
        a.push(sck.to_string());
    }
    a.push("-U".into());
    a.push(format!("flash:w:{}:i", HEX_FILE_NAME));
    if verify {
        a.push("-U".into());
        a.push(format!("flash:v:{}:i", HEX_FILE_NAME));
    }
    a
}

/// Собрать аргументы вместе с `-C <avrdude.conf>` (если файл найден рядом с avrdude).
pub fn build_args_with_conf(avrdude: &Path, part: &str, verify: bool, sck: &str) -> Vec<String> {
    let mut a: Vec<String> = Vec::new();
    if let Some(conf) = find_conf(avrdude) {
        a.push("-C".into());
        a.push(conf.display().to_string());
    }
    a.extend(build_args(part, verify, sck));
    a
}

fn quote_arg(s: &str) -> String {
    if s.contains(' ') || s.contains('\t') || s.contains('"') {
        format!("\"{}\"", s.replace('"', "\\\""))
    } else {
        s.to_string()
    }
}

/// Команда для показа пользователю: имя avrdude и аргументы.
pub fn command_preview(avrdude: &Path, args: &[String]) -> String {
    let exe = avrdude
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| avrdude.display().to_string());
    let mut parts = vec![quote_arg(&exe)];
    parts.extend(args.iter().map(|a| quote_arg(a)));
    parts.join(" ")
}

/// Количество байт данных в тексте Intel HEX (для подписи в диалоге).
pub fn hex_data_bytes(hex: &str) -> usize {
    let mut total = 0usize;
    for line in hex.lines() {
        let line = line.trim();
        let Some(body) = line.strip_prefix(':') else {
            continue;
        };
        if body.len() < 8 {
            continue;
        }
        let Some(len) = u8::from_str_radix(&body[0..2], 16).ok() else {
            continue;
        };
        let Some(rec_type) = u8::from_str_radix(&body[6..8], 16).ok() else {
            continue;
        };
        if rec_type == 0 {
            total += len as usize;
        }
    }
    total
}

/// Сохранить загруженную прошивку в `dir\firmware.hex` для передачи в avrdude.
/// Возвращает путь к записанному файлу.
pub fn materialize_hex(dir: &Path, hex_text: &str) -> Result<PathBuf, String> {
    let text = hex_text.trim_start_matches('\u{feff}').trim();
    if text.is_empty() {
        return Err("Прошивка не загружена".into());
    }
    std::fs::create_dir_all(dir)
        .map_err(|e| format!("Не удалось создать каталог {}: {}", dir.display(), e))?;
    let path = dir.join(HEX_FILE_NAME);
    let mut content = String::with_capacity(text.len() + 1);
    content.push_str(text);
    content.push('\n');
    std::fs::write(&path, content)
        .map_err(|e| format!("Не удалось записать файл прошивки {}: {}", path.display(), e))?;
    Ok(path)
}

/// Понятная подсказка по выводу avrdude при ошибке прошивки.
pub fn explain_failure(log: &str) -> String {
    let l = log.to_ascii_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|n| l.contains(n));
    if has(&["could not find usb device", "no usb device", "failed to find usbasp", "cannot open usb device", "libusb_open"]) {
        return "Программатор USBasp не найден. Проверьте подключение USBasp; на Windows для него может понадобиться драйвер libusb/WinUSB (например, через Zadig).".into();
    }
    if has(&[
        "open config file",
        "cannot open config",
        "could not open config",
        "error reading config",
        "config file not found",
    ]) {
        return "Не найден файл конфигурации avrdude.conf рядом с avrdude.exe — укажите другой avrdude или положите avrdude.conf в его каталог.".into();
    }
    if has(&["target does not answer", "initialization failed", "rc = -1", "rc=-1"]) {
        return "Микроконтроллер не отвечает. Проверьте питание и подключение ISP (MOSI, MISO, SCK, RST, VCC, GND) и снизьте скорость ISP (например, 125kHz или 10 мкс).".into();
    }
    if has(&["invalid device signature", "expected signature", "device signature", "yikes"]) {
        return "Сигнатура микроконтроллера не совпадает с выбранным типом в проекте (или связь нестабильна). Проверьте тип МК на схеме и подключение ISP.".into();
    }
    if has(&["verification error", "verify error", "mismatch", "verification failed"]) {
        return "Ошибка проверки записанной прошивки. Повторите прошивку; если ошибка остаётся — проверьте питание и качество связи с МК.".into();
    }
    if has(&["can't open file", "cannot open file", "could not open file", "no such file"]) {
        return "Не удалось открыть файл прошивки для avrdude. Повторите прошивку.".into();
    }
    "avrdude завершился с ошибкой — подробности в журнале ниже.".into()
}

// ---------------------------------------------------------------------------
// Схема подключения программатора USBasp (ISP)
// ---------------------------------------------------------------------------

/// Стандартный 10-контактный разъём ISP программатора USBasp (2×5, вид со стороны
/// шлейфа/ключом вверх): (контакт, сигнал). Контакты 4, 6, 8, 10 — общий GND.
pub const USBASP_HEADER: [(&str, &str); 10] = [
    ("1", "MOSI"),
    ("2", "VCC"),
    ("3", "NC"),
    ("4", "GND"),
    ("5", "RESET"),
    ("6", "GND"),
    ("7", "SCK"),
    ("8", "GND"),
    ("9", "MISO"),
    ("10", "GND"),
];

/// Один провод ISP от разъёма USBasp к выводу микроконтроллера.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IspWire {
    /// Сигнал ISP: `MOSI`, `MISO`, `SCK`, `RESET`, `VCC` или `GND`.
    pub signal: &'static str,
    /// Контакты разъёма USBasp (номера 1..10; у GND их несколько через запятую).
    pub usbasp_pins: &'static str,
    /// Номер вывода МК в корпусе DIP (с 1).
    pub mcu_pin: usize,
    /// Имя вывода МК (совпадает с `schematic::mcu_pin_names`).
    pub mcu_name: &'static str,
    /// Подпись функции вывода (например, `MOSI`, `RESET`) или дополнение по питанию.
    pub mcu_note: &'static str,
}

const ISP_TINY13: [IspWire; 6] = [
    IspWire { signal: "MOSI", usbasp_pins: "1", mcu_pin: 5, mcu_name: "PB0", mcu_note: "MOSI" },
    IspWire { signal: "MISO", usbasp_pins: "9", mcu_pin: 6, mcu_name: "PB1", mcu_note: "MISO" },
    IspWire { signal: "SCK", usbasp_pins: "7", mcu_pin: 7, mcu_name: "PB2", mcu_note: "SCK" },
    IspWire { signal: "RESET", usbasp_pins: "5", mcu_pin: 1, mcu_name: "PB5", mcu_note: "RESET" },
    IspWire { signal: "VCC", usbasp_pins: "2", mcu_pin: 8, mcu_name: "VCC", mcu_note: "" },
    IspWire { signal: "GND", usbasp_pins: "4, 6, 8, 10", mcu_pin: 4, mcu_name: "GND", mcu_note: "" },
];

const ISP_TINY2313: [IspWire; 6] = [
    IspWire { signal: "MOSI", usbasp_pins: "1", mcu_pin: 17, mcu_name: "PB5", mcu_note: "MOSI" },
    IspWire { signal: "MISO", usbasp_pins: "9", mcu_pin: 18, mcu_name: "PB6", mcu_note: "MISO" },
    IspWire { signal: "SCK", usbasp_pins: "7", mcu_pin: 19, mcu_name: "PB7", mcu_note: "SCK" },
    IspWire { signal: "RESET", usbasp_pins: "5", mcu_pin: 1, mcu_name: "PA2", mcu_note: "RESET" },
    IspWire { signal: "VCC", usbasp_pins: "2", mcu_pin: 20, mcu_name: "VCC", mcu_note: "" },
    IspWire { signal: "GND", usbasp_pins: "4, 6, 8, 10", mcu_pin: 10, mcu_name: "GND", mcu_note: "" },
];

const ISP_MEGA8: [IspWire; 6] = [
    IspWire { signal: "MOSI", usbasp_pins: "1", mcu_pin: 17, mcu_name: "PB3", mcu_note: "MOSI" },
    IspWire { signal: "MISO", usbasp_pins: "9", mcu_pin: 18, mcu_name: "PB4", mcu_note: "MISO" },
    IspWire { signal: "SCK", usbasp_pins: "7", mcu_pin: 19, mcu_name: "PB5", mcu_note: "SCK" },
    IspWire { signal: "RESET", usbasp_pins: "5", mcu_pin: 1, mcu_name: "PC6", mcu_note: "RESET" },
    IspWire { signal: "VCC", usbasp_pins: "2", mcu_pin: 7, mcu_name: "VCC", mcu_note: "AVCC (вывод 20)" },
    IspWire { signal: "GND", usbasp_pins: "4, 6, 8, 10", mcu_pin: 8, mcu_name: "GND", mcu_note: "вывод 22" },
];

/// Подключение USBasp (ISP) к выводам выбранного МК (корпус DIP).
pub fn isp_wires(chip: Chip) -> &'static [IspWire] {
    match chip {
        Chip::Attiny13 => &ISP_TINY13,
        Chip::Attiny2313 => &ISP_TINY2313,
        Chip::Atmega8 => &ISP_MEGA8,
    }
}

/// Подсказки к схеме подключения USBasp для выбранного МК.
pub fn isp_hints(chip: Chip) -> &'static [&'static str] {
    match chip {
        Chip::Attiny13 => &[
            "Заводская частота ATtiny13 — 1,2 МГц (внутренний генератор 9,6 МГц / 8), поэтому USBasp работает на скорости 125 кГц (в ATSim она выбрана по умолчанию).",
            "Если плата питается от отдельного источника, провод VCC от USBasp не подключайте — соедините только GND.",
        ],
        Chip::Attiny2313 => &[
            "Заводская частота ATtiny2313 — 1 МГц (внутренний генератор 8 МГц / 8): подходит скорость ISP 125 кГц.",
            "VCC — вывод 20, GND — вывод 10. Если плата питается отдельно, VCC от USBasp не подключайте.",
        ],
        Chip::Atmega8 => &[
            "Для ATmega8 соедините AVCC (вывод 20) с VCC, а вывод 22 — с GND; заводская частота 1 МГц, скорость ISP 125 кГц.",
            "Если плата питается от отдельного источника, провод VCC от USBasp не подключайте — соедините только GND.",
        ],
    }
}

// ---------------------------------------------------------------------------
// Разбор потока вывода avrdude (строки и прогресс-бар с возвратом каретки)
// ---------------------------------------------------------------------------

/// Фрагмент вывода avrdude.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutChunk {
    /// Обычная строка (перевод строки `\n` / `\r\n`).
    Line(String),
    /// Текущая строка прогресса, перерисованная через `\r` (заменяет предыдущую).
    Progress(String),
}

/// Потоковый разделитель вывода на строки и обновления прогресса.
#[derive(Default)]
pub struct OutputSplitter {
    buf: Vec<u8>,
}

impl OutputSplitter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn feed(&mut self, data: &[u8]) -> Vec<OutChunk> {
        self.buf.extend_from_slice(data);
        let mut out = Vec::new();
        loop {
            let Some(i) = self.buf.iter().position(|&b| b == b'\n' || b == b'\r') else {
                break;
            };
            let sep = self.buf[i];
            let (skip, progress) = if sep == b'\r' {
                match self.buf.get(i + 1) {
                    Some(&b'\n') => (2, false),
                    Some(_) => (1, true),
                    // Возврат каретки в самом конце буфера: ждём следующий байт,
                    // чтобы отличить «\r\n» (строка) от перерисовки прогресса «\r».
                    None => break,
                }
            } else {
                (1, false)
            };
            let seg: Vec<u8> = self.buf[..i].to_vec();
            self.buf.drain(..i + skip);
            let text = String::from_utf8_lossy(&seg).trim_end().to_string();
            if text.is_empty() {
                continue;
            }
            out.push(if progress {
                OutChunk::Progress(text)
            } else {
                OutChunk::Line(text)
            });
        }
        out
    }

    /// Остаток буфера без завершающего перевода строки (в конце вывода).
    /// Если хвост заканчивался возвратом каретки (перерисовка прогресса), это `Progress`.
    pub fn flush(&mut self) -> Option<OutChunk> {
        let raw = std::mem::take(&mut self.buf);
        let text = String::from_utf8_lossy(&raw);
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return None;
        }
        let last = trimmed.rsplit(['\r', '\n']).map(str::trim).find(|s| !s.is_empty())?;
        let progress = raw.last() == Some(&b'\r');
        Some(if progress {
            OutChunk::Progress(last.to_string())
        } else {
            OutChunk::Line(trimmed.to_string())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn part_names_for_chips() {
        assert_eq!(part_for_chip(Chip::Attiny13), "t13");
        assert_eq!(part_for_chip(Chip::Attiny2313), "t2313");
        assert_eq!(part_for_chip(Chip::Atmega8), "m8");
    }

    #[test]
    fn args_for_usbasp_flash_and_verify() {
        let a = build_args("t13", true, "125kHz");
        assert_eq!(
            a,
            vec![
                "-c", "usbasp", "-p", "t13", "-B", "125kHz",
                "-U", "flash:w:firmware.hex:i",
                "-U", "flash:v:firmware.hex:i"
            ]
        );
        let b = build_args("m8", false, "");
        assert_eq!(b, vec!["-c", "usbasp", "-p", "m8", "-U", "flash:w:firmware.hex:i"]);
        assert!(!b.iter().any(|x| x == "-B"));
        assert!(!b.iter().any(|x| x.contains("flash:v")));
    }

    #[test]
    fn sck_validation_and_normalization() {
        assert_eq!(validate_sck(""), Ok(String::new()));
        assert_eq!(validate_sck("   "), Ok(String::new()));
        assert_eq!(validate_sck("125kHz"), Ok("125kHz".into()));
        assert_eq!(validate_sck("125khz"), Ok("125kHz".into()));
        assert_eq!(validate_sck(" 1MHz "), Ok("1MHz".into()));
        assert_eq!(validate_sck("125 kHz"), Ok("125kHz".into()));
        assert_eq!(validate_sck("10"), Ok("10".into()));
        assert_eq!(validate_sck("0.5"), Ok("0.5".into()));
        assert!(validate_sck("0").is_err());
        assert!(validate_sck("-5").is_err());
        assert!(validate_sck("abc").is_err());
        assert!(validate_sck("125kHz; rm").is_err());
        assert!(validate_sck("1GHz").is_err());
    }

    #[test]
    fn command_preview_quotes_spaces() {
        let cmd = command_preview(
            Path::new("C:\\avr\\bin\\avrdude.exe"),
            &build_args("m8", true, "125kHz"),
        );
        assert_eq!(
            cmd,
            "avrdude.exe -c usbasp -p m8 -B 125kHz -U flash:w:firmware.hex:i -U flash:v:firmware.hex:i"
        );
        let quoted = command_preview(
            Path::new("C:\\Program Files\\avrdude\\avrdude.exe"),
            &["-C".into(), "C:\\Program Files\\avr\\avrdude.conf".into()],
        );
        assert_eq!(quoted, "avrdude.exe -C \"C:\\Program Files\\avr\\avrdude.conf\"");
    }

    #[test]
    fn hex_data_bytes_counts_records() {
        assert_eq!(hex_data_bytes(include_str!("../firmware/examples/tiny13_blink.hex")), 82);
        assert_eq!(hex_data_bytes(include_str!("../firmware/examples/tiny13_button_relay.hex")), 112);
        assert_eq!(hex_data_bytes(include_str!("../firmware/examples/mega8_thermo.hex")), 1596);
        assert_eq!(hex_data_bytes(include_str!("../firmware/examples/mega8_rtc.hex")), 1070);
        assert_eq!(hex_data_bytes(""), 0);
    }

    #[test]
    fn materialize_hex_writes_firmware_file() {
        let dir = std::env::temp_dir().join(format!("atsim_flash_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(materialize_hex(&dir, "   ").is_err());
        let hex = include_str!("../firmware/examples/tiny13_blink.hex");
        let path = materialize_hex(&dir, hex).unwrap();
        assert_eq!(path.file_name().unwrap(), HEX_FILE_NAME);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.ends_with('\n'));
        assert_eq!(hex_data_bytes(&text), 82);
        // Повторная запись перезаписывает файл.
        let path2 = materialize_hex(&dir, "\u{feff}:00000001FF\n").unwrap();
        assert_eq!(path2, path);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), ":00000001FF\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn find_conf_next_to_bin_or_etc() {
        let root = std::env::temp_dir().join(format!("atsim_conf_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let bin = root.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let exe = bin.join("avrdude.exe");
        std::fs::write(&exe, b"").unwrap();
        assert_eq!(find_conf(&exe), None);
        // Вариант Arduino: bin\avrdude.exe и etc\avrdude.conf.
        std::fs::create_dir_all(root.join("etc")).unwrap();
        std::fs::write(root.join("etc").join("avrdude.conf"), "conf").unwrap();
        assert_eq!(find_conf(&exe), Some(root.join("etc").join("avrdude.conf")));
        // Вариант, где avrdude.conf лежит рядом с exe, приоритетнее.
        std::fs::write(bin.join("avrdude.conf"), "conf").unwrap();
        assert_eq!(find_conf(&exe), Some(bin.join("avrdude.conf")));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn resolve_avrdude_checks_path_and_file() {
        let exe = std::env::current_exe().unwrap();
        assert_eq!(resolve_avrdude(""), None);
        assert_eq!(resolve_avrdude("   "), None);
        assert_eq!(resolve_avrdude("C:\\definitely\\not\\here\\avrdude.exe"), None);
        assert_eq!(resolve_avrdude(&format!("\"{}\"", exe.display())), Some(exe));
        // Имя без каталога ищется в PATH: заведомо существующая команда cmd.exe.
        if cfg!(windows) {
            let found = resolve_avrdude("cmd.exe").expect("cmd.exe должен найтись в PATH");
            assert!(found.is_file());
            assert_eq!(found.file_name().unwrap().to_string_lossy().to_ascii_lowercase(), "cmd.exe");
        }
    }

    #[test]
    fn explain_failure_recognizes_common_errors() {
        let usb = explain_failure("avrdude: error: could not find USB device with vid=0x16c0 pid=0x5dc");
        assert!(usb.contains("USBasp не найден"), "{}", usb);
        let noanswer = explain_failure("Error: program enable: target does not answer (0x01)\nError: initialization failed  (rc = -1)");
        assert!(noanswer.contains("не отвечает") && noanswer.contains("125kHz"), "{}", noanswer);
        let sig = explain_failure("Yikes! Invalid device signature.\nError: expected signature for ATmega8 is 1E 93 07");
        assert!(sig.contains("Сигнатура"), "{}", sig);
        // Строка запуска с путём к avrdude.conf не должна приниматься за ошибку конфигурации.
        let wrong_chip = explain_failure(
            "Запуск: avrdude.exe -C C:\\avr\\bin\\avrdude.conf -c usbasp -p m8 -B 125kHz -U flash:w:firmware.hex:i\nDevice signature = 1E 90 07 (ATtiny13, ATtiny13A)\nError: expected signature for ATmega8 is 1E 93 07\navrdude завершился с кодом 1",
        );
        assert!(wrong_chip.contains("Сигнатура"), "{}", wrong_chip);
        assert!(!wrong_chip.contains("avrdude.conf"), "{}", wrong_chip);
        let conf = explain_failure("avrdude: error reading system wide configuration file \"avrdude.conf\"\nError: cannot open config file");
        assert!(conf.contains("avrdude.conf"), "{}", conf);
        let verify = explain_failure("Error: verification error, first mismatch at byte 0x0000");
        assert!(verify.contains("проверки"), "{}", verify);
        let generic = explain_failure("something strange happened");
        assert!(generic.contains("avrdude завершился с ошибкой"), "{}", generic);
    }

    #[test]
    fn usbasp_header_matches_standard_isp_pinout() {
        assert_eq!(USBASP_HEADER.len(), 10);
        let sig = |pin: &str| USBASP_HEADER.iter().find(|(p, _)| *p == pin).map(|(_, s)| *s);
        assert_eq!(sig("1"), Some("MOSI"));
        assert_eq!(sig("2"), Some("VCC"));
        assert_eq!(sig("3"), Some("NC"));
        assert_eq!(sig("4"), Some("GND"));
        assert_eq!(sig("5"), Some("RESET"));
        assert_eq!(sig("6"), Some("GND"));
        assert_eq!(sig("7"), Some("SCK"));
        assert_eq!(sig("8"), Some("GND"));
        assert_eq!(sig("9"), Some("MISO"));
        assert_eq!(sig("10"), Some("GND"));
    }

    #[test]
    fn isp_wiring_is_consistent_with_pin_names_and_header() {
        use crate::schematic::{mcu_gpio_index, mcu_pin_names};
        let signals = ["MOSI", "MISO", "SCK", "RESET", "VCC", "GND"];
        // Ожидаемые номера выводов DIP для сигналов ISP: MOSI, MISO, SCK, RESET.
        let expected = [
            (Chip::Attiny13, 5usize, 6, 7, 1),
            (Chip::Attiny2313, 17, 18, 19, 1),
            (Chip::Atmega8, 17, 18, 19, 1),
        ];
        for (chip, mosi, miso, sck, reset) in expected {
            let wires = isp_wires(chip);
            let got: Vec<&str> = wires.iter().map(|w| w.signal).collect();
            assert_eq!(got, signals, "{:?}", chip);
            let pin_of = |s: &str| wires.iter().find(|w| w.signal == s).unwrap().mcu_pin;
            assert_eq!((pin_of("MOSI"), pin_of("MISO"), pin_of("SCK"), pin_of("RESET")), (mosi, miso, sck, reset), "{:?}", chip);
            let names = mcu_pin_names(chip);
            for w in wires {
                assert!(w.mcu_pin >= 1 && w.mcu_pin <= names.len(), "{:?} {:?}: нет вывода {}", chip, w.signal, w.mcu_pin);
                assert_eq!(names[w.mcu_pin - 1], w.mcu_name, "{:?} {:?}", chip, w.signal);
                // Контакты USBasp в описании провода соответствуют стандартному разъёму.
                for part in w.usbasp_pins.split(',') {
                    let p = part.trim();
                    let (_, header_sig) = USBASP_HEADER
                        .iter()
                        .find(|(n, _)| *n == p)
                        .unwrap_or_else(|| panic!("{:?}: нет контакта {} на разъёме USBasp", w.signal, p));
                    assert_eq!(*header_sig, w.signal, "{:?}: контакт {} на USBasp — это {}", w.signal, p, header_sig);
                }
                // Сигнальные выводы (MOSI/MISO/SCK/RESET) — это выводы GPIO МК.
                if matches!(w.signal, "MOSI" | "MISO" | "SCK" | "RESET") {
                    assert!(mcu_gpio_index(chip, w.mcu_pin - 1).is_some(), "{:?}: {:?} не GPIO", chip, w.signal);
                }
            }
            assert!(!isp_hints(chip).is_empty());
        }
    }

    #[test]
    fn output_splitter_handles_lines_and_carriage_returns() {
        let mut s = OutputSplitter::new();
        let mut chunks = Vec::new();
        // Поток приходит кусками, в том числе посреди строки и посреди CRLF.
        for part in [
            "Avrdude".as_bytes(),
            b" done.\r",
            b"\nReading | 10% 0.01s\rReading | 50% 0.05s\r",
            b"Reading | 100% 0.10s\nAvrdude done.  Thank you.\r\n",
        ] {
            chunks.extend(s.feed(part));
        }
        assert_eq!(
            chunks,
            vec![
                OutChunk::Line("Avrdude done.".into()),
                OutChunk::Progress("Reading | 10% 0.01s".into()),
                OutChunk::Progress("Reading | 50% 0.05s".into()),
                OutChunk::Line("Reading | 100% 0.10s".into()),
                OutChunk::Line("Avrdude done.  Thank you.".into()),
            ]
        );
        assert_eq!(s.flush(), None);
        // Хвост без перевода строки возвращается через flush().
        assert!(s.feed(b"tail").is_empty());
        assert_eq!(s.flush(), Some(OutChunk::Line("tail".into())));
        assert_eq!(s.flush(), None);
        // Хвост, завершённый возвратом каретки, — обновление прогресса.
        assert!(s.feed(b"Writing | 50% 0.01s\r").is_empty());
        assert_eq!(s.flush(), Some(OutChunk::Progress("Writing | 50% 0.01s".into())));
        assert_eq!(s.flush(), None);
    }
}
