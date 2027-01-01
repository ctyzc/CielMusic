//! «Моя волна» и волны по треку, альбому, артисту и плейлисту, а также учёт прослушиваний.

use crate::catalog::{PlaylistPage, Track};
use crate::client::{ApiClient, FROM};
use crate::error::ApiError;
use crate::yandex::{id, parse_track, track_id, with_album, MY_WAVE, MY_WAVE_URI};
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

const PREFIX: &str = "ym:wave:";

pub fn is_wave(uri: &str) -> bool {
    uri.starts_with(PREFIX)
}
/// Имя станции на сервере: `ym:wave:playlist_1_3` это `playlist:1_3`.
fn station(uri: &str) -> Option<String> {
    let (kind, rest) = uri.strip_prefix(PREFIX)?.split_once('_')?;
    Some(format!("{kind}:{rest}"))
}
/// Волна по тому, что играет: сама волна, плейлист, альбом, артист или трек.
pub fn wave_for(uri: &str) -> Option<String> {
    if is_wave(uri) {
        return Some(uri.into());
    }
    let (kind, rest) = uri.strip_prefix("ym:")?.split_once(':')?;
    let fits = matches!(kind, "track" | "album" | "artist" | "playlist") && !rest.is_empty();
    fits.then(|| format!("{PREFIX}{kind}_{rest}"))
}

/// Из какой порции пришёл трек: отзывы называют её.
fn batches() -> &'static Mutex<HashMap<(String, String), String>> {
    static BATCHES: OnceLock<Mutex<HashMap<(String, String), String>>> = OnceLock::new();
    BATCHES.get_or_init(Default::default)
}
fn batch_of(station: &str, uri: &str) -> Option<String> {
    batches().lock().unwrap_or_else(|e| e.into_inner()).get(&(station.into(), uri.into())).cloned()
}

/// Следующая порция. `after` — последний трек, который уже стоит в очереди.
async fn portion(api: &ApiClient, station: &str, after: Option<&str>) -> Result<Vec<Track>, ApiError> {
    let mut query = vec![("settings2", "true")];
    query.extend(after.and_then(track_id).map(|id| ("queue", id)));
    let v = api.get(&format!("rotor/station/{station}/tracks"), &query).await?;
    let batch = id(&v["batchId"]);
    let tracks: Vec<Track> = v["sequence"].as_array().into_iter().flatten().filter_map(|s| parse_track(&s["track"])).collect();
    if let Some(batch) = batch {
        let mut all = batches().lock().unwrap_or_else(|e| e.into_inner());
        all.extend(tracks.iter().map(|t| ((station.to_owned(), t.uri.clone()), batch.clone())));
    }
    Ok(tracks)
}

/// Сообщает, что волна пошла: нужно, когда её играют без [`page`].
pub async fn started(api: &ApiClient, uri: &str) -> Result<(), ApiError> {
    let name = station(uri).ok_or_else(|| ApiError::other(404, "bad address"))?;
    feedback(api, &name, "radioStarted", None, 0.).await
}

/// Волна в виде списка: её начало. Дальше треки подбрасывает [`load_more`].
pub async fn page(api: &ApiClient, uri: &str) -> Result<PlaylistPage, ApiError> {
    let name = station(uri).ok_or_else(|| ApiError::other(404, "bad address"))?;
    let _ = feedback(api, &name, "radioStarted", None, 0.).await;
    let mut tracks = Vec::new();
    // Волна по треку начинается с него самого.
    if let Some(seed) = name.strip_prefix("track:") {
        tracks.extend(crate::yandex::load_track(api, &format!("ym:track:{seed}")).await)
    }
    for _ in 0..3 {
        let last = tracks.last().map(|t: &Track| t.uri.clone());
        let more = portion(api, &name, last.as_deref()).await;
        let more = if tracks.is_empty() { more? } else { more.unwrap_or_default() };
        let seen: HashSet<String> = tracks.iter().map(|t| t.uri.clone()).collect();
        let before = tracks.len();
        tracks.extend(more.into_iter().filter(|t| !seen.contains(&t.uri)));
        if tracks.len() == before {
            break;
        }
    }
    let title = match tracks.first() {
        _ if uri == MY_WAVE_URI => MY_WAVE.into(),
        Some(t) if name.starts_with("track:") => format!("Волна по треку «{}»", t.title),
        _ => "Волна".into(),
    };
    Ok(PlaylistPage {
        uri: uri.into(),
        title,
        uids: tracks.iter().map(|t| t.uri.clone()).collect(),
        art: if uri == MY_WAVE_URI { Default::default() } else { tracks.first().map(|t| t.art.clone()).unwrap_or_default() },
        total_tracks: tracks.len() as u64,
        total_ms: tracks.iter().map(|t| t.duration_ms).sum(),
        tracks,
        ..Default::default()
    })
}

