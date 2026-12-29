//! Автоматическое обновление ATSim через публичные релизы GitHub.
//!
//! - `check_for_update()` запрашивает последний релиз (`/releases/latest`) и сравнивает
//!   его версию с версией приложения (`VERSION`). Если GitHub API недоступен (например,
//!   исчерпан лимит анонимных запросов), используется резервная проверка по публичному
//!   редиректу `github.com/<репозиторий>/releases/latest`.
//! - `download_update()` скачивает установщик `ATSim-*-setup.exe` во временный каталог
//!   `%LOCALAPPDATA%\ATSim\updates`, проверяет контрольную сумму SHA-256 (из поля `digest`
//!   релиза или из файла `*.sha256`) и сообщает о ходе загрузки.
//! - `launch_installer()` запускает тихую установку Inno Setup после выхода приложения
//!   и перезапускает ATSim.
//!
//! HTTP(S) выполняется через системный WinHTTP (без дополнительных зависимостей),
//! SHA-256 реализован здесь же и покрыт тестами.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// Текущая версия ATSim. Старшие цифры (major.minor) задаются в `Cargo.toml`,
/// третья цифра — номер сборки (`ATSIM_BUILD_NUMBER`, в CI — номер запуска workflow).
pub const VERSION: &str = env!("ATSIM_VERSION");

/// Репозиторий проекта на GitHub (владелец/имя).
pub const REPO: &str = "lexxkrt/ATSim";
/// Страница релизов проекта.
pub const RELEASES_URL: &str = "https://github.com/lexxkrt/ATSim/releases";
/// API последнего опубликованного релиза.
pub const API_LATEST: &str = "https://api.github.com/repos/lexxkrt/ATSim/releases/latest";
/// Публичная страница последнего релиза: отвечает редиректом на `/releases/tag/<тег>`
/// и не подпадает под ограничение частоты запросов GitHub API.
pub const WEB_LATEST: &str = "https://github.com/lexxkrt/ATSim/releases/latest";

/// Сообщение об отмене загрузки пользователем.
pub const CANCELLED: &str = "Загрузка отменена";

/// Информация о доступном обновлении из GitHub Releases.
#[derive(Clone, Debug, PartialEq)]
pub struct UpdateInfo {
    /// Нормализованная версия без префикса `v`: `0.1.12`.
    pub version: String,
    /// Тег релиза: `v0.1.12`.
    pub tag: String,
    /// Название релиза.
    pub title: String,
    /// Описание изменений (Markdown из релиза).
    pub notes: String,
    /// Ссылка на страницу релиза.
    pub page_url: String,
    /// Имя файла установщика: `ATSim-0.1.12-setup.exe`.
    pub asset_name: String,
    /// Прямая ссылка на скачивание установщика.
    pub asset_url: String,
    /// Размер установщика в байтах (0, если неизвестен).
    pub asset_size: u64,
    /// Ожидаемая контрольная сумма SHA-256 (hex), если есть в релизе.
    pub sha256: Option<String>,
    /// Ссылка на файл `*.sha256`, если хеш не указан в поле `digest`.
    pub sha256_url: Option<String>,
}

// ---------------------------------------------------------------------------
// Версии
// ---------------------------------------------------------------------------

/// Разобрать версию вида `0.1.12` или `v0.1.12` в тройку чисел.
pub fn parse_version(s: &str) -> Option<(u64, u64, u64)> {
    let s = s.trim();
    let s = s.strip_prefix('v').or_else(|| s.strip_prefix('V')).unwrap_or(s);
    // Отбрасываем возможный суффикс предрелиза/метаданных (-beta, +build).
    let core = s.split(['-', '+']).next().unwrap_or(s);
    let mut it = core.split('.');
    let a = it.next()?.parse::<u64>().ok()?;
    let b = it.next()?.parse::<u64>().ok()?;
    let c = it.next()?.parse::<u64>().ok()?;
    if it.next().is_some() {
        return None;
    }
    Some((a, b, c))
}

/// Нормализовать тег версии: `v0.1.12` → `0.1.12`.
pub fn normalize_version(s: &str) -> Option<String> {
    parse_version(s).map(|(a, b, c)| format!("{}.{}.{}", a, b, c))
}

/// `latest` новее, чем `current` (сравнение по трём числам).
pub fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

// ---------------------------------------------------------------------------
// Разбор ответа GitHub API
// ---------------------------------------------------------------------------

fn non_empty(s: Option<&str>) -> Option<String> {
    s.map(|x| x.trim().to_string()).filter(|x| !x.is_empty())
}

