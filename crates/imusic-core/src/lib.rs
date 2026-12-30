//! Всё, что не рисует и не играет: вход, запросы к Яндекс Музыке, кэш, тексты песен, файлы на диске.

pub mod accounts;
pub mod actions;
pub mod audio;
pub mod auth;
pub mod cache;
pub mod catalog;
pub mod client;
pub mod downloads;
pub mod error;
pub mod genius;
pub mod history;
pub mod local_files;
pub mod login;
pub mod loudness;
pub mod lyrics;
mod lyrics_timing;
pub mod mix;
pub mod proxy;
pub mod readings;
pub mod service;
pub mod user_data;
pub mod wave;
mod yandex;

pub use audio::Streams;
pub use auth::AuthSession;
pub use cache::AudioCache;
pub use client::ApiClient;
pub use error::ApiError;
pub use service::Service;
pub use loudness::{Loudness, SongLoudness, VolumeLevel};
