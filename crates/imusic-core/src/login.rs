//! Вход через Яндекс и место, где он хранится.
//!
//! Пароль вводят на странице Яндекса. Приложению достаётся только токен из адреса, на который она
//! возвращает, и он лежит зашифрованным: на Windows через DPAPI, на macOS через Keychain.

use crate::accounts::Account;
use crate::client::ApiClient;
use crate::error::ApiError;
use crate::service::Service;
use serde::{de::DeserializeOwned, Serialize};
use std::fs;
use std::path::Path;

#[cfg(windows)]
mod dpapi;
#[cfg(target_os = "macos")]
mod keychain;

/// Страница входа. Номер клиента общеизвестный, это не секрет.
pub const LOGIN_URL: &str = "https://oauth.yandex.ru/authorize?response_type=token&client_id=23cabbbdc6cd418abb4b39c32c41195d";

/// Токен из адреса, на который Яндекс возвращает после входа.
pub fn token_from_url(url: &str) -> Option<String> {
    let url = reqwest::Url::parse(url.trim()).ok()?;
    let host = url.host_str()?;
    let yandex = url.scheme() == "https" && ["yandex.ru", "yandex.com", "ya.ru"].iter().any(|d| host == *d || host.ends_with(&format!(".{d}")));
    let token = url.fragment()?.split('&').find_map(|p| p.strip_prefix("access_token="))?;
    let plain = !token.is_empty() && token.len() < 512 && token.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
    (yandex && plain).then(|| token.to_owned())
}

/// Номер и имя того, кому принадлежит токен.
async fn whose(token: &str) -> Result<(String, String), ApiError> {
    let v = ApiClient::new(token).get("account/status", &[]).await?;
    let uid = crate::yandex::id(&v["account"]["uid"]).ok_or(ApiError::MissingToken)?;
    Ok((uid, crate::actions::display_name(&v["account"])))
}

/// Принимает ли сервис этот вход.
pub(crate) async fn check(account: &Account) -> Result<(), ApiError> {
    match account.service {
        Service::Yandex => whose(&account.access_token).await.map(drop),
        // Входить в них программа ещё не умеет, и токен чужого сервиса Яндексу не уходит.
        Service::SoundCloud | Service::Spotify => Err(ApiError::MissingToken),
    }
}

/// Новый вход в Яндекс.
pub async fn sign_in(token: String) -> Result<Account, ApiError> {
    let (uid, name) = whose(&token).await?;
    Ok(Account { service: Service::Yandex, uid, name, access_token: token })
}

/// Стоит ли попробовать ещё раз: дело в сети, а не во входе.
pub fn is_retryable(err: &ApiError) -> bool {
    match err {
        ApiError::Http(_) | ApiError::Io(_) => true,
        ApiError::Status { status, .. } => *status == 429 || *status >= 500,
        _ => false,
    }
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
        assert!(!format!("{:?}", crate::AuthSession::of("secret", "42")).contains("secret"));
    }

    #[test]
    fn a_secret_survives_the_disk() {
        let path = std::env::temp_dir().join(format!("imusic-session-{}.json", std::process::id()));
        write_private(&path, &["secret-token"]).unwrap();
        let raw = fs::read_to_string(&path).unwrap();
        assert!(!cfg!(windows) || !raw.contains("secret-token"), "it is encrypted on Windows");
        assert_eq!(read_private::<Vec<String>>(&path).unwrap().0, ["secret-token"]);
        let _ = fs::remove_file(path);
    }
}
