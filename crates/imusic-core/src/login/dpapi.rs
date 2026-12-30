use super::ApiError;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::io;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};
use zeroize::{Zeroize, Zeroizing};

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum PrivateFile<T> {
    Protected {
        dpapi_v1: String,
    },
    #[serde(skip_serializing)]
    Legacy(T),
}

pub(super) fn encode<T: Serialize>(value: &T) -> Result<Vec<u8>, ApiError> {
    let plaintext = Zeroizing::new(serde_json::to_vec(value)?);
    let encrypted = transform(&plaintext, Operation::Protect)?;
    Ok(serde_json::to_vec(&PrivateFile::<T>::Protected {
        dpapi_v1: STANDARD.encode(&encrypted),
    })?)
}

pub(super) fn decode<T: DeserializeOwned>(bytes: Vec<u8>) -> Result<(T, bool), ApiError> {
    let bytes = Zeroizing::new(bytes);
    match serde_json::from_slice(&bytes)? {
        PrivateFile::Protected { dpapi_v1 } => {
            let encrypted = STANDARD
                .decode(dpapi_v1)
                .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
            let plaintext = transform(&encrypted, Operation::Unprotect)?;
            Ok((serde_json::from_slice(&plaintext)?, false))
        }
        PrivateFile::Legacy(value) => Ok((value, true)),
    }
}

enum Operation {
    Protect,
    Unprotect,
}

fn transform(data: &[u8], operation: Operation) -> io::Result<Zeroizing<Vec<u8>>> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: data
            .len()
            .try_into()
            .map_err(|_| io::ErrorKind::InvalidInput)?,
        pbData: data.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    let ok = unsafe {
        match operation {
            Operation::Protect => CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            ),
            Operation::Unprotect => CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            ),
        }
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    if output.pbData.is_null() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    unsafe {
        let bytes = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let result = Zeroizing::new(bytes.to_vec());
        bytes.zeroize();
        LocalFree(output.pbData.cast());
        Ok(result)
    }
}
