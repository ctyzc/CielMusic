//! Local user data that lives outside the cache:
//! an offline/UI cache of Liked Songs and UI/player preferences under
//! `%LOCALAPPDATA%\imusic` on Windows, `~/Library/Application Support/imusic`
//! on macOS and `~/.local/share/imusic` on Linux.
//! The authoritative server-side Liked Songs
//! collection is fetched through `catalog::load_liked_songs_for` and
//! modified through `actions`.

use crate::catalog::Track;
use crate::error::ApiError;
use crate::local_files::{same_path, within};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

/// What a copy built for oneself is called, from `IMUSIC_OWN_NAME` at compile time. It keeps its
/// files and keys apart from those of CielMusic, and does not replace itself with a release of it.
pub const OWN_NAME: Option<&str> = option_env!("IMUSIC_OWN_NAME");

pub fn data_dir() -> PathBuf {
    #[cfg(windows)]
    {
        let local = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
        PathBuf::from(local).join("imusic")
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            if !home.is_empty() {
                return PathBuf::from(home)
                    .join("Library")
                    .join("Application Support")
                    .join(OWN_NAME.unwrap_or("imusic"));
            }
        }
        PathBuf::from(".imusic")
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
            // The specification has a relative path ignored.
            if Path::new(&xdg).is_absolute() {
                return PathBuf::from(xdg).join("imusic");
            }
        }
        if let Ok(home) = std::env::var("HOME") {
            if !home.is_empty() {
                return PathBuf::from(home).join(".local").join("share").join("imusic");
            }
        }
        PathBuf::from(".imusic")
    }
}

/// Persistent 40-char hex device id shared by client-token and Connect.
pub fn stable_device_id() -> String {
    static ID: OnceLock<String> = OnceLock::new();
    ID.get_or_init(|| {
        let path = data_dir().join("device_id");
        if let Ok(raw) = fs::read_to_string(&path) {
            let id = raw.trim().to_ascii_lowercase();
            if id.len() == 40 && id.bytes().all(|b| b.is_ascii_hexdigit()) {
                return id;
            }
        }
        use ring::rand::{SecureRandom, SystemRandom};
        let mut bytes = [0u8; 20];
        let _ = SystemRandom::new().fill(&mut bytes);
        let id: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        let _ = fs::create_dir_all(data_dir());
        let _ = fs::write(&path, &id);
        id
    })
    .clone()
}

pub fn liked_path() -> PathBuf {
    data_dir().join("liked.json")
}

pub fn load_liked_from(path: &Path) -> Vec<Track> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

/// Loads the locally persisted Liked Songs collection (newest first).
pub fn load_liked() -> Vec<Track> {
    load_liked_from(&liked_path())
}

pub fn save_liked_to(path: &Path, tracks: &[Track]) -> Result<(), ApiError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let bytes = serde_json::to_vec_pretty(tracks)?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

pub fn save_liked(tracks: &[Track]) {
    let _ = save_liked_to(&liked_path(), tracks);
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    /// Place of the volume slider, 0.0..=1.0.
    pub volume: f32,
    /// Up to 0.2.1 the slider multiplied the sound directly. Then it was the third power for a while.
    #[serde(default)]
    pub volume_curve: bool,
    /// The slider goes in even steps of decibels.
    #[serde(default)]
    pub volume_steps: bool,
    pub shuffle: bool,
    /// Similar songs are mixed into what is shuffled.
    pub smart_shuffle: bool,
    /// "off" | "context" | "track"
    pub repeat: String,
    pub auto_advance: bool,
    /// Similar songs go on after the last one of what was played.
    pub autoplay: bool,
    /// Maximum size of the decrypted audio cache in MiB.
    pub audio_cache_limit_mb: u64,
    pub last_context_uri: String,
    pub last_context_label: String,
    pub last_track_uri: String,
    pub last_position_ms: u64,
    /// Account that owns the saved playback snapshot; empty for older prefs.
    pub last_account: String,
    /// Folders scanned for local audio files.
    #[serde(default)]
    pub local_folders: Vec<String>,
    /// Single audio files outside of these folders.
    #[serde(default)]
    pub local_files: Vec<String>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            volume: 0.9,
            volume_curve: true,
            volume_steps: true,
            shuffle: false,
            smart_shuffle: false,
            repeat: "off".into(),
            auto_advance: true,
            autoplay: true,
            audio_cache_limit_mb: 512,
            last_context_uri: String::new(),
            last_context_label: String::new(),
            last_track_uri: String::new(),
            last_position_ms: 0,
            last_account: String::new(),
            local_folders: Vec::new(),
            local_files: Vec::new(),
        }
    }
}