/// Разобрать JSON последнего релиза GitHub и выбрать установщик `ATSim-*-setup.exe`.
pub fn parse_latest_release(json: &str) -> Result<UpdateInfo, String> {
    let v: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("Некорректный ответ GitHub: {}", e))?;
    if v.get("draft").and_then(|x| x.as_bool()).unwrap_or(false) {
        return Err("Релиз ещё не опубликован".into());
    }
    if v.get("prerelease").and_then(|x| x.as_bool()).unwrap_or(false) {
        return Err("Последний релиз помечен как предварительный".into());
    }
    let tag = v
        .get("tag_name")
        .and_then(|x| x.as_str())
        .ok_or_else(|| "В ответе GitHub нет номера версии релиза".to_string())?;
    let version = normalize_version(tag)
        .ok_or_else(|| format!("Непонятный формат версии релиза: {}", tag))?;
    let title = non_empty(v.get("name").and_then(|x| x.as_str())).unwrap_or_else(|| tag.to_string());
    let notes = v.get("body").and_then(|x| x.as_str()).unwrap_or("").to_string();
    let page_url = non_empty(v.get("html_url").and_then(|x| x.as_str()))
        .unwrap_or_else(|| format!("{}/tag/{}", RELEASES_URL, tag));
    let assets = v
        .get("assets")
        .and_then(|x| x.as_array())
        .cloned()
        .unwrap_or_default();
    let asset_name_of = |a: &serde_json::Value| -> String {
        a.get("name").and_then(|x| x.as_str()).unwrap_or("").to_string()
    };
    let setup = assets
        .iter()
        .find(|a| {
            let n = asset_name_of(a);
            n.starts_with("ATSim-") && n.ends_with("-setup.exe")
        })
        .ok_or_else(|| "В релизе нет установщика ATSim-*-setup.exe".to_string())?;
    let asset_name = asset_name_of(setup);
    let asset_url = non_empty(setup.get("browser_download_url").and_then(|x| x.as_str()))
        .ok_or_else(|| "В релизе нет ссылки на установщик".to_string())?;
    let asset_size = setup.get("size").and_then(|x| x.as_u64()).unwrap_or(0);
    // GitHub отдаёт для ассетов поле digest вида "sha256:<hex>".
    let sha256 = setup
        .get("digest")
        .and_then(|x| x.as_str())
        .and_then(|d| d.strip_prefix("sha256:"))
        .map(|h| h.trim().to_ascii_lowercase())
        .filter(|h| is_sha256_hex(h));
    let sha_asset_name = format!("{}.sha256", asset_name);
    let sha256_url = assets
        .iter()
        .find(|a| asset_name_of(a) == sha_asset_name)
        .and_then(|a| a.get("browser_download_url").and_then(|x| x.as_str()))
        .map(|s| s.to_string());
    Ok(UpdateInfo {
        version,
        tag: tag.trim().to_string(),
        title,
        notes,
        page_url,
        asset_name,
        asset_url,
        asset_size,
        sha256,
        sha256_url,
    })
}

fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Извлечь SHA-256 из текста файла контрольной суммы (`<hex>  <имя файла>`).
pub fn parse_sha256_file(text: &str) -> Option<String> {
    for line in text.lines() {
        if let Some(tok) = line.split_whitespace().next() {
            let t = tok.trim().to_ascii_lowercase();
            if is_sha256_hex(&t) {
                return Some(t);
            }
        }
    }
    None
}

/// Упростить Markdown описания релиза для показа в диалоге обновления: убрать
/// выделение (`**`, обратные кавычки), заголовки и маркеры списка Markdown
/// заменить на «•», пустые строки схлопнуть.
pub fn clean_notes(md: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut in_code = false;
    for raw in md.lines() {
        let line = raw.trim_end();
        let t = line.trim_start();
        if t.starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if in_code {
            out.push(line.to_string());
            continue;
        }
        let mut s = t.trim_start_matches('#').trim_start().to_string();
        if s.starts_with("- ") || s.starts_with("* ") {
            s = format!("• {}", &s[2..]);
        }
        let s = s.replace("**", "").replace('`', "");
        if s.trim().is_empty() {
            if !out.last().map(|l: &String| l.trim().is_empty()).unwrap_or(true) {
                out.push(String::new());
            }
        } else {
            out.push(s);
        }
    }
    while out.last().map(|l| l.trim().is_empty()).unwrap_or(false) {
        out.pop();
    }
    out.join("\n")
}

