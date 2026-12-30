//! Кто вошёл. Токен Яндекса живёт около года и сам не обновляется.

use crate::error::ApiError;
use crate::login;
use std::sync::Arc;

#[derive(Clone)]
pub struct AuthSession(Arc<Inner>);
struct Inner {
    token: String,
    uid: String,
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
        Self(Arc::new(Inner { token: token.into(), uid: uid.into() }))
    }

    /// Сохранённый вход. Сеть нужна, только чтобы узнать, что его отозвали: без неё играет скачанное.
    pub async fn from_default() -> Result<Self, ApiError> {
        if let Ok(token) = std::env::var("IMUSIC_TOKEN") {
            return Ok(Self::of(&token, "1"));
        }
        let stored = tokio::task::spawn_blocking(login::load_stored_session).await.ok().flatten().ok_or(ApiError::MissingToken)?;
        match login::account(&stored.access_token).await {
            Err(e) if e.is_signed_out() => Err(e),
            _ => Ok(Self::of(&stored.access_token, &stored.uid)),
        }
    }

    pub(crate) fn token(&self) -> &str {
        &self.0.token
    }

    pub fn uid(&self) -> &str {
        &self.0.uid
    }

    /// Имя, под которым интерфейс помнит, чьи это настройки.
    pub fn username(&self) -> Option<String> {
        Some(self.0.uid.clone()).filter(|u| !u.is_empty())
    }
}