impl Preferences {
    /// Moves a volume from an older slider to the place where it sounds as loud as it did. Returns how
    /// others from then are moved, or `None` when that is done.
    pub fn move_volume(&mut self) -> Option<impl Fn(f32) -> f32> {
        if std::mem::replace(&mut self.volume_steps, true) {
            return None;
        }
        let power = if std::mem::replace(&mut self.volume_curve, true) { 3. } else { 1. };
        let moved = move |old: f32| if old > 0. { (1. + 0.4 * power * old.min(1.).log10()).max(0.01) } else { 0. };
        self.volume = moved(self.volume);
        Some(moved)
    }

    /// Notes one audio file. `false` when it is known, or a folder has it anyway. The scan of a
    /// folder passes over links.
    pub fn add_local_file(&mut self, path: &Path) -> bool {
        let known = !path.is_symlink() && self.local_folders.iter().any(|f| within(path, Path::new(f)))
            || self.local_files.iter().any(|f| same_path(Path::new(f), path));
        if !known {
            self.local_files.push(path.to_string_lossy().into_owned())
        }
        !known
    }

    /// Notes a folder, which takes over the single files in it.
    pub fn add_local_folder(&mut self, path: String) -> bool {
        self.local_files.retain(|f| !within(Path::new(f), Path::new(&path)) || Path::new(f).is_symlink());
        let known = self.local_folders.iter().any(|x| same_path(Path::new(x), Path::new(&path)));
        if !known {
            self.local_folders.push(path)
        }
        !known
    }
}

const PREFERENCES: &str = "prefs.json";

/// Settings files that are there but could not be read.
static UNREAD: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Reads a settings file, `None` when there is none. A virus scanner or a backup may hold it for a
/// moment, so a failed read is repeated. While it keeps failing, [`write_settings`] refuses to put
/// defaults in its place.
pub fn read_settings(path: &Path) -> Option<Vec<u8>> {
    let mut tries = 0;
    let read = loop {
        match fs::read(path) {
            Err(e) if e.kind() != ErrorKind::NotFound && tries < 4 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(50))
            }
            read => break read,
        }
    };
    let mut unread = UNREAD.lock().unwrap_or_else(|e| e.into_inner());
    unread.retain(|p| p != path);
    if let Err(e) = &read {
        if e.kind() != ErrorKind::NotFound {
            eprintln!("{} is left alone: {e}", path.display());
            unread.push(path.into())
        }
    }
    read.ok()
}

/// Replaces a settings file in one step.
pub fn write_settings(path: &Path, bytes: &[u8]) -> Result<(), ApiError> {
    if UNREAD.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|p| p == path) {
        return Err(std::io::Error::other("the settings could not be read").into());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, bytes)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

/// Что в `prefs.json` относится к аккаунту, а не к программе.
const OWN_PREFERENCES: &[&str] = &["last_context_uri", "last_context_label", "last_track_uri", "last_position_ms", "last_account"];

type Fields = serde_json::Map<String, serde_json::Value>;

/// Настройки `name`: общие из папки программы, а поля `own` из папки аккаунта, если она у него своя.
pub fn read_settings_of(folder: &Path, name: &str, own: &[&str]) -> Option<Vec<u8>> {
    read_split(&data_dir(), folder, name, own)
}
pub fn write_settings_of(folder: &Path, name: &str, own: &[&str], bytes: &[u8]) -> Result<(), ApiError> {
    write_split(&data_dir(), folder, name, own, bytes)
}

fn read_split(root: &Path, folder: &Path, name: &str, own: &[&str]) -> Option<Vec<u8>> {
    let shared = read_settings(&root.join(name));
    if folder == root {
        return shared;
    }
    let mine = read_settings(&folder.join(name)).and_then(|b| serde_json::from_slice::<Fields>(&b).ok());
    let mut all = match &shared {
        Some(bytes) => match serde_json::from_slice::<Fields>(bytes) {
            Ok(all) => all,
            // Испорченное сохранит в стороне тот, кто спросил.
            Err(_) => return shared,
        },
        None if mine.is_none() => return None,
        None => Fields::new(),
    };
    all.retain(|k, _| !own.contains(&k.as_str()));
    all.extend(mine.into_iter().flatten().filter(|(k, _)| own.contains(&k.as_str())));
    serde_json::to_vec(&all).ok()
}