/// Допустимые символы тега релиза (он попадает в адреса загрузки).
fn is_safe_tag(tag: &str) -> bool {
    !tag.is_empty()
        && tag
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

/// Извлечь тег релиза из адреса страницы релиза:
/// `https://github.com/lexxkrt/ATSim/releases/tag/v0.1.12` → `v0.1.12`.
pub fn tag_from_release_url(url: &str) -> Option<String> {
    let rest = url.split("/releases/tag/").nth(1)?;
    let tag = rest.split(['?', '#', '/']).next().unwrap_or("");
    if !is_safe_tag(tag) || parse_version(tag).is_none() {
        return None;
    }
    Some(tag.to_string())
}

/// Собрать информацию об обновлении по тегу последнего релиза, не обращаясь к API.
///
/// Имена файлов в релизах ATSim предсказуемы (`ATSim-<версия>-setup.exe` и
/// `ATSim-<версия>-setup.exe.sha256`), поэтому для резервной проверки достаточно
/// тега: контрольная сумма будет взята из файла `*.sha256` при загрузке.
pub fn info_from_tag(tag: &str) -> Result<UpdateInfo, String> {
    let tag = tag.trim();
    let version = normalize_version(tag)
        .filter(|_| is_safe_tag(tag))
        .ok_or_else(|| format!("Непонятный формат версии релиза: {}", tag))?;
    let asset_name = format!("ATSim-{}-setup.exe", version);
    let asset_url = format!(
        "https://github.com/{}/releases/download/{}/{}",
        REPO, tag, asset_name
    );
    Ok(UpdateInfo {
        version: version.clone(),
        tag: tag.to_string(),
        title: format!("ATSim {}", version),
        notes: String::new(),
        page_url: format!("{}/tag/{}", RELEASES_URL, tag),
        asset_name,
        asset_url: asset_url.clone(),
        asset_size: 0,
        sha256: None,
        sha256_url: Some(format!("{}.sha256", asset_url)),
    })
}

// ---------------------------------------------------------------------------
// Загрузка по HTTPS (WinHTTP)
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod http {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};
    use std::sync::atomic::{AtomicBool, Ordering};

    type Handle = *mut c_void;

    const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
    const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
    const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
    const WINHTTP_QUERY_LOCATION: u32 = 33;
    const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;
    const WINHTTP_OPTION_REDIRECT_POLICY: u32 = 88;
    const WINHTTP_OPTION_REDIRECT_POLICY_NEVER: u32 = 0;
    const WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS: u32 = 2;

    #[link(name = "winhttp")]
    extern "system" {
        fn WinHttpOpen(
            agent: *const u16,
            access_type: u32,
            proxy: *const u16,
            bypass: *const u16,
            flags: u32,
        ) -> Handle;
        fn WinHttpConnect(session: Handle, server: *const u16, port: u16, reserved: u32) -> Handle;
        fn WinHttpOpenRequest(
            connect: Handle,
            verb: *const u16,
            object: *const u16,
            version: *const u16,
            referrer: *const u16,
            accept_types: *const *const u16,
            flags: u32,
        ) -> Handle;
        fn WinHttpSendRequest(
            request: Handle,
            headers: *const u16,
            headers_len: u32,
            optional: *mut c_void,
            optional_len: u32,
            total_len: u32,
            context: usize,
        ) -> i32;
        fn WinHttpReceiveResponse(request: Handle, reserved: *mut c_void) -> i32;
        fn WinHttpQueryHeaders(
            request: Handle,
            info_level: u32,
            name: *const u16,
            buffer: *mut c_void,
            buffer_len: *mut u32,
            index: *mut u32,
        ) -> i32;
        fn WinHttpQueryDataAvailable(request: Handle, available: *mut u32) -> i32;
        fn WinHttpReadData(request: Handle, buffer: *mut c_void, to_read: u32, read: *mut u32) -> i32;
        fn WinHttpSetOption(handle: Handle, option: u32, buffer: *const c_void, len: u32) -> i32;
        fn WinHttpSetTimeouts(session: Handle, resolve: i32, connect: i32, send: i32, receive: i32) -> i32;
        fn WinHttpCloseHandle(handle: Handle) -> i32;
    }

    fn wide(s: &str) -> Vec<u16> {
        std::ffi::OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
    }

    struct HandleGuard(Handle);
    impl Drop for HandleGuard {
        fn drop(&mut self) {
            unsafe {
                WinHttpCloseHandle(self.0);
            }
        }
    }

    fn wrap(h: Handle, what: &str) -> Result<HandleGuard, String> {
        if h.is_null() {
            Err(format!("{}: {}", what, std::io::Error::last_os_error()))
        } else {
            Ok(HandleGuard(h))
        }
    }

    /// Разобранный HTTPS-адрес.
    pub struct Url {
        pub host: String,
        pub port: u16,
        pub path: String,
    }

    pub fn split_url(url: &str) -> Result<Url, String> {
        let rest = url
            .strip_prefix("https://")
            .ok_or_else(|| format!("Неподдерживаемый адрес: {}", url))?;
        let (hostport, path) = match rest.find('/') {
            Some(i) => (&rest[..i], &rest[i..]),
            None => (rest, "/"),
        };
        let (host, port) = match hostport.rsplit_once(':') {
            Some((h, p)) => (
                h.to_string(),
                p.parse::<u16>().map_err(|_| "Некорректный порт в адресе".to_string())?,
            ),
            None => (hostport.to_string(), 443u16),
        };
        if host.is_empty() {
            return Err("Пустой адрес сервера".into());
        }
        Ok(Url {
            host,
            port,
            path: path.to_string(),
        })
    }

    fn status_error(status: u32) -> String {
        match status {
            403 => "GitHub отклонил запрос (HTTP 403): возможно, превышен лимит запросов — попробуйте позже".into(),
            404 => "Релиз не найден на GitHub (HTTP 404)".into(),
            429 => "GitHub временно ограничил частоту запросов (HTTP 429) — попробуйте позже".into(),
            s => format!("Сервер вернул ошибку HTTP {}", s),
        }
    }

    /// Понятное описание ошибки HTTP: для 403/404/429 без тела ответа, для остальных
    /// статусов — с началом тела (оно может содержать причину).
    fn format_http_error(status: u32, body: &[u8]) -> String {
        if matches!(status, 403 | 404 | 429) {
            return status_error(status);
        }
        let text = String::from_utf8_lossy(body);
        let short: String = text.trim().chars().take(200).collect();
        if short.is_empty() {
            status_error(status)
        } else {
            format!("{} ({})", status_error(status), short)
        }
    }

    /// Прочитать строковый заголовок ответа (например, `Location`).
    fn query_string_header(request: Handle, info_level: u32) -> Option<String> {
        let mut buf = vec![0u16; 2048];
        let mut len = (buf.len() * 2) as u32;
        let ok = unsafe {
            WinHttpQueryHeaders(
                request,
                info_level,
                null(),
                buf.as_mut_ptr() as *mut c_void,
                &mut len,
                null_mut(),
            )
        };
        if ok == 0 || len < 2 {
            return None;
        }
        let chars = ((len as usize) / 2).min(buf.len());
        let s = String::from_utf16_lossy(&buf[..chars]);
        let s = s.trim_end_matches('\0').trim();
        if s.is_empty() {
            None
        } else {
            Some(s.to_string())
        }
    }

    /// Ответ HTTP-запроса: статус, заголовок `Location` (если редиректы не выполнялись)
    /// и тело (для успешного ответа — целиком).
    struct RawResponse {
        status: u32,
        location: Option<String>,
        body: Vec<u8>,
    }

    /// Выполнить GET-запрос. Тело успешного ответа возвращается целиком; куски тела
    /// по мере поступления передаются в `on_chunk` (если он вернёт ошибку, загрузка прервётся).
    /// При `follow_redirects == false` редирект не выполняется, а его адрес возвращается
    /// в поле `location`.
    fn request(
        url: &str,
        follow_redirects: bool,
        mut on_chunk: impl FnMut(&[u8]) -> Result<(), String>,
        cancel: &AtomicBool,
    ) -> Result<RawResponse, String> {
        let u = split_url(url)?;
        unsafe {
            let session = wrap(
                WinHttpOpen(
                    wide("ATSim-Updater/1.0").as_ptr(),
                    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                    null(),
                    null(),
                    0,
                ),
                "WinHttpOpen",
            )?;
            // Разрешение имени 8 с, соединение 10 с, отправка 10 с, приём 20 с.
            let _ = WinHttpSetTimeouts(session.0, 8000, 10000, 10000, 20000);
            let connect = wrap(
                WinHttpConnect(session.0, wide(&u.host).as_ptr(), u.port, 0),
                "WinHttpConnect",
            )?;
            let request = wrap(
                WinHttpOpenRequest(
                    connect.0,
                    wide("GET").as_ptr(),
                    wide(&u.path).as_ptr(),
                    null(),
                    null(),
                    null(),
                    WINHTTP_FLAG_SECURE,
                ),
                "WinHttpOpenRequest",
            )?;
            // Следовать перенаправлениям (GitHub отдаёт ассеты через редирект на CDN)
            // или, наоборот, прочитать адрес редиректа, не переходя по нему.
            let policy: u32 = if follow_redirects {
                WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS
            } else {
                WINHTTP_OPTION_REDIRECT_POLICY_NEVER
            };
            let _ = WinHttpSetOption(
                request.0,
                WINHTTP_OPTION_REDIRECT_POLICY,
                &policy as *const u32 as *const c_void,
                std::mem::size_of::<u32>() as u32,
            );
            let headers = wide("Accept: application/vnd.github+json\r\nUser-Agent: ATSim-Updater\r\n");
            let ok = WinHttpSendRequest(
                request.0,
                headers.as_ptr(),
                0xFFFF_FFFF, // длина -1: строка заголовков завершается нулём
                null_mut(),
                0,
                0,
                0,
            );
            if ok == 0 {
                return Err(format!(
                    "Не удалось отправить запрос: {}",
                    std::io::Error::last_os_error()
                ));
            }
            if WinHttpReceiveResponse(request.0, null_mut()) == 0 {
                return Err(format!(
                    "Нет ответа от сервера: {}",
                    std::io::Error::last_os_error()
                ));
            }
            let mut status: u32 = 0;
            let mut len: u32 = std::mem::size_of::<u32>() as u32;
            if WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                null(),
                &mut status as *mut u32 as *mut c_void,
                &mut len,
                null_mut(),
            ) == 0
            {
                return Err(format!(
                    "Не удалось прочитать статус ответа: {}",
                    std::io::Error::last_os_error()
                ));
            }
            let location = if follow_redirects {
                None
            } else {
                query_string_header(request.0, WINHTTP_QUERY_LOCATION)
            };
            let ok_status = status == 200;
            let mut body: Vec<u8> = Vec::new();
            let mut buf = vec![0u8; 64 * 1024];
            loop {
                if cancel.load(Ordering::Relaxed) {
                    return Err(super::CANCELLED.to_string());
                }
                let mut avail: u32 = 0;
                if WinHttpQueryDataAvailable(request.0, &mut avail) == 0 {
                    return Err(format!(
                        "Обрыв соединения: {}",
                        std::io::Error::last_os_error()
                    ));
                }
                if avail == 0 {
                    break;
                }
                let want = avail.min(buf.len() as u32);
                let mut got: u32 = 0;
                if WinHttpReadData(
                    request.0,
                    buf.as_mut_ptr() as *mut c_void,
                    want,
                    &mut got,
                ) == 0
                {
                    return Err(format!(
                        "Ошибка чтения данных: {}",
                        std::io::Error::last_os_error()
                    ));
                }
                if got == 0 {
                    break;
                }
                let chunk = &buf[..got as usize];
                if ok_status {
                    on_chunk(chunk)?;
                    body.extend_from_slice(chunk);
                } else if body.len() < 4096 {
                    // Тело ответа-ошибки не сохраняем целиком — только для диагностики.
                    let take = (4096 - body.len()).min(chunk.len());
                    body.extend_from_slice(&chunk[..take]);
                }
            }
            Ok(RawResponse {
                status,
                location,
                body,
            })
        }
    }

    /// Обычный GET-запрос: тело ответа HTTP 200, иначе — понятная ошибка.
    pub fn get(
        url: &str,
        on_chunk: impl FnMut(&[u8]) -> Result<(), String>,
        cancel: &AtomicBool,
    ) -> Result<Vec<u8>, String> {
        let resp = request(url, true, on_chunk, cancel)?;
        if resp.status == 200 {
            Ok(resp.body)
        } else {
            Err(format_http_error(resp.status, &resp.body))
        }
    }

    /// GET-запрос без перехода по редиректу: адрес из заголовка `Location` для ответов
    /// 301/302/303/307/308 (`Ok(None)` — редиректа нет, ответ 200).
    pub fn redirect_location(url: &str) -> Result<Option<String>, String> {
        let resp = request(url, false, |_| Ok(()), &AtomicBool::new(false))?;
        if matches!(resp.status, 301 | 302 | 303 | 307 | 308) {
            Ok(resp.location)
        } else if resp.status == 200 {
            Ok(None)
        } else {
            Err(format_http_error(resp.status, &resp.body))
        }
    }
}

