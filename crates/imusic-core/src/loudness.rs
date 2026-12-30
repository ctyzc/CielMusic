//! How loud songs are, and what they are turned down by so that all of them sound alike.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

/// How loud songs are played. 
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum VolumeLevel {
    Loud,
    #[default]
    Normal,
    Quiet,
}

impl VolumeLevel {
    /// From loud to quiet.
    pub const ALL: [Self; 3] = [Self::Loud, Self::Normal, Self::Quiet];

    /// In LUFS.
    pub fn level(self) -> f32 {
        match self {
            Self::Loud => -11.,
            Self::Normal => -14.,
            Self::Quiet => -19.,
        }
    }

    /// How far below full scale the peaks of most songs are at this level, in dB.
    pub fn room(self) -> f32 {
        Loudness::TYPICAL.level - self.level()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Loudness {
    /// Integrated loudness in LUFS.
    pub level: f32,
    /// The highest peak in dB.
    pub peak: f32,
}

impl Loudness {
    /// A song of today, for one that nothing is known about yet.
    pub const TYPICAL: Self = Self { level: -8., peak: 0. };
    /// The same for a podcast.
    pub const SPEECH: Self = Self { level: -14., peak: 0. };

    /// `None` for silence and damaged numbers, which say nothing about how loud a song is.
    pub fn new(level: f32, peak: f32) -> Option<Self> {
        ((-60. ..10.).contains(&level) && (-60. ..20.).contains(&peak)).then_some(Self { level, peak })
    }

    /// What to multiply the samples by. A quiet song is raised as far as its peaks leave room,
    /// and further only for [`VolumeLevel::Loud`], where the limiter takes care of them.
    pub fn gain(self, wanted: VolumeLevel) -> f32 {
        let room = match wanted {
            VolumeLevel::Loud => 12.,
            _ => (-1. - self.peak).max(0.),
        };
        10f32.powf((wanted.level() - self.level).min(room) / 20.)
    }

}

/// A song on its own, and the whole album it is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SongLoudness {
    pub song: Loudness,
    pub album: Option<Loudness>,
}

impl SongLoudness {
    fn write(&self, uri: &str) -> String {
        let mut line = format!("{uri}\t{:.2}\t{:.2}", self.song.level, self.song.peak);
        if let Some(album) = self.album {
            line += &format!("\t{:.2}\t{:.2}", album.level, album.peak)
        }
        line + "\n"
    }

    fn read(line: &str) -> Option<(&str, Self)> {
        let mut parts = line.split('\t');
        let uri = parts.next().filter(|uri| !uri.is_empty())?;
        let mut next = || Loudness::new(parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
        Some((uri, Self { song: next()?, album: next() }))
    }
}

/// More lines than this are cut down to half of them.
const MOST: usize = 20_000;

/// What is known about the songs in a cache folder, for everyone in this process who opens it.
pub struct Levels {
    path: PathBuf,
    known: Mutex<HashMap<String, SongLoudness>>,
    serial: AtomicU64,
}

impl Levels {
    pub(crate) fn of(dir: &Path) -> Arc<Self> {
        static OPEN: OnceLock<Mutex<HashMap<PathBuf, Arc<Levels>>>> = OnceLock::new();
        let mut open = OPEN.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
        open.entry(dir.into()).or_insert_with(|| Arc::new(Self::read(dir.join("loudness.tsv")))).clone()
    }

    fn read(path: PathBuf) -> Self {
        let text = fs::read(&path).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
        let count = text.lines().count();
        let lines = || text.lines().skip(if count > MOST { count - MOST / 2 } else { 0 });
        if count > MOST {
            let _ = fs::write(&path, lines().map(|l| format!("{l}\n")).collect::<String>());
        }
        // What was noted last counts.
        let known = lines().filter_map(SongLoudness::read).map(|(uri, l)| (uri.to_owned(), l)).collect();
        Self { path, known: Mutex::new(known), serial: AtomicU64::new(0) }
    }

    pub fn get(&self, uri: &str) -> Option<SongLoudness> {
        self.known.lock().unwrap_or_else(|e| e.into_inner()).get(uri).copied()
    }

    pub fn note(&self, uri: &str, loudness: SongLoudness) {
        let mut known = self.known.lock().unwrap_or_else(|e| e.into_inner());
        if uri.contains(['\t', '\n', '\r']) || known.insert(uri.into(), loudness) == Some(loudness) {
            return;
        }
        self.serial.fetch_add(1, Ordering::Release);
        let _ = self.path.parent().map(fs::create_dir_all);
        if let Ok(mut file) = fs::File::options().append(true).create(true).open(&self.path) {
            let _ = file.write_all(loudness.write(uri).as_bytes());
        }
    }

    /// Goes up with every note.
    pub fn serial(&self) -> u64 {
        self.serial.load(Ordering::Acquire)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn loud_songs_go_down_and_quiet_ones_up_as_far_as_they_can() {
        let db = |level, peak, wanted| 20. * Loudness { level, peak }.gain(wanted).log10();
        assert!(close(db(-8., 0.5, VolumeLevel::Normal), -6.));
        assert!(close(db(-8., 0.5, VolumeLevel::Quiet), -11.));
        assert!(close(db(-8., 0.5, VolumeLevel::Loud), -3.));
        // Room for 4 dB, for nothing, and none needed as the limiter is there.
        assert!(close(db(-23., -5., VolumeLevel::Normal), 4.));
        assert!(close(db(-23., -0.2, VolumeLevel::Normal), 0.));
        assert!(close(db(-16., -0.2, VolumeLevel::Loud), 5.));
        assert!(close(db(-40., -0.2, VolumeLevel::Loud), 12.));
    }

    #[test]
    fn what_is_known_outlives_the_program() {
        let dir = std::env::temp_dir().join(format!("imusic-loudness-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let song = |level| SongLoudness { song: Loudness { level, peak: -0.5 }, album: None };
        let both = SongLoudness { album: Some(Loudness { level: -7.25, peak: 1.5 }), ..song(-9.) };
        let levels = Levels::of(&dir);
        assert!(Arc::ptr_eq(&levels, &Levels::of(&dir)) && levels.get("a").is_none());
        levels.note("a", song(-5.));
        levels.note("b", both);
        levels.note("b", both);
        levels.note("a", song(-6.5));
        levels.note("bad\tname", song(-6.5));
        assert_eq!(levels.serial(), 3);
        let path = dir.join("loudness.tsv");
        let again = Levels::read(path.clone());
        assert_eq!((again.get("a"), again.get("b")), (Some(song(-6.5)), Some(both)));
        // A cut line at the end, and far too many of them.
        let many: String = (0..MOST + 1).map(|n| song(-7.).write(&format!("s{n}"))).collect();
        fs::write(&path, many + "cut\t-7").unwrap();
        let again = Levels::read(path.clone());
        assert!(again.get("s0").is_none() && again.get("cut").is_none());
        assert_eq!(again.get(&format!("s{MOST}")), Some(song(-7.)));
        assert_eq!(fs::read_to_string(&path).unwrap().lines().count(), MOST / 2);
        let _ = fs::remove_dir_all(&dir);
    }
}
