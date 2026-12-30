//! Кто вошёл. Токен Яндекса живёт около года и сам не обновляется.

use crate::accounts::{self, Account};
use crate::cache::AudioCache;
use crate::error::ApiError;
use crate::login;
use crate::service::Service;
use crate::user_data::data_dir;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone)]
pub struct AuthSession(Arc<Inner>);
struct Inner {
    service: Service,
    token: String,
    uid: String,
    folder: PathBuf,
}

/// Токен не должен попасть в журнал вместе с тем, что его держит.
impl std::fmt::Debug for AuthSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AuthSession(<redacted>)")
    }
}

impl AuthSession {
    pub fn with_token(token: &str) -> Self {
        Self::of(token, "")
    }

    pub fn of(token: &str, uid: &str) -> Self {
        Self::in_folder(&Account { access_token: token.into(), uid: uid.into(), ..Default::default() }, data_dir())
    }

    pub fn in_folder(account: &Account, folder: PathBuf) -> Self {
        Self(Arc::new(Inner { service: account.service, token: account.access_token.clone(), uid: account.uid.clone(), folder }))
    }

    /// Открытый аккаунт. Сеть нужна, только чтобы узнать, что вход отозвали: без неё играет скачанное.
    pub async fn from_default() -> Result<Self, ApiError> {
        if let Ok(token) = std::env::var("IMUSIC_TOKEN") {
            return Ok(Self::of(&token, "1"));
        }
        let open = || {
            let store = accounts::store();
            let account = store.active()?;
            let folder = store.folder(&account);
            Some((account, folder))
        };
        let (account, folder) = tokio::task::spawn_blocking(open).await.ok().flatten().ok_or(ApiError::MissingToken)?;
        match login::check(&account).await {
            Err(e) if e.is_signed_out() => Err(e),
            _ => Ok(Self::in_folder(&account, folder)),
        }
    }

    pub(crate) fn token(&self) -> &str {
        &self.0.token
    }

    pub fn service(&self) -> Service {
        self.0.service
    }

    pub fn uid(&self) -> &str {
        &self.0.uid
    }

    /// Имя аккаунта в [`crate::accounts`].
    pub fn id(&self) -> String {
        format!("{}:{}", self.0.service.key(), self.0.uid)
    }

    /// Где лежат очередь, история и скачанное этого аккаунта.
    pub fn folder(&self) -> &Path {
        &self.0.folder
    }

    /// Кэш общий, а скачанное у каждого своё: иначе один аккаунт удалил бы файлы другого как лишние.
    pub fn audio_cache(&self) -> AudioCache {
        let cache = AudioCache::default_dir();
        if accounts::is_home(self.folder()) { cache } else { cache.with_pins(self.folder().join("pinned")) }
    }

    /// Имя, под которым интерфейс помнит, чьи это настройки.
    pub fn username(&self) -> Option<String> {
        Some(self.0.uid.clone()).filter(|u| !u.is_empty())
    }
}
