//! Запросы к API Яндекс Музыки.

use crate::auth::AuthSession;
use crate::error::ApiError;
use reqwest::header::{ACCEPT_LANGUAGE, AUTHORIZATION, RANGE};
use reqwest::{Method, RequestBuilder};
use serde_json::Value;
use std::time::Duration;

pub const API: &str = "https://api.music.yandex.net";
/// Без известного клиента сервер отвечает не на всё.
pub const YANDEX_CLIENT: &str = "YandexMusicAndroid/24023621";
/// Этим именем приложение называет себя в волне и в учёте прослушиваний.
pub const FROM: &str = "desktop-imusic";
pub const USER_AGENT: &str = concat!("imusic/", env!("CARGO_PKG_VERSION"));
const PATIENCE: Duration = Duration::from_secs(20);

static LANGUAGE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Язык ответов сервера.
pub fn set_accept_language(value: Option<String>) {
    if let Ok(mut slot) = LANGUAGE.lock() {
        *slot = value;
    }
}

fn accept_language() -> String {
    LANGUAGE.lock().ok().and_then(|v| v.clone()).unwrap_or_else(|| "ru".into())
}

#[derive(Clone)]
pub struct ApiClient {
    http: reqwest::Client,
    session: AuthSession,
    base: String,
}

impl ApiClient {
    pub fn new(token: &str) -> Self {
        Self::from_session(&AuthSession::with_token(token))
    }

    pub fn from_session(session: &AuthSession) -> Self {
        let http = crate::proxy::client_builder().user_agent(USER_AGENT).build().expect("build reqwest client");
        Self { http, session: session.clone(), base: API.into() }
    }

    #[cfg(test)]
    pub(crate) fn at(mut self, base: &str) -> Self {
        self.base = base.into();
        self
    }

    pub fn session(&self) -> &AuthSession {
        &self.session
    }

    /// Номер аккаунта, без которого нет адресов библиотеки.
    pub fn uid(&self) -> Result<&str, ApiError> {
        Some(self.session.uid()).filter(|u| !u.is_empty()).ok_or(ApiError::MissingToken)
    }

    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.http
            .request(method, format!("{}/{path}", self.base))
            .timeout(PATIENCE)
            .header(AUTHORIZATION, format!("OAuth {}", self.session.token()))
            .header("X-Yandex-Music-Client", YANDEX_CLIENT)
            .header(ACCEPT_LANGUAGE, accept_language())
    }

    pub async fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<Value, ApiError> {
        answer(self.request(Method::GET, path).query(query).send().await?).await
    }

    pub async fn post(&self, path: &str, form: &[(&str, &str)]) -> Result<Value, ApiError> {
        answer(self.request(Method::POST, path).form(form).send().await?).await
    }

    pub async fn post_json(&self, path: &str, query: &[(&str, &str)], body: &Value) -> Result<Value, ApiError> {
        answer(self.request(Method::POST, path).query(query).json(body).send().await?).await
    }

    pub async fn upload(&self, path: &str, form: reqwest::multipart::Form) -> Result<Value, ApiError> {
        answer(self.request(Method::POST, path).multipart(form).send().await?).await
    }

    /// Адрес, который назвал сам сервер. Токен уходит только на узлы Яндекса.
    pub(crate) async fn get_signed(&self, url: &str) -> Result<Value, ApiError> {
        let url = reqwest::Url::parse(url).map_err(|_| ApiError::other(0, "bad address"))?;
        let ours = url.scheme() == "https" && url.host_str().is_some_and(is_yandex);
        if !(ours || cfg!(test)) {
            return Err(ApiError::other(0, "address is not of Yandex"));
        }
        let token = format!("OAuth {}", self.session.token());
        let bytes = decode(self.http.get(url).timeout(PATIENCE).header(AUTHORIZATION, token).send().await?).await?;
        Ok(serde_json::from_slice(&bytes)?)
    }

    /// Открытый адрес: обложки, тексты, LRCLIB. Токен туда не уходит.
    pub async fn get_public_bytes(&self, url: &str, headers: &[(&str, &str)]) -> Result<Vec<u8>, ApiError> {
        let mut req = self.http.get(url);
        for (key, value) in headers {
            req = req.header(*key, *value);
        }
        decode(req.send().await?).await
    }

    /// Тело приходит частями. `offset` просит остаток после обрыва.
    pub async fn open_public(&self, url: &str, offset: u64) -> Result<reqwest::Response, ApiError> {
        let mut req = self.http.get(url);
        if offset > 0 {
            req = req.header(RANGE, format!("bytes={offset}-"));
        }
        let resp = req.send().await?;
        let status = resp.status().as_u16();
        if !resp.status().is_success() {
            return Err(ApiError::other(status, "audio server refused"));
        }
        if offset > 0 && status != 206 {
            return Err(ApiError::other(status, "server ignored the range request"));
        }
        Ok(resp)
    }
}