/// Небольшой GET-запрос без прогресса (JSON релиза, файл контрольной суммы).
#[cfg(windows)]
pub fn http_get(url: &str) -> Result<Vec<u8>, String> {
    http::get(url, |_| Ok(()), &AtomicBool::new(false))
}

#[cfg(not(windows))]
pub fn http_get(_url: &str) -> Result<Vec<u8>, String> {
    Err("Автоматическое обновление поддерживается только в Windows".into())
}

/// Резервная проверка обновлений без GitHub API: публичный адрес `/releases/latest`
/// отвечает редиректом на страницу последнего релиза, из адреса которой берётся тег.
#[cfg(windows)]
pub fn check_via_redirect() -> Result<Option<UpdateInfo>, String> {
    let location = http::redirect_location(WEB_LATEST)?
        .ok_or_else(|| "Не удалось определить последнюю версию релиза на GitHub".to_string())?;
    let tag = tag_from_release_url(&location)
        .ok_or_else(|| format!("Не удалось распознать версию релиза в адресе {}", location))?;
    let info = info_from_tag(&tag)?;
    if is_newer(&info.version, VERSION) {
        Ok(Some(info))
    } else {
        Ok(None)
    }
}

#[cfg(not(windows))]
pub fn check_via_redirect() -> Result<Option<UpdateInfo>, String> {
    Err("Автоматическое обновление поддерживается только в Windows".into())
}

