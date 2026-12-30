//! Загрузка звука: адрес потока, подпись и само скачивание.

use crate::cache::AudioCache;
use crate::client::ApiClient;
use crate::error::ApiError;
use crate::loudness::SongLoudness;
use crate::yandex::{loudness_of, track_id};
use imusic_audio::GrowingAudio;
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;

/// Известная соль подписи прямых ссылок. Она одна для всех клиентов и ничей не ключ.
const SALT: &str = "XGRlBW9FXlekgbPrRHuSiA";
/// Столько раз обрыв связи не мешает дослушать.
const RETRIES: u32 = 4;

/// Лучший поток: полный, а не отрывок, MP3, наибольший битрейт.
fn choose(v: &Value) -> Option<(u32, String)> {
    let all: Vec<&Value> = v.as_array()?.iter().filter(|f| f["codec"] == "mp3" && f["downloadInfoUrl"].is_string()).collect();
    let whole: Vec<&Value> = all.iter().copied().filter(|f| f["preview"] != true).collect();
    let from = if whole.is_empty() { all } else { whole };
    let rate = |f: &Value| f["bitrateInKbps"].as_u64().unwrap_or(0) as u32;
    from.into_iter().max_by_key(|f| rate(f)).map(|f| (rate(f), f["downloadInfoUrl"].as_str().unwrap_or_default().to_owned()))
}
fn direct_url(info: &Value) -> Option<String> {
    let [host, path, ts, s] = ["host", "path", "ts", "s"].map(|k| crate::yandex::id(&info[k]));
    let (host, path, ts, s) = (host?, path?, ts?, s?);
    let sign = md5::compute(format!("{SALT}{}{s}", path.strip_prefix('/')?));
    Some(format!("https://{host}/get-mp3/{sign:x}/{ts}{path}"))
}

/// Пока файл не дошёл до конца, обрыв должен стать ошибкой, а не вечным ожиданием.
struct FailOnDrop(Arc<GrowingAudio>);
impl Drop for FailOnDrop {
    fn drop(&mut self) {
        if self.0.is_running() {
            self.0.fail("download cancelled")
        }
    }
}

#[derive(Clone)]
pub struct Streams {
    api: ApiClient,
}
impl Streams {
    pub fn new(api: ApiClient) -> Self {
        Self { api }
    }

    /// Адрес живёт недолго, поэтому берётся прямо перед загрузкой. Битрейт заменяет номер формата.
    async fn address(&self, uri: &str) -> Result<(u32, String), ApiError> {
        let id = track_id(uri).ok_or_else(|| ApiError::other(0, "not a track"))?;
        let all = self.api.get(&format!("tracks/{id}/download-info"), &[]).await?;
        let (rate, info) = choose(&all).ok_or_else(|| ApiError::other(403, "no-rights"))?;
        let info = format!("{info}{}format=json", if info.contains('?') { '&' } else { '?' });
        let url = direct_url(&self.api.get_signed(&info).await?).ok_or_else(|| ApiError::other(200, "bad download info"))?;
        Ok((rate, url))
    }

    /// Качает трек целиком. `ready` получает звук сразу, как только он начал приходить.
    pub async fn stream(&self, uri: &str, cache: Option<&AudioCache>, ready: impl FnOnce(u32, Arc<GrowingAudio>)) -> Result<(u32, Arc<GrowingAudio>), ApiError> {
        let (address, loudness) = tokio::join!(self.address(uri), loudness_of(&self.api, uri));
        let (rate, url) = address?;
        if let (Some(cache), Some(song)) = (cache, loudness) {
            cache.levels().note(uri, SongLoudness { song, album: None })
        }
        self.fetch(&url, rate, uri, cache, ready).await
    }

