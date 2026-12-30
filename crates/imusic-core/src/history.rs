//! Прослушанное на этом компьютере: для «Недавнего» и статистики. Наружу не уходит.

use crate::catalog::Track;
use crate::user_data::data_dir;
use serde::{Deserialize, Serialize};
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

/// Новые первыми.
pub fn load() -> Vec<Played> {
    load_from(&data_dir().join("history.json"))
}
pub fn add(played: Played) {
    add_to(&data_dir().join("history.json"), played)
}
pub fn clear() -> std::io::Result<()> {
    let _writing = WRITING.lock();
    match std::fs::remove_file(data_dir().join("history.json")) {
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
}