/// Проверить наличие новой версии на GitHub. `Ok(None)` — установлена последняя версия.
///
/// Сначала используется GitHub API (`/releases/latest`): он отдаёт описание изменений,
/// размер и контрольную сумму установщика. Анонимный доступ к API ограничен 60 запросами
/// в час на IP-адрес, поэтому при любой ошибке API (например, HTTP 403) выполняется
/// резервная проверка через публичный редирект `/releases/latest`.
#[cfg(windows)]
pub fn check_for_update() -> Result<Option<UpdateInfo>, String> {
    let api_err = match http_get(API_LATEST) {
        Ok(body) => {
            let text = String::from_utf8_lossy(&body);
            match parse_latest_release(&text) {
                Ok(info) => {
                    return Ok(if is_newer(&info.version, VERSION) {
                        Some(info)
                    } else {
                        None
                    });
                }
                Err(e) => e,
            }
        }
        Err(e) => e,
    };
    let rate_limited = api_err.contains("403") || api_err.contains("429");
    match check_via_redirect() {
        Ok(res) => Ok(res),
        Err(fallback_err) => {
            if rate_limited {
                // GitHub может кратковременно ограничивать запросы с общего IP-адреса:
                // делаем короткую паузу и повторяем резервную проверку ещё раз.
                std::thread::sleep(std::time::Duration::from_millis(700));
                check_via_redirect().map_err(|_| fallback_err)
            } else {
                // Ошибка API не связана с лимитом (например, некорректный ответ) —
                // сообщаем именно её.
                Err(api_err)
            }
        }
    }
}

#[cfg(not(windows))]
pub fn check_for_update() -> Result<Option<UpdateInfo>, String> {
    Err("Автоматическое обновление поддерживается только в Windows".into())
}

// ---------------------------------------------------------------------------
// SHA-256
// ---------------------------------------------------------------------------

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

/// SHA-256 от массива байт в виде 64 hex-символов (нижний регистр).
pub fn sha256_hex(data: &[u8]) -> String {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    // Дополнение сообщения: 0x80, нули, 64-битная длина в битах.
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for block in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    let mut out = String::with_capacity(64);
    for word in h {
        out.push_str(&format!("{:08x}", word));
    }
    out
}

/// SHA-256 файла (hex, нижний регистр).
pub fn sha256_file(path: &Path) -> Result<String, String> {
    let data = std::fs::read(path)
        .map_err(|e| format!("Не удалось прочитать файл {}: {}", path.display(), e))?;
    Ok(sha256_hex(&data))
}

// ---------------------------------------------------------------------------
// Загрузка и установка обновления
// ---------------------------------------------------------------------------

/// Каталог для скачанных обновлений: `%LOCALAPPDATA%\ATSim\updates`.
pub fn updates_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("ATSim").join("updates")
}

fn expected_sha256(info: &UpdateInfo) -> Result<Option<String>, String> {
    if let Some(h) = &info.sha256 {
        let h = h.trim().to_ascii_lowercase();
        if is_sha256_hex(&h) {
            return Ok(Some(h));
        }
    }
    if let Some(url) = &info.sha256_url {
        let body = http_get(url)?;
        let text = String::from_utf8_lossy(&body);
        if let Some(h) = parse_sha256_file(&text) {
            return Ok(Some(h));
        }
        return Err("Файл контрольной суммы имеет неверный формат".into());
    }
    Ok(None)
}

