//! Вход через Яндекс и место, где он хранится.
//!
//! Пароль вводят на странице Яндекса. Приложению достаётся только токен из адреса, на который она
//! возвращает, и он лежит зашифрованным: на Windows через DPAPI, на macOS через Keychain.

use crate::client::ApiClient;
use crate::error::ApiError;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[cfg(windows)]
mod dpapi;
#[cfg(target_os = "macos")]
mod keychain;

/// Страница входа. Номер клиента общеизвестный, это не секрет.
pub const LOGIN_URL: &str = "https://oauth.yandex.ru/authorize?response_type=token&client_id=23cabbbdc6cd418abb4b39c32c41195d";

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct StoredSession {
    pub access_token: String,
    pub uid: String,
}

impl std::fmt::Debug for StoredSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("StoredSession(<redacted>)")
    }
}

/// Токен из адреса, на который Яндекс возвращает после входа.
pub fn token_from_url(url: &str) -> Option<String> {
    let url = reqwest::Url::parse(url.trim()).ok()?;
    let host = url.host_str()?;
    let yandex = url.scheme() == "https" && ["yandex.ru", "yandex.com", "ya.ru"].iter().any(|d| host == *d || host.ends_with(&format!(".{d}")));
    let token = url.fragment()?.split('&').find_map(|p| p.strip_prefix("access_token="))?;
    let plain = !token.is_empty() && token.len() < 512 && token.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
    (yandex && plain).then(|| token.to_owned())
}

/// Номер аккаунта, которому принадлежит токен.
pub(crate) async fn account(token: &str) -> Result<String, ApiError> {
    let v = ApiClient::new(token).get("account/status", &[]).await?;
    crate::yandex::id(&v["account"]["uid"]).ok_or(ApiError::MissingToken)
}

pub async fn sign_in(token: String) -> Result<StoredSession, ApiError> {
    let uid = account(&token).await?;
    Ok(StoredSession { access_token: token, uid })
}

/// Стоит ли попробовать ещё раз: дело в сети, а не во входе.
pub fn is_retryable(err: &ApiError) -> bool {
    match err {
        ApiError::Http(_) | ApiError::Io(_) => true,
        ApiError::Status { status, .. } => *status == 429 || *status >= 500,
        _ => false,
    }
}

pub fn session_path() -> PathBuf {
    crate::user_data::data_dir().join("session.json")
}

pub fn load_stored_session() -> Option<StoredSession> {
    let _writer = SESSION_WRITER.lock().unwrap_or_else(|e| e.into_inner());
    read_session(&session_path())
}

fn read_session(path: &Path) -> Option<StoredSession> {
    let (session, plain): (StoredSession, bool) = read_private(path).ok()?;
    if session.access_token.is_empty() {
        return None;
    }
    if plain {
        write_private(path, &session).ok()?;
    }
    Some(session)
}

/// Reads a file of [`write_private`]. The flag is set when it is still plain text on a system
/// that encrypts it.
pub(crate) fn read_private<T: DeserializeOwned>(path: &Path) -> Result<(T, bool), ApiError> {
    let bytes = fs::read(path)?;
    #[cfg(windows)]
    return dpapi::decode(bytes);
    #[cfg(target_os = "macos")]
    return keychain::decode(bytes);
    #[cfg(not(any(windows, target_os = "macos")))]
    Ok((serde_json::from_slice(&bytes)?, false))
}

static SESSION_WRITER: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn save_stored_session(session: &StoredSession) -> Result<(), ApiError> {
    let _writer = SESSION_WRITER.lock().unwrap_or_else(|e| e.into_inner());
    write_private(&session_path(), session)
}

/// Writes a file only this user can read, encrypted where the system keeps a key for it.
pub(crate) fn write_private(path: &Path, value: &impl Serialize) -> Result<(), ApiError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    #[cfg(windows)]
    let data = dpapi::encode(value)?;
    #[cfg(target_os = "macos")]
    let data = keychain::encode(value)?;
    #[cfg(not(any(windows, target_os = "macos")))]
    let data = serde_json::to_vec_pretty(value)?;
    let tmp = path.with_extension("json.tmp");
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let _ = fs::remove_file(&tmp);
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)?;
        fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600))?;
        file.write_all(&data)?;
    }
    #[cfg(not(unix))]
    fs::write(&tmp, &data)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

/// Removes the stored device-login session (logout). Does not touch the
/// official desktop `dbrts` credentials.
pub fn logout() -> Result<(), ApiError> {
    let _writer = SESSION_WRITER.lock().unwrap_or_else(|e| e.into_inner());
    let path = session_path();
    match fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(ApiError::Io(e)),
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_token_is_taken_only_from_a_page_of_yandex() {
        let take = token_from_url;
        assert_eq!(take("https://music.yandex.ru/#access_token=y0_Abc-1&token_type=bearer&expires_in=1").as_deref(), Some("y0_Abc-1"));
        assert_eq!(take("https://oauth.yandex.ru/verification_code#state=&access_token=y0&x=1").as_deref(), Some("y0"));
        for bad in ["https://evil.example/#access_token=a", "https://notyandex.ru/#access_token=a", "http://music.yandex.ru/#access_token=a", "https://music.yandex.ru/?access_token=a", "https://music.yandex.ru/#access_token=", "https://music.yandex.ru/#access_token=a%0Ab", "y0_Abc"] {
            assert_eq!(take(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_session_is_never_printed() {
        let s = StoredSession { access_token: "secret".into(), uid: "42".into() };
        assert!(!format!("{s:?}").contains("secret") && !format!("{:?}", crate::AuthSession::of("secret", "42")).contains("secret"));
    }

    #[test]
    fn a_session_survives_the_disk() {
        let path = std::env::temp_dir().join(format!("imusic-session-{}.json", std::process::id()));
        let s = StoredSession { access_token: "secret-token".into(), uid: "42".into() };
        write_private(&path, &s).unwrap();
        let raw = fs::read_to_string(&path).unwrap();
        assert!(!cfg!(windows) || !raw.contains("secret-token"), "it is encrypted on Windows");
        let back = read_session(&path).unwrap();
        assert_eq!((back.access_token.as_str(), back.uid.as_str()), ("secret-token", "42"));
        let _ = fs::remove_file(path);
    }
}