/// Чем продолжить `context` после трека `last`.
pub async fn load_more(api: &ApiClient, context: &str, last: &str) -> Result<Vec<Track>, ApiError> {
    // Любимое и поиск станции не имеют, поэтому там волну задаёт последний трек.
    let wave = wave_for(context).or_else(|| wave_for(last)).and_then(|w| station(&w)).ok_or_else(|| ApiError::other(0, "nothing to go on with"))?;
    portion(api, &wave, Some(last)).await
}

async fn feedback(api: &ApiClient, station: &str, kind: &str, track: Option<&str>, seconds: f64) -> Result<(), ApiError> {
    let mut body = json!({"type": kind, "timestamp": now_iso()});
    if kind == "radioStarted" {
        body["from"] = FROM.into();
    }
    if let Some(track) = track.and_then(track_id) {
        body["trackId"] = track.into();
    }
    if matches!(kind, "trackFinished" | "skip") {
        body["totalPlayedSeconds"] = seconds.into();
    }
    let batch = track.and_then(|t| batch_of(station, t));
    let query: Vec<(&str, &str)> = batch.iter().map(|b| ("batch-id", b.as_str())).collect();
    api.post_json(&format!("rotor/station/{station}/feedback"), &query, &body).await.map(drop)
}

/// Одно прослушивание.
#[derive(Clone, Debug, PartialEq)]
pub struct Play {
    pub track: String,
    pub context: String,
    pub duration_ms: u64,
    pub played_ms: u64,
    pub position_ms: u64,
    /// Доиграл сам, а не был переключён.
    pub finished: bool,
}
impl Play {
    /// Полминуты или половина трека, но не меньше пяти секунд.
    pub fn counts(&self) -> bool {
        self.played_ms > 5_000 && (self.played_ms >= 30_000 || self.played_ms * 2 >= self.duration_ms)
    }
}

/// Сообщает о начале трека: в учёт прослушиваний и волне, из которой он пришёл.
pub async fn report_start(api: &ApiClient, play: &Play, play_id: &str) {
    if track_id(&play.track).is_none() {
        return;
    }
    let _ = play_audio(api, play, play_id, 0, 0).await;
    if let Some(name) = wave_of(play) {
        let _ = feedback(api, &name, "trackStarted", Some(&play.track), 0.).await;
    }
}
pub async fn report_end(api: &ApiClient, play: &Play, play_id: &str) {
    if track_id(&play.track).is_none() {
        return;
    }
    if play.counts() {
        let _ = play_audio(api, play, play_id, play.played_ms, play.position_ms).await;
    }
    if let Some(name) = wave_of(play) {
        let kind = if play.finished { "trackFinished" } else { "skip" };
        let _ = feedback(api, &name, kind, Some(&play.track), play.played_ms as f64 / 1000.).await;
    }
}
/// Станция, если трек пришёл из неё.
fn wave_of(play: &Play) -> Option<String> {
    let name = |uri: &str| wave_for(uri).and_then(|w| station(&w));
    name(&play.context).filter(|s| is_wave(&play.context) || batch_of(s, &play.track).is_some())
}

async fn play_audio(api: &ApiClient, play: &Play, play_id: &str, played: u64, end: u64) -> Result<(), ApiError> {
    let (track, album) = with_album(api, &play.track).await?;
    let (now, album) = (now_iso(), album.unwrap_or_default());
    let seconds = |ms: u64| format!("{:.3}", ms as f64 / 1000.);
    let (length, played, end) = (seconds(play.duration_ms), seconds(played), seconds(end));
    let form = [
        ("track-id", track.as_str()), ("album-id", &album), ("from-cache", "false"), ("from", FROM), ("play-id", play_id),
        ("uid", api.uid()?), ("timestamp", &now), ("client-now", &now), ("track-length-seconds", &length),
        ("total-played-seconds", &played), ("end-position-seconds", &end),
    ];
    api.post("play-audio", &form).await.map(drop)
}

