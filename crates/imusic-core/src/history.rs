//! Прослушанное на этом компьютере: для «Недавнего» и статистики. Наружу не уходит.

use crate::catalog::{ArtistRef, ImageSet, Track};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

/// Старые записи после этого числа уходят.
const KEPT: usize = 5_000;
static WRITING: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Played {
    pub track: Track,
    #[serde(default)]
    pub context: String,
    #[serde(default)]
    pub label: String,
    /// Начало, в миллисекундах с 1970 года.
    pub at: u64,
    pub played_ms: u64,
}

/// Из папки аккаунта, новые первыми.
pub fn load(folder: &Path) -> Vec<Played> {
    load_from(&folder.join("history.json"))
}
pub fn add(folder: &Path, played: Played) {
    add_to(&folder.join("history.json"), played)
}
pub fn clear(folder: &Path) -> std::io::Result<()> {
    let _writing = WRITING.lock();
    match std::fs::remove_file(folder.join("history.json")) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

fn load_from(path: &Path) -> Vec<Played> {
    std::fs::read(path).ok().and_then(|raw| serde_json::from_slice(&raw).ok()).unwrap_or_default()
}
fn add_to(path: &Path, played: Played) {
    let _writing = WRITING.lock();
    let mut all = load_from(path);
    all.insert(0, played);
    all.truncate(KEPT);
    let new = path.with_extension("new");
    let _ = path.parent().map(std::fs::create_dir_all);
    // Подмена готовым файлом: прерванная запись не портит старый.
    if serde_json::to_vec(&all).is_ok_and(|raw| std::fs::write(&new, raw).is_ok()) {
        let _ = std::fs::rename(&new, path);
    }
}

const DAY: u64 = 86_400_000;
/// Дни, за которые считается статистика: неделя, месяц, год и всё время.
pub const PERIODS: [Option<u64>; 4] = [Some(7), Some(30), Some(365), None];

#[derive(Clone, Debug, Default)]
pub struct Summary {
    pub plays: u64,
    pub ms: u64,
    pub tracks: usize,
    pub artists: usize,
    /// Начало дня или месяца, в миллисекундах с 1970 года, и сколько раз тогда что-то играло.
    pub bars: Vec<(u64, u64)>,
    pub top_tracks: Vec<(Track, u64)>,
    /// С обложкой одной из песен: у артиста из ответа о песне своей картинки нет.
    pub top_artists: Vec<(ArtistRef, ImageSet, u64)>,
}

/// Месяцы с марта нулевого года, как в алгоритме Говарда Хиннанта, для дня с 1970 года.
fn month_of(day: u64) -> u64 {
    let z = day + 719_468;
    let (era, doe) = (z / 146_097, z % 146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    (era * 400 + yoe) * 12 + (5 * doy + 2) / 153
}

/// Что прослушано за последние `days` дней, вместе с сегодняшним. Дни считаются по UTC, как в «Недавнем».
pub fn summary(all: &[Played], days: Option<u64>, now: u64) -> Summary {
    const TOP: usize = 12;
    let today = now / DAY;
    let first = days.map(|n| (today + 1).saturating_sub(n));
    let all: Vec<_> = all.iter().filter(|p| first.is_none_or(|d| p.at / DAY >= d)).collect();
    let mut out = Summary { plays: all.len() as u64, ..Default::default() };
    let mut tracks: HashMap<&str, (&Track, u64, u64)> = HashMap::new();
    let mut artists: HashMap<&str, (&ArtistRef, &ImageSet, u64, u64)> = HashMap::new();
    let mut slots: HashMap<u64, u64> = HashMap::new();
    let monthly = days.is_none_or(|n| n > 31);
    for p in &all {
        // У старых записей времени нет.
        let ms = if p.played_ms == 0 { p.track.duration_ms } else { p.played_ms };
        out.ms += ms;
        let t = tracks.entry(&p.track.uri).or_insert((&p.track, 0, 0));
        (t.1, t.2) = (t.1 + 1, t.2 + ms);
        for a in p.track.artists.iter().filter(|a| !a.name.is_empty()) {
            let key = if a.uri.is_empty() { &a.name } else { &a.uri };
            let a = artists.entry(key).or_insert((a, &p.track.art, 0, 0));
            (a.2, a.3) = (a.2 + 1, a.3 + ms)
        }
        let day = p.at / DAY;
        *slots.entry(if monthly { month_of(day) } else { day }).or_default() += 1;
    }
    (out.tracks, out.artists) = (tracks.len(), artists.len());
    let mut top: Vec<_> = tracks.into_values().collect();
    top.sort_by(|a, b| (b.1, b.2, &a.0.uri).cmp(&(a.1, a.2, &b.0.uri)));
    out.top_tracks = top.into_iter().take(TOP).map(|(t, n, _)| (t.clone(), n)).collect();
    let mut top: Vec<_> = artists.into_values().collect();
    top.sort_by(|a, b| (b.2, b.3, &a.0.name).cmp(&(a.2, a.3, &b.0.name)));
    out.top_artists = top.into_iter().take(TOP).map(|(a, art, n, _)| (a.clone(), art.clone(), n)).collect();
    // Пустые дни и месяцы тоже видны.
    let oldest = all.iter().map(|p| p.at / DAY).min().unwrap_or(today);
    let count = |slot| slots.get(&slot).copied().unwrap_or(0);
    if monthly {
        let last = month_of(today);
        let from = if days.is_some() { last.saturating_sub(11) } else { month_of(oldest).clamp(last.saturating_sub(23), last.saturating_sub(5)) };
        // Первый день каждого месяца, от сегодняшнего назад.
        let mut starts: Vec<(u64, u64)> = Vec::new();
        for day in (0..=today).rev() {
            let m = month_of(day);
            if m < from {
                break;
            }
            match starts.last_mut() {
                Some(l) if l.0 == m => l.1 = day,
                _ => starts.push((m, day)),
            }
        }
        out.bars = starts.into_iter().rev().map(|(m, day)| (day * DAY, count(m))).collect();
    } else {
        out.bars = (first.unwrap_or(oldest)..=today).map(|d| (d * DAY, count(d))).collect();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_comes_first() {
        let path = std::env::temp_dir().join(format!("imusic-history-{}/history.json", std::process::id()));
        for n in 0..3 {
            add_to(&path, Played { track: Track { uri: format!("ym:track:{n}"), ..Default::default() }, context: String::new(), label: String::new(), at: n, played_ms: 1 })
        }
        assert_eq!(load_from(&path).iter().map(|p| p.at).collect::<Vec<_>>(), [2, 1, 0]);
        std::fs::write(&path, "broken").unwrap();
        assert!(load_from(&path).is_empty());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_summary_counts_what_was_played() {
        let track = |n: u32, artist: &str| Track {
            uri: format!("ym:track:{n}"),
            duration_ms: 200_000,
            artists: vec![ArtistRef { uri: format!("ym:artist:{artist}"), name: artist.into() }],
            ..Default::default()
        };
        // 30 декабря 2026 года, полдень.
        let now = 20_817 * DAY + DAY / 2;
        let played = |n, artist, days: u64, ms| Played { track: track(n, artist), context: String::new(), label: String::new(), at: now - days * DAY, played_ms: ms };
        let all = [played(1, "a", 0, 60_000), played(2, "b", 0, 0), played(1, "a", 6, 60_000), played(3, "a", 7, 1000), played(4, "c", 40, 1000), played(5, "d", 400, 1000)];
        let week = summary(&all, PERIODS[0], now);
        assert_eq!((week.plays, week.ms, week.tracks, week.artists), (3, 320_000, 2, 2));
        assert_eq!(week.bars.iter().map(|b| b.1).collect::<Vec<_>>(), [1, 0, 0, 0, 0, 0, 2]);
        assert_eq!((week.top_tracks[0].0.uri.as_str(), week.top_tracks[0].1, week.top_artists[0].0.name.as_str()), ("ym:track:1", 2, "a"));
        assert_eq!(summary(&all, PERIODS[1], now).bars.len(), 30);
        let year = summary(&all, PERIODS[2], now);
        assert_eq!((year.plays, year.bars.len(), year.bars[11], year.bars[10].1), (5, 12, (20_788 * DAY, 4), 1));
        let ever = summary(&all, PERIODS[3], now);
        assert_eq!((ever.plays, ever.bars.len(), ever.bars[0].1), (6, 14, 1));
        assert_eq!(summary(&[], PERIODS[3], now).bars.len(), 6);
    }
}