fn is_yandex(host: &str) -> bool {
    ["yandex.net", "yandex.ru"].iter().any(|d| host == *d || host.strip_suffix(d).is_some_and(|h| h.ends_with('.')))
}

async fn decode(resp: reqwest::Response) -> Result<Vec<u8>, ApiError> {
    let status = resp.status();
    let bytes = resp.bytes().await?;
    if !status.is_success() {
        return Err(ApiError::other(status.as_u16(), failure(&bytes)));
    }
    Ok(bytes.to_vec())
}

/// `имя: сообщение` из ответа с ошибкой. Она лежит то сверху, то внутри `result`.
fn failure(bytes: &[u8]) -> String {
    let v: Value = serde_json::from_slice(bytes).unwrap_or_default();
    let e = [&v["error"], &v["result"]["error"], &v["result"], &v].into_iter().find(|e| e["name"].is_string() || e["message"].is_string());
    let Some(e) = e else { return String::from_utf8_lossy(bytes).chars().take(300).collect() };
    let part = |key: &str| e[key].as_str().unwrap_or_default().to_owned();
    format!("{}: {}", part("name"), part("message"))
}

async fn answer(resp: reqwest::Response) -> Result<Value, ApiError> {
    let bytes = decode(resp).await?;
    let mut v: Value = serde_json::from_slice(&bytes)?;
    if v["error"].is_object() {
        return Err(ApiError::other(200, failure(&bytes)));
    }
    Ok(match v.get_mut("result") {
        Some(result) => result.take(),
        None => v,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::{Read, Write};

    /// Отвечает на запросы по порядку и отдаёт то, что в них было.
    pub(crate) fn server(answers: Vec<(u16, String)>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let seen = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for (status, body) in answers {
                let (mut s, _) = listener.accept().unwrap();
                let mut raw = Vec::new();
                let mut buf = [0; 4096];
                loop {
                    let n = s.read(&mut buf).unwrap();
                    raw.extend_from_slice(&buf[..n]);
                    let text = String::from_utf8_lossy(&raw);
                    let Some((head, rest)) = text.split_once("\r\n\r\n") else { continue };
                    let len = head.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length: ")?.parse().ok()).unwrap_or(0usize);
                    if rest.len() >= len || n == 0 {
                        break;
                    }
                }
                write!(s, "HTTP/1.1 {status} X\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).unwrap();
                seen.push(String::from_utf8_lossy(&raw).into_owned());
            }
            seen
        });
        (base, seen)
    }

    #[tokio::test]
    async fn requests_carry_the_token_and_encode_a_plus() {
        let (base, seen) = server(vec![(200, r#"{"result":{"ok":1}}"#.into())]);
        let api = ApiClient::new("secret").at(&base);
        assert_eq!(api.get("tracks/1/lyrics", &[("sign", "a+b/=")]).await.unwrap()["ok"], 1);
        let seen = seen.join().unwrap().remove(0);
        assert!(seen.starts_with("GET /tracks/1/lyrics?sign=a%2Bb%2F%3D "), "{seen}");
        let low = seen.to_lowercase();
        assert!(low.contains("authorization: oauth secret\r\n") && low.contains("x-yandex-music-client: yandexmusicandroid/"));
    }

    #[tokio::test]
    async fn errors_are_told_apart() {
        let body = |name: &str, message: &str| format!(r#"{{"error":{{"name":"{name}","message":"{message}"}}}}"#);
        let (base, _) = server(vec![
            (401, body("session-expired", "x")), (403, body("session-expired", "x")), (403, body("forbidden", "no-rights")),
            (200, r#"{"result":{"error":{"name":"not-found","message":"gone"}}}"#.into()),
        ]);
        let api = ApiClient::new("t").at(&base);
        for out in [true, true, false] {
            assert_eq!(api.get("a", &[]).await.unwrap_err().is_signed_out(), out);
        }
        // Ошибка внутри `result` остаётся тому, кто знает этот ответ.
        assert_eq!(api.get("a", &[]).await.unwrap()["error"]["name"], "not-found");
    }

    #[test]
    fn the_token_only_goes_to_yandex() {
        assert!(is_yandex("api.music.yandex.net") && is_yandex("storage.mds.yandex.net"));
        assert!(!is_yandex("evilyandex.net") && !is_yandex("yandex.net.example.com"));
    }
}