fn now_iso() -> String {
    iso(SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64))
}
/// Миллисекунды с 1970 года в виде ISO 8601.
pub fn iso(ms: u64) -> String {
    let (day, s) = (ms / 86_400_000 + 719_468, ms / 1000 % 86_400);
    // Год, начатый с марта, держит лишний день в конце, и месяцы считаются ровно.
    let (era, day) = (day / 146_097, day % 146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let (d, m) = (day - (153 * month + 2) / 5 + 1, if month < 10 { month + 3 } else { month - 9 });
    let y = era * 400 + year + (m < 3) as u64;
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z", s / 3600, s / 60 % 60, s % 60, ms % 1000)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::tests::server;
    use crate::AuthSession;

    #[test]
    fn every_context_has_its_wave() {
        for (from, to) in [("ym:track:1", Some("track:1")), ("ym:playlist:9_3", Some("playlist:9_3")), (MY_WAVE_URI, Some("user:onyourwave")), ("ym:collection:tracks", None), ("imusic:files", None)] {
            assert_eq!(wave_for(from).and_then(|w| station(&w)).as_deref(), to, "{from}");
        }
    }

    #[test]
    fn a_play_counts_after_half_a_minute_or_half_the_song() {
        let play = |played_ms, duration_ms| Play { track: "ym:track:1".into(), context: String::new(), duration_ms, played_ms, position_ms: 0, finished: false }.counts();
        assert!(play(30_000, 300_000) && play(11_000, 20_000));
        assert!(!play(29_000, 300_000) && !play(4_000, 6_000));
    }

    #[test]
    fn dates() {
        assert_eq!(iso(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso(1_709_210_096_789), "2024-02-29T12:34:56.789Z");
    }

    #[tokio::test]
    async fn a_wave_goes_on_after_its_last_song_and_hears_how_it_was() {
        let songs = |a: u64| json!({"result": {"batchId": format!("b{a}"), "sequence": [{"track": {"id": a, "albums": [{"id": 1}]}}, {"track": {"id": a + 1, "albums": [{"id": 1}]}}]}}).to_string();
        let ok = || (200, r#"{"result":"ok"}"#.to_string());
        let (base, seen) = server(vec![ok(), (200, songs(900)), (200, songs(902)), (200, songs(902)), ok(), ok()]);
        let api = ApiClient::from_session(&AuthSession::of("t", "9")).at(&base);
        let p = page(&api, MY_WAVE_URI).await.unwrap();
        assert_eq!((p.title.as_str(), p.tracks.len()), (MY_WAVE, 4));
        let play = Play { track: "ym:track:902".into(), context: MY_WAVE_URI.into(), duration_ms: 100_000, played_ms: 60_000, position_ms: 60_000, finished: false };
        report_end(&api, &play, "id").await;
        let seen = seen.join().unwrap();
        assert!(seen[0].contains("radioStarted") && seen[0].contains("desktop-imusic"));
        assert!(seen[2].starts_with("GET /rotor/station/user:onyourwave/tracks?settings2=true&queue=901 "));
        assert!(seen[4].starts_with("POST /play-audio ") && seen[4].contains("total-played-seconds=60.000"));
        assert!(seen[5].contains("/feedback?batch-id=b902 ") && seen[5].contains(r#""type":"skip""#));
    }

    /// Quick search plays one song and leaves the rest to its wave.
    #[tokio::test]
    async fn a_wave_from_one_song_asks_for_what_follows_it() {
        let next = json!({"result": {"batchId": "b1", "sequence": [{"track": {"id": 8, "albums": [{"id": 1}]}}]}}).to_string();
        let (base, seen) = server(vec![(200, r#"{"result":"ok"}"#.to_string()), (200, next)]);
        let api = ApiClient::from_session(&AuthSession::of("t", "9")).at(&base);
        let wave = wave_for("ym:track:7").unwrap();
        started(&api, &wave).await.unwrap();
        let songs = load_more(&api, &wave, "ym:track:7").await.unwrap();
        assert_eq!(songs.iter().map(|t| t.uri.as_str()).collect::<Vec<_>>(), ["ym:track:8"]);
        let seen = seen.join().unwrap();
        assert!(seen[0].starts_with("POST /rotor/station/track:7/feedback") && seen[0].contains("radioStarted"));
        assert!(seen[1].starts_with("GET /rotor/station/track:7/tracks?settings2=true&queue=7 "), "{}", seen[1]);
    }
}