fn write_split(root: &Path, folder: &Path, name: &str, own: &[&str], bytes: &[u8]) -> Result<(), ApiError> {
    let path = root.join(name);
    if folder == root {
        return write_settings(&path, bytes);
    }
    let (mine, mut shared): (Fields, Fields) = serde_json::from_slice::<Fields>(bytes)?.into_iter().partition(|(k, _)| own.contains(&k.as_str()));
    // Поля первого аккаунта лежат вместе с общими и остаются какими были.
    match fs::read(&path) {
        Ok(old) => {
            let old: Fields = serde_json::from_slice(&old).unwrap_or_default();
            shared.extend(old.into_iter().filter(|(k, _)| own.contains(&k.as_str())))
        }
        Err(e) if e.kind() == ErrorKind::NotFound => (),
        Err(e) => return Err(e.into()),
    }
    write_settings(&folder.join(name), &serde_json::to_vec(&mine)?)?;
    write_settings(&path, &serde_json::to_vec_pretty(&shared)?)
}

pub fn load_preferences_from(path: &Path) -> Preferences {
    read_preferences(read_settings(path), path)
}

fn read_preferences(bytes: Option<Vec<u8>>, path: &Path) -> Preferences {
    let Some(bytes) = bytes else {
        return Preferences::default();
    };
    serde_json::from_slice(&bytes).unwrap_or_else(|_| {
        let _ = fs::write(path.with_extension("json.bak"), &bytes);
        Preferences::default()
    })
}

pub fn load_preferences(folder: &Path) -> Preferences {
    read_preferences(read_settings_of(folder, PREFERENCES, OWN_PREFERENCES), &data_dir().join(PREFERENCES))
}

pub fn save_preferences_to(path: &Path, prefs: &Preferences) -> Result<(), ApiError> {
    write_settings(path, &serde_json::to_vec_pretty(prefs)?)
}