/// Скачать установщик обновления, проверить SHA-256 и вернуть путь к готовому файлу.
/// `progress(скачано, всего)` вызывается по мере загрузки; `cancel` прерывает загрузку.
#[cfg(windows)]
pub fn download_update(
    info: &UpdateInfo,
    cancel: &AtomicBool,
    mut progress: impl FnMut(u64, u64),
) -> Result<PathBuf, String> {
    let dir = updates_dir();
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Не удалось создать каталог {}: {}", dir.display(), e))?;
    let dest = dir.join(&info.asset_name);
    let expected = expected_sha256(info)?;
    // Уже скачанный ранее файл с верной контрольной суммой не качаем заново.
    if dest.exists() {
        if let Some(exp) = &expected {
            if sha256_file(&dest).ok().as_deref() == Some(exp.as_str()) {
                let size = std::fs::metadata(&dest).map(|m| m.len()).unwrap_or(info.asset_size);
                progress(size, size);
                return Ok(dest);
            }
        }
        let _ = std::fs::remove_file(&dest);
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(CANCELLED.to_string());
    }
    let part = dir.join(format!("{}.part", info.asset_name));
    {
        let mut file = std::fs::File::create(&part)
            .map_err(|e| format!("Не удалось создать файл {}: {}", part.display(), e))?;
        let total_hint = info.asset_size;
        let mut done: u64 = 0;
        let mut last_report: u64 = 0;
        let res = http::get(
            &info.asset_url,
            |chunk| {
                use std::io::Write;
                file.write_all(chunk)
                    .map_err(|e| format!("Ошибка записи файла: {}", e))?;
                done += chunk.len() as u64;
                if done - last_report >= 64 * 1024 {
                    last_report = done;
                    // Если размер установщика неизвестен (резервная проверка без API),
                    // сообщаем total = 0 — интерфейс покажет индикатор без процентов.
                    let total = if total_hint > 0 { total_hint.max(done) } else { 0 };
                    progress(done, total);
                }
                Ok(())
            },
            cancel,
        );
        if let Err(e) = res {
            drop(file);
            let _ = std::fs::remove_file(&part);
            return Err(if e == CANCELLED { CANCELLED.to_string() } else { e });
        }
        progress(done, if total_hint > 0 { done.max(total_hint) } else { 0 });
    }
    if let Some(exp) = &expected {
        let actual = sha256_file(&part)?;
        if &actual != exp {
            let _ = std::fs::remove_file(&part);
            return Err(format!(
                "Контрольная сумма загруженного файла не совпадает (ожидалось {}…, получено {}…). Загрузка отменена.",
                &exp[..12],
                &actual[..12.min(actual.len())]
            ));
        }
    }
    if dest.exists() {
        let _ = std::fs::remove_file(&dest);
    }
    std::fs::rename(&part, &dest)
        .map_err(|e| format!("Не удалось сохранить установщик {}: {}", dest.display(), e))?;
    Ok(dest)
}

#[cfg(not(windows))]
pub fn download_update(
    _info: &UpdateInfo,
    _cancel: &AtomicBool,
    _progress: impl FnMut(u64, u64),
) -> Result<PathBuf, String> {
    Err("Автоматическое обновление поддерживается только в Windows".into())
}

/// Открыть ссылку в браузере по умолчанию (ShellExecuteW). Возвращает true при успехе.
#[cfg(windows)]
pub fn open_in_browser(url: &str) -> bool {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            hwnd: *mut std::ffi::c_void,
            operation: *const u16,
            file: *const u16,
            parameters: *const u16,
            directory: *const u16,
            show_cmd: i32,
        ) -> *mut std::ffi::c_void;
    }
    let wide = |s: &str| -> Vec<u16> {
        std::ffi::OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    };
    let verb = wide("open");
    let file = wide(url);
    let r = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1, // SW_SHOWNORMAL
        )
    };
    (r as usize) > 32
}

#[cfg(not(windows))]
pub fn open_in_browser(_url: &str) -> bool {
    false
}

/// Установлен ли ATSim установщиком Inno Setup (рядом с exe есть unins000.exe).
pub fn is_installed(exe: &Path) -> bool {
    exe.parent()
        .map(|d| d.join("unins000.exe").exists())
        .unwrap_or(false)
}

/// Текст командного файла для тихой установки обновления и перезапуска ATSim.
///
/// Файл содержит только ASCII-символы: путь к установщику, каталог установки и путь
/// к exe передаются через переменные окружения (`ATSIM_UPDATE_SETUP`, `ATSIM_UPDATE_DIR`,
/// `ATSIM_UPDATE_EXE`), поэтому кириллица в путях не ломает cmd.exe.
pub fn make_install_script(dir_override: Option<&Path>) -> String {
    let mut s = String::new();
    s.push_str("@echo off\r\n");
    s.push_str("rem ATSim: silent update after the application exits, then restart.\r\n");
    // Даём приложению время закрыться и освободить atsim.exe.
    s.push_str("ping -n 3 127.0.0.1 >nul\r\n");
    if dir_override.is_some() {
        s.push_str("\"%ATSIM_UPDATE_SETUP%\" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS /DIR=\"%ATSIM_UPDATE_DIR%\" /LOG=\"%~dp0install-update.log\"\r\n");
    } else {
        s.push_str("\"%ATSIM_UPDATE_SETUP%\" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS /LOG=\"%~dp0install-update.log\"\r\n");
    }
    s.push_str("start \"\" \"%ATSIM_UPDATE_EXE%\"\r\n");
    s.push_str("(goto) 2>nul & del \"%~f0\"\r\n");
    s
}

