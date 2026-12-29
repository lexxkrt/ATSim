//! Встраивание значка и сведений о версии в atsim.exe (только Windows, при наличии rc.exe).
//! Если rc.exe не найден, сборка продолжается без ресурсов.
//!
//! Версия приложения: старшие цифры (major.minor) берутся из `Cargo.toml` и не меняются,
//! третья цифра — номер сборки: переменная окружения `ATSIM_BUILD_NUMBER` (в CI —
//! номер запуска workflow). Без неё используется версия из `Cargo.toml`.
//! Итоговая строка версии передаётся в код через `cargo:rustc-env=ATSIM_VERSION`.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Вычислить версию приложения `major.minor.<номер сборки>`.
fn app_version() -> String {
    let major = std::env::var("CARGO_PKG_VERSION_MAJOR").unwrap_or_else(|_| "0".into());
    let minor = std::env::var("CARGO_PKG_VERSION_MINOR").unwrap_or_else(|_| "1".into());
    let patch = std::env::var("CARGO_PKG_VERSION_PATCH").unwrap_or_else(|_| "0".into());
    let build = std::env::var("ATSIM_BUILD_NUMBER")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()));
    match build {
        Some(b) => format!("{}.{}.{}", major, minor, b),
        None => format!("{}.{}.{}", major, minor, patch),
    }
}

/// Четыре числовых компонента версии для FILEVERSION/PRODUCTVERSION.
fn version_quad(version: &str) -> (u32, u32, u32, u32) {
    let mut it = version.split('.').map(|p| p.parse::<u32>().unwrap_or(0));
    (
        it.next().unwrap_or(0),
        it.next().unwrap_or(0),
        it.next().unwrap_or(0),
        it.next().unwrap_or(0),
    )
}

fn find_rc() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("RC_EXE") {
        let pb = PathBuf::from(p);
        if pb.exists() {
            return Some(pb);
        }
    }
    // Windows Kits 10: C:\Program Files (x86)\Windows Kits\10\bin\<версия>\x64\rc.exe
    let kits = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if let Ok(rd) = std::fs::read_dir(kits) {
        let mut versions: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
        versions.sort();
        versions.reverse();
        for v in versions {
            for arch in ["x64", "x86", "arm64"] {
                let cand = v.join(arch).join("rc.exe");
                if cand.exists() {
                    return Some(cand);
                }
            }
        }
    }
    // PATH
    if let Ok(out) = Command::new("where").arg("rc.exe").output() {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout);
            if let Some(line) = s.lines().next() {
                let pb = PathBuf::from(line.trim());
                if pb.exists() {
                    return Some(pb);
                }
            }
        }
    }
    None
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-changed=assets/atsim.ico");
    println!("cargo:rerun-if-env-changed=ATSIM_BUILD_NUMBER");
    println!("cargo:rerun-if-env-changed=RC_EXE");
    let version = app_version();
    println!("cargo:rustc-env=ATSIM_VERSION={}", version);
    if !std::env::var("CARGO_CFG_TARGET_OS").map_or(false, |v| v == "windows") {
        return;
    }
    let (v0, v1, v2, v3) = version_quad(&version);
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let icon = manifest.join("assets").join("atsim.ico");
    if !icon.exists() {
        println!("cargo:warning=assets/atsim.ico не найден — значок не встраивается");
        return;
    }
    let Some(rc) = find_rc() else {
        println!("cargo:warning=rc.exe не найден — значок и версия не встраиваются в atsim.exe");
        return;
    };
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let icon_esc = icon.to_string_lossy().replace('\\', "\\\\");
    let rc_text = format!(
        r#"1 ICON "{icon}"
1 VERSIONINFO
FILEVERSION {v0},{v1},{v2},{v3}
PRODUCTVERSION {v0},{v1},{v2},{v3}
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS 0x40004L
FILETYPE 0x1L
FILESUBTYPE 0x0L
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "041904b0"
    BEGIN
      VALUE "CompanyName", "ATSim"
      VALUE "FileDescription", "ATSim — отладчик и симулятор схем для AVR (ATtiny13 / ATmega8)"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "atsim"
      VALUE "LegalCopyright", "MIT License"
      VALUE "OriginalFilename", "atsim.exe"
      VALUE "ProductName", "ATSim"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x419, 1200
  END
END
"#,
        icon = icon_esc,
        v0 = v0,
        v1 = v1,
        v2 = v2,
        v3 = v3,
        version = version
    );
    // rc.exe надёжно понимает Unicode-файлы .rc в кодировке UTF-16LE с BOM.
    let mut bytes: Vec<u8> = vec![0xFF, 0xFE];
    for unit in rc_text.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    let rc_path = out_dir.join("atsim_res.rc");
    let res_path = out_dir.join("atsim_res.res");
    if std::fs::write(&rc_path, &bytes).is_err() {
        return;
    }
    let status = Command::new(&rc)
        .arg("/nologo")
        .arg("/fo")
        .arg(&res_path)
        .arg(&rc_path)
        .status();
    match status {
        Ok(s) if s.success() => {
            // .res передаётся линковщику (lld-link) как входной файл
            println!("cargo:rustc-link-arg-bins={}", res_path.display());
        }
        Ok(s) => println!("cargo:warning=rc.exe завершился с кодом {} — ресурсы не встроены", s),
        Err(e) => println!("cargo:warning=не удалось запустить rc.exe: {} — ресурсы не встроены", e),
    }
}