pub fn save_preferences(folder: &Path, prefs: &Preferences) -> Result<(), ApiError> {
    write_settings_of(folder, PREFERENCES, OWN_PREFERENCES, &serde_json::to_vec_pretty(prefs)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Track;

    #[test]
    fn an_old_volume_moves_to_where_it_sounds_the_same() {
        // 20 dB below full are at 0.6 now, 60 are off the slider, and silence stays.
        for (text, wanted, others) in [
            (r#"{"volume": 0.1}"#, 0.6, [(1., 1.), (0.01, 0.2), (0., 0.)]),
            (r#"{"volume": 0.4641589, "volume_curve": true}"#, 0.6, [(1., 1.), (0.1, 0.01), (0., 0.)]),
        ] {
            let mut old: Preferences = serde_json::from_str(text).unwrap();
            let moved = old.move_volume().unwrap();
            assert!((old.volume - wanted).abs() < 1e-5, "{text}: {}", old.volume);
            for (from, to) in others {
                assert!((moved(from) - to).abs() < 1e-5, "{text}: {from} to {}", moved(from));
            }
            assert!(old.move_volume().is_none() && (old.volume - wanted).abs() < 1e-5);
            let mut again: Preferences = serde_json::from_str(&serde_json::to_string(&old).unwrap()).unwrap();
            assert!(again.move_volume().is_none());
        }
        assert!(Preferences::default().move_volume().is_none());
    }

    #[test]
    fn a_folder_takes_over_its_single_files() {
        let mut prefs = Preferences::default();
        assert!(prefs.add_local_folder("/music".into()));
        assert!(!prefs.add_local_file(Path::new("/music/a.mp3")));
        assert!(prefs.add_local_file(Path::new("/other/b.mp3")));
        assert!(!prefs.add_local_file(Path::new("/other/b.mp3")));
        assert!(prefs.add_local_file(Path::new("/others/c.mp3")));
        assert!(prefs.add_local_folder("/other".into()));
        assert_eq!(prefs.local_files, ["/others/c.mp3"]);
        assert!(!prefs.add_local_folder("/other".into()));
        assert_eq!(prefs.local_folders, ["/music", "/other"]);
    }

    #[test]
    fn a_folder_in_other_letters_is_added_where_it_is_another() {
        let dir = std::env::temp_dir().join(format!("imusic-case-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("Rock")).unwrap();
        let path = |name: &str| dir.join(name).to_string_lossy().into_owned();
        let mut prefs = Preferences::default();
        assert!(prefs.add_local_folder(path("Rock")));
        // Fails where the first one is found under this name too.
        let another = fs::create_dir(dir.join("rock")).is_ok();
        assert_eq!(prefs.add_local_folder(path("rock")), another);

        // So are the files in them.
        for name in ["Rock", "rock"] {
            fs::write(dir.join(name).join("One.mp3"), b"").unwrap();
        }
        let mut prefs = Preferences::default();
        assert!(prefs.add_local_file(&dir.join("Rock").join("One.mp3")));
        assert_eq!(prefs.add_local_file(&dir.join("rock").join("One.mp3")), another);
        assert!(prefs.add_local_folder(path("rock")));
        assert_eq!(prefs.local_files.len(), another as usize);
        assert!(!prefs.add_local_file(&dir.join("Rock").join("One.mp3")));
        assert!(!prefs.add_local_file(&dir.join("rock").join("Two.mp3")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_does_not_take_over_a_link() {
        let dir = std::env::temp_dir().join(format!("imusic-link-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let link = dir.join("a.wav");
        std::os::unix::fs::symlink("/elsewhere/a.wav", &link).unwrap();
        let mut prefs = Preferences::default();
        assert!(prefs.add_local_file(&link));
        assert!(prefs.add_local_folder(dir.to_string_lossy().into()));
        assert_eq!(prefs.local_files.len(), 1);
        prefs.local_files.clear();
        assert!(prefs.add_local_file(&link));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn liked_roundtrip_and_missing_file() {
        let dir = std::env::temp_dir().join(format!("imusic-liked-test-{}", std::process::id()));
        let path = dir.join("liked.json");
        let _ = fs::remove_dir_all(&dir);
        assert!(load_liked_from(&path).is_empty());
        let tracks = vec![Track {
            uri: "ym:track:a".into(),
            title: "A".into(),
            playable: true,
            ..Default::default()
        }];
        save_liked_to(&path, &tracks).unwrap();
        let loaded = load_liked_from(&path);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].uri, "ym:track:a");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_that_cannot_be_read_are_not_replaced() {
        let dir = std::env::temp_dir().join(format!("imusic-unread-test-{}", std::process::id()));
        let path = dir.join("prefs.json");
        let _ = fs::remove_dir_all(&dir);
        assert!(read_settings(&path).is_none());
        write_settings(&path, b"first").unwrap();

        // Reading a folder fails on every system, and not because nothing is there.
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        assert_eq!(load_preferences_from(&path).volume, Preferences::default().volume);
        // The file can be read again, but what is in memory did not come from it.
        fs::remove_dir(&path).unwrap();
        fs::write(&path, "kept").unwrap();
        assert!(save_preferences_to(&path, &Preferences::default()).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"kept");

        // Damaged settings are copied before they are replaced.
        load_preferences_from(&path);
        save_preferences_to(&path, &Preferences::default()).unwrap();
        assert_eq!(fs::read(path.with_extension("json.bak")).unwrap(), b"kept");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn preferences_roundtrip() {
        let dir = std::env::temp_dir().join(format!("imusic-prefs-test-{}", std::process::id()));
        let path = dir.join("prefs.json");
        let _ = fs::remove_dir_all(&dir);
        let mut p = Preferences::default();
        p.volume = 0.42;
        p.shuffle = true;
        p.smart_shuffle = true;
        p.repeat = "track".into();
        save_preferences_to(&path, &p).unwrap();
        let loaded = load_preferences_from(&path);
        assert!((loaded.volume - 0.42).abs() < 1e-6);
        assert!(loaded.shuffle && loaded.smart_shuffle);
        assert_eq!(loaded.repeat, "track");
        p.last_account = "listener".into();
        p.last_track_uri = "ym:track:test".into();
        save_preferences_to(&path, &p).unwrap();
        let loaded = load_preferences_from(&path);
        assert_eq!(loaded.last_account, "listener");
        assert_eq!(loaded.last_track_uri, "ym:track:test");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn accounts_share_the_settings_but_not_where_they_were() {
        let root = std::env::temp_dir().join(format!("imusic-split-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let second = root.join("accounts").join("yandex-2");
        let own = &["last"];
        let read = |folder: &Path| read_split(&root, folder, "a.json", own).map(|b| serde_json::from_slice::<serde_json::Value>(&b).unwrap());
        let write = |folder: &Path, v: serde_json::Value| write_split(&root, folder, "a.json", own, v.to_string().as_bytes()).unwrap();
        assert!(read(&second).is_none());
        write(&root, serde_json::json!({"volume": 0.4, "last": "first"}));
        assert_eq!(read(&second).unwrap(), serde_json::json!({"volume": 0.4}), "nothing of the first one");
        write(&second, serde_json::json!({"volume": 0.7, "last": "second"}));
        assert_eq!(read(&root).unwrap(), serde_json::json!({"volume": 0.7, "last": "first"}));
        assert_eq!(read(&second).unwrap(), serde_json::json!({"volume": 0.7, "last": "second"}));
        write(&root, serde_json::json!({"volume": 0.1, "last": "later"}));
        assert_eq!(read(&second).unwrap(), serde_json::json!({"volume": 0.1, "last": "second"}));

        // What the first one has there is not lost while it cannot be read.
        fs::remove_file(root.join("a.json")).unwrap();
        fs::create_dir(root.join("a.json")).unwrap();
        assert!(write_split(&root, &second, "a.json", own, b"{}").is_err());
        let _ = fs::remove_dir_all(&root);
    }
}