/// Запустить тихую установку обновления в фоне и перезапуск ATSim после неё.
/// Приложение должно сразу после вызова закрыться (окно закроется, файл atsim.exe освободится).
///
/// `dir_override` задаётся для переносной версии (exe вне установленного каталога),
/// чтобы установщик обновил файлы на месте; для установленной версии — `None`.
pub fn launch_installer(
    installer: &Path,
    exe: &Path,
    dir_override: Option<&Path>,
) -> Result<PathBuf, String> {
    if !installer.exists() {
        return Err(format!("Установщик не найден: {}", installer.display()));
    }
    let dir = updates_dir();
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Не удалось создать каталог {}: {}", dir.display(), e))?;
    let script = dir.join("install-update.cmd");
    std::fs::write(&script, make_install_script(dir_override).as_bytes())
        .map_err(|e| format!("Не удалось записать скрипт обновления: {}", e))?;
    let mut cmd = std::process::Command::new("cmd");
    cmd.arg("/C")
        .arg(&script)
        .env("ATSIM_UPDATE_SETUP", installer)
        .env("ATSIM_UPDATE_EXE", exe)
        .env(
            "ATSIM_UPDATE_DIR",
            dir_override.map(|p| p.as_os_str()).unwrap_or_default(),
        )
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.spawn()
        .map_err(|e| format!("Не удалось запустить установщик: {}", e))?;
    Ok(script)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_parsing_and_comparison() {
        assert_eq!(parse_version("0.1.12"), Some((0, 1, 12)));
        assert_eq!(parse_version("v0.1.2"), Some((0, 1, 2)));
        assert_eq!(normalize_version("V0.1.12"), Some("0.1.12".into()));
        assert_eq!(parse_version("0.1"), None);
        assert_eq!(parse_version("abc"), None);
        assert!(is_newer("0.1.10", "0.1.9"));
        assert!(!is_newer("0.1.9", "0.1.10"));
        assert!(!is_newer("0.1.12", "0.1.12"));
        assert!(!is_newer("1.0.0", "2.0.0"));
        assert!(is_newer("0.2.0", "0.1.99"));
    }

    #[test]
    fn sha256_known_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        // Сообщение длиннее одного блока (1000000 символов 'a').
        let big = vec![b'a'; 1_000_000];
        assert_eq!(
            sha256_hex(&big),
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
    }

    #[test]
    fn sha256_file_roundtrip() {
        let p = std::env::temp_dir().join("atsim_sha256_test.bin");
        std::fs::write(&p, b"abc").unwrap();
        assert_eq!(
            sha256_file(&p).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn sha256_file_parser() {
        let h = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(parse_sha256_file(&format!("{}  ATSim-0.1.2-setup.exe\n", h)), Some(h.to_string()));
        assert_eq!(parse_sha256_file("not a hash"), None);
        assert_eq!(parse_sha256_file(""), None);
    }

    const SAMPLE: &str = r#"{
        "tag_name": "v0.1.12",
        "name": "ATSim 0.1.12",
        "body": "Новая сборка\n- исправления",
        "html_url": "https://github.com/lexxkrt/ATSim/releases/tag/v0.1.12",
        "draft": false,
        "prerelease": false,
        "assets": [
            {"name": "ATSim-0.1.12-portable.exe", "browser_download_url": "https://example.invalid/portable.exe", "size": 5000000},
            {"name": "ATSim-0.1.12-setup.exe.sha256", "browser_download_url": "https://example.invalid/setup.sha256", "size": 100},
            {"name": "ATSim-0.1.12-setup.exe", "browser_download_url": "https://example.invalid/setup.exe", "size": 5200000,
             "digest": "sha256:BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD"}
        ]
    }"#;

    #[test]
    fn parse_release_with_digest() {
        let info = parse_latest_release(SAMPLE).unwrap();
        assert_eq!(info.version, "0.1.12");
        assert_eq!(info.tag, "v0.1.12");
        assert_eq!(info.title, "ATSim 0.1.12");
        assert!(info.notes.contains("Новая сборка"));
        assert_eq!(info.asset_name, "ATSim-0.1.12-setup.exe");
        assert_eq!(info.asset_url, "https://example.invalid/setup.exe");
        assert_eq!(info.asset_size, 5_200_000);
        assert_eq!(
            info.sha256.as_deref(),
            Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );
        assert_eq!(info.sha256_url.as_deref(), Some("https://example.invalid/setup.sha256"));
        assert_eq!(info.page_url, "https://github.com/lexxkrt/ATSim/releases/tag/v0.1.12");
    }

    #[test]
    fn parse_release_without_digest_uses_sha_asset() {
        let json = r#"{
            "tag_name": "v0.1.13",
            "name": null,
            "body": null,
            "html_url": "https://github.com/lexxkrt/ATSim/releases/tag/v0.1.13",
            "assets": [
                {"name": "ATSim-0.1.13-setup.exe", "browser_download_url": "https://example.invalid/setup.exe", "size": 10},
                {"name": "ATSim-0.1.13-setup.exe.sha256", "browser_download_url": "https://example.invalid/setup.sha256", "size": 100}
            ]
        }"#;
        let info = parse_latest_release(json).unwrap();
        assert_eq!(info.version, "0.1.13");
        assert_eq!(info.title, "v0.1.13");
        assert_eq!(info.notes, "");
        assert_eq!(info.sha256, None);
        assert_eq!(info.sha256_url.as_deref(), Some("https://example.invalid/setup.sha256"));
    }

    #[test]
    fn parse_release_rejects_bad_payloads() {
        assert!(parse_latest_release("not json").is_err());
        assert!(parse_latest_release(r#"{"tag_name":"v1.0","assets":[]}"#).is_err());
        let no_asset = r#"{"tag_name":"v0.2.0","assets":[{"name":"readme.txt"}]}"#;
        let e = parse_latest_release(no_asset).unwrap_err();
        assert!(e.contains("установщика"), "{}", e);
        let pre = r#"{"tag_name":"v0.2.0","prerelease":true,"assets":[]}"#;
        assert!(parse_latest_release(pre).is_err());
    }

    #[test]
    fn install_script_is_ascii_and_correct() {
        let installed = make_install_script(None);
        assert!(installed.is_ascii());
        assert!(installed.contains("/VERYSILENT"));
        assert!(installed.contains("ATSIM_UPDATE_SETUP"));
        assert!(installed.contains("ATSIM_UPDATE_EXE"));
        assert!(!installed.contains("/DIR="));
        assert!(installed.contains("start \"\" \"%ATSIM_UPDATE_EXE%\""));
        let portable = make_install_script(Some(Path::new("C:\\Users\\Иван\\ATSim")));
        assert!(portable.is_ascii());
        assert!(portable.contains("/DIR=\"%ATSIM_UPDATE_DIR%\""));
    }

    #[test]
    fn split_url_basic() {
        #[cfg(windows)]
        {
            let u = http::split_url("https://api.github.com/repos/lexxkrt/ATSim/releases/latest").unwrap();
            assert_eq!(u.host, "api.github.com");
            assert_eq!(u.port, 443);
            assert_eq!(u.path, "/repos/lexxkrt/ATSim/releases/latest");
            assert!(http::split_url("http://example.com/").is_err());
        }
    }

    #[test]
    fn clean_notes_strips_markdown() {
        let md = "# Заголовок\n\nСборка **ATSim 0.1.2** (номер `2`).\n\n\n**Файлы релиза**\n- `ATSim-0.1.2-setup.exe` — установщик.\n* пункт\n```\nкод **без изменений**\n```\n\n";
        let out = clean_notes(md);
        assert_eq!(
            out,
            "Заголовок\n\nСборка ATSim 0.1.2 (номер 2).\n\nФайлы релиза\n• ATSim-0.1.2-setup.exe — установщик.\n• пункт\nкод **без изменений**"
        );
        assert_eq!(clean_notes(""), "");
    }

    #[test]
    fn tag_from_release_url_extracts_version_tag() {
        assert_eq!(
            tag_from_release_url("https://github.com/lexxkrt/ATSim/releases/tag/v0.1.12").as_deref(),
            Some("v0.1.12")
        );
        assert_eq!(
            tag_from_release_url("https://github.com/lexxkrt/ATSim/releases/tag/v0.1.7?foo=1#top")
                .as_deref(),
            Some("v0.1.7")
        );
        assert_eq!(tag_from_release_url("https://github.com/lexxkrt/ATSim/releases/tag/v0.1.7/").as_deref(), Some("v0.1.7"));
        // Не адрес релиза, недопустимый тег или тег без версии.
        assert_eq!(tag_from_release_url("https://github.com/lexxkrt/ATSim/releases"), None);
        assert_eq!(tag_from_release_url("https://github.com/lexxkrt/ATSim/releases/tag/latest"), None);
        assert_eq!(tag_from_release_url("https://github.com/lexxkrt/ATSim/releases/tag/v0.1.x"), None);
        // Из адреса с лишним путём берётся только безопасный сегмент тега.
        assert_eq!(
            tag_from_release_url("https://github.com/lexxkrt/ATSim/releases/tag/v0.1.2/../evil").as_deref(),
            Some("v0.1.2")
        );
    }

    #[test]
    fn info_from_tag_builds_predictable_urls() {
        let info = info_from_tag("v0.1.12").unwrap();
        assert_eq!(info.version, "0.1.12");
        assert_eq!(info.tag, "v0.1.12");
        assert_eq!(info.title, "ATSim 0.1.12");
        assert_eq!(info.notes, "");
        assert_eq!(info.page_url, "https://github.com/lexxkrt/ATSim/releases/tag/v0.1.12");
        assert_eq!(info.asset_name, "ATSim-0.1.12-setup.exe");
        assert_eq!(
            info.asset_url,
            "https://github.com/lexxkrt/ATSim/releases/download/v0.1.12/ATSim-0.1.12-setup.exe"
        );
        assert_eq!(
            info.sha256_url.as_deref(),
            Some("https://github.com/lexxkrt/ATSim/releases/download/v0.1.12/ATSim-0.1.12-setup.exe.sha256")
        );
        assert_eq!(info.asset_size, 0);
        assert_eq!(info.sha256, None);
        assert!(info_from_tag("latest").is_err());
        assert!(info_from_tag("v0.1").is_err());
        assert!(info_from_tag("v0.1.2/evil").is_err());
    }

    /// Живая проверка GitHub (запускается вручную: `cargo test live_check -- --ignored --nocapture`).
    #[test]
    #[ignore]
    fn live_check_latest_release() {
        match check_for_update() {
            Ok(Some(info)) => println!(
                "Доступно обновление: {} (текущая {}) — {} ({})",
                info.version, VERSION, info.asset_name, info.asset_url
            ),
            Ok(None) => println!("Установлена последняя версия ({})", VERSION),
            Err(e) => panic!("Ошибка проверки обновлений: {}", e),
        }
    }

    /// Живая проверка резервного пути без GitHub API.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn live_check_redirect_fallback() {
        let loc = http::redirect_location(WEB_LATEST).expect("редирект /releases/latest");
        let tag = loc
            .as_deref()
            .and_then(tag_from_release_url)
            .expect("тег версии в адресе редиректа");
        println!("Резервная проверка: {} → {}", WEB_LATEST, tag);
        match check_via_redirect() {
            Ok(Some(info)) => println!("Доступно обновление: {} — {}", info.version, info.asset_url),
            Ok(None) => println!("Установлена последняя версия ({})", VERSION),
            Err(e) => panic!("Ошибка резервной проверки: {}", e),
        }
    }
}
