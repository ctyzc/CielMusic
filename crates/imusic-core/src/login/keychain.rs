use super::ApiError;
use base64::{engine::general_purpose::STANDARD, Engine};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM, NONCE_LEN};
use ring::rand::{SecureRandom, SystemRandom};
use security_framework::passwords::{generic_password, set_generic_password, PasswordOptions};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::io;
use zeroize::Zeroizing;

const SERVICE: &str = match crate::user_data::OWN_NAME {
    Some(name) => name,
    None => "com.imusic.IMusic",
};
#[cfg(not(test))]
const ACCOUNT: &str = "session-key-v1";
const AAD: &[u8] = b"imusic-session-keychain-v1";
const KEY_LEN: usize = 32;
const ERR_SEC_ITEM_NOT_FOUND: i32 = -25300;

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum PrivateFile<T> {
    Protected {
        keychain_v1: String,
    },
    #[serde(skip_serializing)]
    Legacy(T),
}

pub(super) fn encode<T: Serialize>(value: &T) -> Result<Vec<u8>, ApiError> {
    let key = load_key(true)?;
    let mut buffer = Zeroizing::new(serde_json::to_vec(value)?);
    let mut nonce_bytes = [0u8; NONCE_LEN];
    SystemRandom::new()
        .fill(&mut nonce_bytes)
        .map_err(|_| io::Error::other("failed to generate session nonce"))?;
    let cipher = make_cipher(&key)?;
    cipher
        .seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce_bytes),
            Aad::from(AAD),
            &mut *buffer,
        )
        .map_err(|_| io::Error::other("failed to encrypt session"))?;

    let mut payload = Vec::with_capacity(NONCE_LEN + buffer.len());
    payload.extend_from_slice(&nonce_bytes);
    payload.extend_from_slice(&buffer);

    Ok(serde_json::to_vec(&PrivateFile::<T>::Protected {
        keychain_v1: STANDARD.encode(&payload),
    })?)
}

pub(super) fn decode<T: DeserializeOwned>(bytes: Vec<u8>) -> Result<(T, bool), ApiError> {
    let bytes = Zeroizing::new(bytes);
    match serde_json::from_slice(&bytes)? {
        PrivateFile::Protected { keychain_v1 } => {
            let mut payload = Zeroizing::new(
                STANDARD
                    .decode(keychain_v1)
                    .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?,
            );
            let min_len = NONCE_LEN + AES_256_GCM.tag_len();
            if payload.len() < min_len {
                return Err(io::Error::from(io::ErrorKind::InvalidData).into());
            }
            let key = load_key(false)?;
            let mut nonce_bytes = [0u8; NONCE_LEN];
            nonce_bytes.copy_from_slice(&payload[..NONCE_LEN]);
            let cipher = make_cipher(&key)?;
            let plaintext = cipher
                .open_in_place(
                    Nonce::assume_unique_for_key(nonce_bytes),
                    Aad::from(AAD),
                    &mut payload[NONCE_LEN..],
                )
                .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
            Ok((serde_json::from_slice(plaintext)?, false))
        }
        PrivateFile::Legacy(value) => Ok((value, true)),
    }
}

fn make_cipher(key: &[u8; KEY_LEN]) -> io::Result<LessSafeKey> {
    let unbound = UnboundKey::new(&AES_256_GCM, key)
        .map_err(|_| io::Error::other("failed to initialize session cipher"))?;
    Ok(LessSafeKey::new(unbound))
}

fn generate_key() -> io::Result<Zeroizing<[u8; KEY_LEN]>> {
    let mut key = Zeroizing::new([0u8; KEY_LEN]);
    SystemRandom::new()
        .fill(&mut *key)
        .map_err(|_| io::Error::other("failed to generate session key"))?;
    Ok(key)
}

fn read_keychain_key(service: &str, account: &str) -> io::Result<Option<Zeroizing<[u8; KEY_LEN]>>> {
    let options = PasswordOptions::new_generic_password(service, account);
    match generic_password(options) {
        Ok(raw) => {
            let raw = Zeroizing::new(raw);
            if raw.len() != KEY_LEN {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "macOS Keychain session key has unexpected length",
                ));
            }
            let mut key = Zeroizing::new([0u8; KEY_LEN]);
            key.copy_from_slice(&raw);
            Ok(Some(key))
        }
        Err(err) if err.code() == ERR_SEC_ITEM_NOT_FOUND => Ok(None),
        Err(err) => Err(io::Error::other(format!(
            "macOS Keychain read error ({}): {err}",
            err.code()
        ))),
    }
}

fn store_keychain_key(service: &str, account: &str, key: &[u8; KEY_LEN]) -> io::Result<()> {
    set_generic_password(service, account, key).map_err(|err| {
        io::Error::other(format!(
            "macOS Keychain write error ({}): {err}",
            err.code()
        ))
    })
}

#[cfg(not(test))]
fn load_key(create_if_missing: bool) -> io::Result<Zeroizing<[u8; KEY_LEN]>> {
    use std::sync::Mutex;

    static KEY_CACHE: Mutex<Option<Zeroizing<[u8; KEY_LEN]>>> = Mutex::new(None);

    let mut cache = KEY_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(key) = cache.as_ref() {
        return Ok(Zeroizing::new(**key));
    }
    if let Some(key) = read_keychain_key(SERVICE, ACCOUNT)? {
        let out = Zeroizing::new(*key);
        *cache = Some(key);
        return Ok(out);
    }
    if !create_if_missing {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "macOS Keychain session key not found",
        ));
    }
    let key = generate_key()?;
    store_keychain_key(SERVICE, ACCOUNT, &key)?;
    let out = Zeroizing::new(*key);
    *cache = Some(key);
    Ok(out)
}

#[cfg(test)]
thread_local! {
    static TEST_KEY: std::cell::RefCell<Option<Zeroizing<[u8; KEY_LEN]>>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
fn load_key(create_if_missing: bool) -> io::Result<Zeroizing<[u8; KEY_LEN]>> {
    TEST_KEY.with(|slot| {
        let mut guard = slot.borrow_mut();
        if let Some(key) = guard.as_ref() {
            return Ok(Zeroizing::new(**key));
        }
        if !create_if_missing {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "macOS Keychain session key not found",
            ));
        }
        let key = generate_key()?;
        let out = Zeroizing::new(*key);
        *guard = Some(key);
        Ok(out)
    })
}
