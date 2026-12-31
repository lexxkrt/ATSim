//! Настройки приложения: тема оформления, автоматическая проверка обновлений,
//! время последней проверки и версия обновления, отложенная пользователем,
//! параметры прошивки через USBasp (путь к avrdude, скорость ISP, проверка).
//!
//! Файл: `%APPDATA%\ATSim\settings.txt`. Формат — строки `ключ=значение`.
//! Старый формат (одна строка `dark` или `light`) по-прежнему читается.

use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// Тёмная тема оформления.
    pub dark: bool,
    /// Автоматически проверять обновления (при запуске и раз в час, пока приложение открыто).
    pub auto_update: bool,
    /// Время последней проверки обновлений (секунды Unix).
    pub last_update_check: u64,
    /// Версия обновления, которую пользователь отложил кнопкой «Позже»
    /// (автоматическая проверка не будет предлагать её снова).
    pub skipped_version: Option<String>,
    /// Путь к avrdude.exe для прошивки через USBasp (`None` — искать автоматически).
    pub flash_avrdude: Option<String>,
    /// Проверять прошивку после записи (`avrdude -U flash:v:...`).
    pub flash_verify: bool,
    /// Скорость ISP для avrdude (`-B`): частота (`125kHz`) или период в мкс (`10`);
    /// `None` — не передавать параметр (скорость avrdude по умолчанию).
    pub flash_sck: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            dark: false,
            auto_update: true,
            last_update_check: 0,
            skipped_version: None,
            flash_avrdude: None,
            flash_verify: true,
            flash_sck: Some(crate::flash::DEFAULT_SCK.to_string()),
        }
    }
}

impl Settings {
    /// Каталог настроек приложения: `%APPDATA%\ATSim` (или запасные варианты).
    pub fn data_dir() -> Option<PathBuf> {
        let base = std::env::var_os("APPDATA")
            .or_else(|| std::env::var_os("LOCALAPPDATA"))
            .or_else(|| std::env::var_os("HOME"))?;
        Some(PathBuf::from(base).join("ATSim"))
    }

    pub fn settings_path() -> Option<PathBuf> {
        Self::data_dir().map(|d| d.join("settings.txt"))
    }

    /// Прочитать настройки; при отсутствии или ошибке — значения по умолчанию.
    pub fn load() -> Self {
        Self::settings_path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .map(|t| Self::parse(&t))
            .unwrap_or_default()
    }

    /// Сохранить настройки (ошибки записи игнорируются).
    pub fn save(&self) {
        if let Some(p) = Self::settings_path() {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(p, self.to_text());
        }
    }

    /// Разобрать содержимое файла настроек (включая старый формат `dark`/`light`).
    pub fn parse(text: &str) -> Self {
        let mut s = Settings::default();
        let trimmed = text.trim();
        // Старый формат: единственное слово «dark» или «light».
        if !trimmed.is_empty() && !trimmed.contains('=') && !trimmed.contains('\n') {
            s.dark = trimmed.eq_ignore_ascii_case("dark");
            return s;
        }
        for line in trimmed.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let (k, v) = (k.trim(), v.trim());
            match k {
                "dark" => s.dark = v.eq_ignore_ascii_case("dark") || v == "1" || v.eq_ignore_ascii_case("true"),
                "auto_update" => {
                    s.auto_update = !(v == "0" || v.eq_ignore_ascii_case("false") || v.eq_ignore_ascii_case("off"));
                }
                "last_update_check" => s.last_update_check = v.parse().unwrap_or(0),
                "skipped_version" => {
                    s.skipped_version = if v.is_empty() { None } else { Some(v.to_string()) };
                }
                "flash_avrdude" => {
                    s.flash_avrdude = if v.is_empty() { None } else { Some(v.to_string()) };
                }
                "flash_verify" => {
                    s.flash_verify = !(v == "0" || v.eq_ignore_ascii_case("false") || v.eq_ignore_ascii_case("off"));
                }
                "flash_sck" => {
                    s.flash_sck = if v.is_empty() { None } else { Some(v.to_string()) };
                }
                _ => {}
            }
        }
        s
    }

    pub fn to_text(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!("dark={}\n", if self.dark { "dark" } else { "light" }));
        out.push_str(&format!("auto_update={}\n", if self.auto_update { "1" } else { "0" }));
        out.push_str(&format!("last_update_check={}\n", self.last_update_check));
        if let Some(v) = &self.skipped_version {
            out.push_str(&format!("skipped_version={}\n", v));
        }
        out.push_str(&format!(
            "flash_avrdude={}\n",
            self.flash_avrdude.as_deref().unwrap_or("")
        ));
        out.push_str(&format!("flash_verify={}\n", if self.flash_verify { "1" } else { "0" }));
        out.push_str(&format!(
            "flash_sck={}\n",
            self.flash_sck.as_deref().unwrap_or("")
        ));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_format_is_read() {
        assert!(Settings::parse("dark\n").dark);
        assert!(!Settings::parse("light\n").dark);
        let s = Settings::parse("dark");
        assert!(s.auto_update, "автообновление по умолчанию включено");
        assert_eq!(s.last_update_check, 0);
    }

    #[test]
    fn full_roundtrip() {
        let s = Settings {
            dark: true,
            auto_update: false,
            last_update_check: 1_767_225_600,
            skipped_version: Some("0.1.7".into()),
            flash_avrdude: Some("C:\\avr\\bin\\avrdude.exe".into()),
            flash_verify: false,
            flash_sck: Some("10".into()),
        };
        let text = s.to_text();
        assert_eq!(Settings::parse(&text), s);
    }

    #[test]
    fn defaults_and_unknown_keys() {
        let s = Settings::parse("foo=bar\nauto_update=0\nlast_update_check=42\nskipped_version=0.1.9\n");
        assert!(!s.dark);
        assert!(!s.auto_update);
        assert_eq!(s.last_update_check, 42);
        assert_eq!(s.skipped_version.as_deref(), Some("0.1.9"));
        // Параметры прошивки по умолчанию: путь не задан, проверка включена, 125 кГц.
        assert_eq!(s.flash_avrdude, None);
        assert!(s.flash_verify);
        assert_eq!(s.flash_sck.as_deref(), Some("125kHz"));
    }

    #[test]
    fn flash_settings_are_read_and_cleared() {
        let s = Settings::parse(
            "flash_avrdude=C:\\Program Files\\avrdude\\avrdude.exe\nflash_verify=0\nflash_sck=10\n",
        );
        assert_eq!(s.flash_avrdude.as_deref(), Some("C:\\Program Files\\avrdude\\avrdude.exe"));
        assert!(!s.flash_verify);
        assert_eq!(s.flash_sck.as_deref(), Some("10"));
        // Пустые значения очищают параметр (скорость по умолчанию / автопоиск).
        let empty = Settings::parse("flash_avrdude=\nflash_sck=\nflash_verify=1\n");
        assert_eq!(empty.flash_avrdude, None);
        assert_eq!(empty.flash_sck, None);
        assert!(empty.flash_verify);
    }
}