    async fn fetch(&self, url: &str, rate: u32, uri: &str, cache: Option<&AudioCache>, ready: impl FnOnce(u32, Arc<GrowingAudio>)) -> Result<(u32, Arc<GrowingAudio>), ApiError> {
        let mut resp = self.api.open_public(url, 0).await?;
        let total = resp.content_length();
        let entry = cache.and_then(|c| c.begin(uri, rate).ok());
        let audio = match entry.as_ref().and_then(|e| e.file().ok()) {
            Some(file) => GrowingAudio::in_file(file),
            None => GrowingAudio::in_memory(),
        };
        let guard = FailOnDrop(audio.clone());
        ready(rate, audio.clone());
        let mut tries = 0;
        loop {
            let broken = match resp.chunk().await {
                Ok(Some(data)) => {
                    audio.push(&data)?;
                    tries = 0;
                    continue;
                }
                Ok(None) if total.is_none_or(|t| audio.len() >= t) => break,
                Ok(None) => ApiError::other(0, "audio ended too early"),
                Err(e) => e.into(),
            };
            loop {
                tries += 1;
                if tries > RETRIES {
                    audio.fail(broken.to_string());
                    return Err(broken);
                }
                tokio::time::sleep(Duration::from_millis(400 << tries)).await;
                if let Ok(again) = self.api.open_public(url, audio.len()).await {
                    resp = again;
                    break;
                }
            }
        }
        audio.finish();
        drop(guard);
        if let Some(entry) = entry {
            entry.commit()?
        }
        Ok((rate, audio))
    }

    /// Готовый файл: из кэша или с сервера.
    pub async fn whole(&self, uri: &str, cache: &AudioCache) -> Result<(u32, Vec<u8>), ApiError> {
        if let Some(found) = cache.get(uri) {
            return Ok(found);
        }
        self.stream(uri, Some(cache), |_, _| ()).await?;
        cache.get(uri).ok_or_else(|| std::io::Error::other("the file did not reach the cache").into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::{Read, Write};

    #[test]
    fn the_best_whole_mp3_is_chosen() {
        let f = |codec: &str, rate: u32, preview: bool| json!({"codec": codec, "bitrateInKbps": rate, "preview": preview, "downloadInfoUrl": format!("{codec}{rate}")});
        assert_eq!(choose(&json!([f("mp3", 192, false), f("aac", 512, false), f("mp3", 320, false), f("mp3", 999, true)])).unwrap(), (320, "mp3320".into()));
        assert_eq!(choose(&json!([f("mp3", 64, true)])).unwrap().0, 64, "a preview is better than nothing");
        assert!(choose(&json!([])).is_none());
    }

    #[test]
    fn a_direct_link_is_signed() {
        let url = direct_url(&json!({"host": "h.yandex.net", "path": "/rmusic/U2/a", "ts": "0005", "s": "abc"})).unwrap();
        let sign = format!("{:x}", md5::compute("XGRlBW9FXlekgbPrRHuSiArmusic/U2/aabc"));
        assert_eq!(url, format!("https://h.yandex.net/get-mp3/{sign}/0005/rmusic/U2/a"));
    }

    #[tokio::test]
    async fn a_broken_connection_goes_on_where_it_stopped() {
        let body: Vec<u8> = (0..200_000u32).map(|n| n as u8).collect();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/a", listener.local_addr().unwrap());
        let sent = body.clone();
        let server = std::thread::spawn(move || {
            let mut asked = Vec::new();
            for from in [0usize, 90_000] {
                let (mut s, _) = listener.accept().unwrap();
                let mut buf = [0; 4096];
                let n = s.read(&mut buf).unwrap();
                asked.push(String::from_utf8_lossy(&buf[..n]).to_lowercase());
                write!(s, "HTTP/1.1 {} X\r\ncontent-length: {}\r\n\r\n", if from == 0 { 200 } else { 206 }, sent.len() - from).unwrap();
                s.write_all(&sent[from..if from == 0 { 90_000 } else { sent.len() }]).unwrap();
            }
            asked
        });
        let dir = std::env::temp_dir().join(format!("imusic-stream-{}", std::process::id()));
        let cache = AudioCache::new(&dir, 1 << 24);
        let streams = Streams::new(ApiClient::new("t"));
        let (_, audio) = streams.fetch(&url, 320, "ym:track:1", Some(&cache), |_, _| ()).await.unwrap();
        assert!(!audio.is_running() && audio.error().is_none());
        assert_eq!(cache.get("ym:track:1").unwrap(), (320, body));
        assert!(server.join().unwrap()[1].contains("range: bytes=90000-"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
