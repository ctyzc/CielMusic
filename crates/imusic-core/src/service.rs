//! Откуда музыка. У каждого сервиса свой вход и свой набор возможностей.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Service {
    #[default]
    Yandex,
    SoundCloud,
    Spotify,
}

impl Service {
    pub const ALL: [Self; 3] = [Self::Yandex, Self::SoundCloud, Self::Spotify];

    /// Имя в файлах и номерах аккаунтов. Не менять: по нему находят сохранённое.
    pub fn key(self) -> &'static str {
        match self {
            Self::Yandex => "yandex",
            Self::SoundCloud => "soundcloud",
            Self::Spotify => "spotify",
        }
    }
    /// Имя для человека, по-английски.
    pub fn name(self) -> &'static str {
        match self {
            Self::Yandex => "Yandex Music",
            Self::SoundCloud => "SoundCloud",
            Self::Spotify => "Spotify",
        }
    }
    /// Можно ли в него войти. Остальные выбор показывает, но не открывает.
    pub fn ready(self) -> bool {
        self == Self::Yandex
    }
    /// Бесконечный поток под слушателя: «Моя волна».
    pub fn has_wave(self) -> bool {
        self == Self::Yandex
    }
    /// Можно ли попросить больше не предлагать трек.
    pub fn has_dislikes(self) -> bool {
        self == Self::Yandex
    }
}

#[test]
fn a_service_keeps_its_name_in_files() {
    for s in Service::ALL {
        assert_eq!(serde_json::to_string(&s).unwrap(), format!("{:?}", s.key()));
    }
}
