//! Encrypted-credential storage (`apps/desktop/src/platform/core/secrets/safeStorage.ts` and
//! `apps/desktop/src-tauri/src/secrets.rs`).
//!
//! Byte-compatible with Nora 3.4.5 and Nemora 3.0.5: AES-256-CBC with PKCS#7 padding, key derived
//! via `scrypt(secret, "salt", N = 16384, r = 8, p = 1, dkLen = 32)`, wire format
//! `ivHex (32 hex chars) + ciphertextHex`.

use aes::Aes256;
use cbc::cipher::block_padding::Pkcs7;
use cbc::cipher::{BlockDecryptMut, BlockEncryptMut, KeyIvInit};
use scrypt::{Params, scrypt};
use thiserror::Error;

/// Build-time environment variable that supplies the credential secret in production builds.
pub const ENCRYPTION_SECRET_VAR: &str = "MAIN_VITE_ENCRYPTION_SECRET";

/// scrypt log2(N) for N = 16384, Node's `scryptSync` default.
const SCRYPT_LOG_N: u8 = 14;
/// scrypt r, Node's `scryptSync` default.
const SCRYPT_R: u32 = 8;
/// scrypt p, Node's `scryptSync` default.
const SCRYPT_P: u32 = 1;
/// Hard-coded salt shared with Nora 3.4.5 / Nemora 3.0.5.
const SCRYPT_SALT: &[u8] = b"salt";
/// AES-256 key size in bytes.
const KEY_LEN: usize = 32;
/// AES-CBC IV size in bytes.
const IV_LEN: usize = 16;

type Aes256CbcEnc = cbc::Encryptor<Aes256>;
type Aes256CbcDec = cbc::Decryptor<Aes256>;

/// Failure encrypting or decrypting a stored credential.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SafeStorageError {
    #[error("Failed to encrypt the credential; nothing was stored.")]
    Encryption(String),
    #[error("Failed to decrypt the stored credential; the value was left untouched.")]
    Decryption(String),
}

/// Derives the 32-byte AES-256 key matching Node's `crypto.scryptSync(secret, "salt", 32)` and
/// `apps/desktop/src-tauri/src/secrets.rs::secrets_scrypt_key`.
pub fn scrypt_key(secret: &str) -> Result<[u8; KEY_LEN], String> {
    let params = Params::new(SCRYPT_LOG_N, SCRYPT_R, SCRYPT_P, KEY_LEN).map_err(|e| e.to_string())?;
    let mut key = [0u8; KEY_LEN];
    scrypt(secret.as_bytes(), SCRYPT_SALT, &params, &mut key).map_err(|e| e.to_string())?;
    Ok(key)
}

fn require_non_empty_secret(secret: &str) -> Result<&str, String> {
    if secret.is_empty() {
        return Err("ENCRYPTION_SECRET not found.".to_owned());
    }
    Ok(secret)
}

fn bytes_to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn hex_to_bytes(hex: &str) -> Result<Vec<u8>, String> {
    let raw = hex.as_bytes();
    if !raw.len().is_multiple_of(2) {
        return Err("hex string has odd length".to_owned());
    }
    let mut out = Vec::with_capacity(raw.len() / 2);
    for pair in raw.as_chunks::<2>().0 {
        let hi = hex_nibble(pair[0]).ok_or_else(|| "invalid hex character".to_owned())?;
        let lo = hex_nibble(pair[1]).ok_or_else(|| "invalid hex character".to_owned())?;
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

/// Encrypts `plaintext` with a random 16-byte IV and returns `ivHex + ciphertextHex`.
pub fn encrypt(secret: &str, plaintext: &str) -> Result<String, SafeStorageError> {
    let mut iv = [0u8; IV_LEN];
    getrandom::fill(&mut iv).map_err(|e| SafeStorageError::Encryption(e.to_string()))?;
    encrypt_with_iv(secret, plaintext, iv)
}

/// Encrypts `plaintext` with an explicit 16-byte IV and returns `ivHex + ciphertextHex`.
///
/// Exposed for deterministic verification against the Node/WebCrypto oracle.
pub fn encrypt_with_iv(secret: &str, plaintext: &str, iv: [u8; IV_LEN]) -> Result<String, SafeStorageError> {
    let secret = require_non_empty_secret(secret).map_err(SafeStorageError::Encryption)?;
    let key = scrypt_key(secret).map_err(SafeStorageError::Encryption)?;
    let ciphertext = Aes256CbcEnc::new(&key.into(), &iv.into()).encrypt_padded_vec_mut::<Pkcs7>(plaintext.as_bytes());
    let mut out = bytes_to_hex(&iv);
    out.push_str(&bytes_to_hex(&ciphertext));
    Ok(out)
}

/// Decrypts a credential produced by `encrypt`, `safeStorage.ts`, or Nora 3.4.5.
pub fn decrypt(secret: &str, encrypted_data: &str) -> Result<String, SafeStorageError> {
    let secret = require_non_empty_secret(secret).map_err(SafeStorageError::Decryption)?;
    if encrypted_data.len() < IV_LEN * 2 {
        return Err(SafeStorageError::Decryption("encrypted payload shorter than IV".to_owned()));
    }
    let (iv_hex, ct_hex) = encrypted_data
        .split_at_checked(IV_LEN * 2)
        .ok_or_else(|| SafeStorageError::Decryption("encrypted payload not ASCII hex".to_owned()))?;
    let iv_bytes = hex_to_bytes(iv_hex).map_err(SafeStorageError::Decryption)?;
    let iv: [u8; IV_LEN] =
        iv_bytes.try_into().map_err(|_| SafeStorageError::Decryption("invalid IV length".to_owned()))?;
    let ciphertext = hex_to_bytes(ct_hex).map_err(SafeStorageError::Decryption)?;
    if ciphertext.is_empty() || !ciphertext.len().is_multiple_of(IV_LEN) {
        return Err(SafeStorageError::Decryption("ciphertext length is not a positive multiple of 16".to_owned()));
    }
    let key = scrypt_key(secret).map_err(SafeStorageError::Decryption)?;
    let plaintext = Aes256CbcDec::new(&key.into(), &iv.into())
        .decrypt_padded_vec_mut::<Pkcs7>(&ciphertext)
        .map_err(|e| SafeStorageError::Decryption(e.to_string()))?;
    // Web Crypto's `new TextDecoder().decode(...)` uses non-fatal UTF-8 replacement by default.
    Ok(String::from_utf8_lossy(&plaintext).into_owned())
}

/// Returns whether `plaintext` matches the decrypted form of `encrypted_data`, returning `false`
/// on any decryption error (matching `safeStorage.compare`).
pub fn compare(secret: &str, plaintext: &str, encrypted_data: &str) -> bool {
    decrypt(secret, encrypted_data).is_ok_and(|decrypted| decrypted == plaintext)
}
