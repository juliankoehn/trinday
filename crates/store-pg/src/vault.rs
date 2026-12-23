//! Encrypts credentials: AES-256-GCM with a random nonce in front of the text.

use std::fmt;

use app::Error;
use aws_lc_rs::aead::{AES_256_GCM, Aad, NONCE_LEN, Nonce, RandomizedNonceKey};
use aws_lc_rs::rand;

pub(crate) type Key = [u8; 32];

/// Encrypts the keys of the users. Must never be stored next to the database.
pub struct MasterKey(Key);

impl fmt::Debug for MasterKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("MasterKey")
    }
}

impl MasterKey {
    /// 64 hexadecimal digits.
    pub fn from_hex(text: &str) -> Option<Self> {
        let text = text.trim();
        if text.len() != 64 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let mut key = [0; 32];
        for (index, byte) in key.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).ok()?;
        }
        Some(Self(key))
    }
    pub(crate) fn key(&self) -> &Key {
        &self.0
    }
}

pub(crate) fn new_key() -> Result<Key, Error> {
    let mut key = [0; 32];
    rand::fill(&mut key).map_err(|_| FAILED)?;
    Ok(key)
}

const FAILED: Error = Error::Storage("encryption failed");

/// `owner` is what the text belongs to. It cannot be opened for another one.
pub(crate) fn seal(key: &Key, owner: &[u8], text: &[u8]) -> Result<Vec<u8>, Error> {
    let key = RandomizedNonceKey::new(&AES_256_GCM, key).map_err(|_| FAILED)?;
    let mut body = text.to_vec();
    let nonce = key.seal_in_place_append_tag(Aad::from(owner), &mut body).map_err(|_| FAILED)?;
    Ok([nonce.as_ref().as_slice(), &body].concat())
}

pub(crate) fn open(key: &Key, owner: &[u8], sealed: &[u8]) -> Option<Vec<u8>> {
    let (nonce, body) = sealed.split_at_checked(NONCE_LEN)?;
    let key = RandomizedNonceKey::new(&AES_256_GCM, key).ok()?;
    let mut body = body.to_vec();
    let text = key.open_in_place(Nonce::try_assume_unique_for_key(nonce).ok()?, Aad::from(owner), &mut body).ok()?;
    Some(text.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_only_with_the_same_key_and_owner() {
        let (key, other) = (new_key().unwrap(), new_key().unwrap());
        let sealed = seal(&key, b"a", b"geheim").unwrap();
        assert_eq!(open(&key, b"a", &sealed).unwrap(), b"geheim");
        assert!(open(&key, b"b", &sealed).is_none() && open(&other, b"a", &sealed).is_none() && open(&key, b"a", b"x").is_none());
        let mut broken = sealed.clone();
        broken[20] ^= 1;
        assert!(open(&key, b"a", &broken).is_none());
        assert!(!sealed.windows(6).any(|part| part == b"geheim"));
        assert_ne!(sealed, seal(&key, b"a", b"geheim").unwrap());
    }

    #[test]
    fn a_master_key_has_64_digits() {
        assert!(MasterKey::from_hex(&"0f".repeat(32)).is_some());
        assert!(MasterKey::from_hex("").is_none() && MasterKey::from_hex(&"0g".repeat(32)).is_none() && MasterKey::from_hex(&"é".repeat(32)).is_none());
    }
}
