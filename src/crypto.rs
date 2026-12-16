//! Cryptographic primitives for MyPassKey.
//!
//! Uses RFC 9106 **Argon2id** with application-bound secret keys (`K`) and **AES-256-GCM** AEAD
//! with full header authentication (AAD) and strict parameter bounds validation.

use aes_gcm::{
    aead::{Aead, KeyInit, Payload},
    Aes256Gcm, Nonce,
};
use argon2::{Algorithm, Argon2, Params, Version};
use rand::{rngs::OsRng, RngCore};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

/// Production format magic (app-bound keyed Argon2id + AES-256-GCM AEAD).
pub const VAULT_MAGIC_V2: &[u8; 8] = b"MPKEY02\0";
/// Dedicated encrypted export / backup format magic (app-bound, unreadable outside MyPassKey).
pub const BACKUP_MAGIC: &[u8; 8] = b"MPKBAK1\0";

/// Application-bound secret pepper mixed into Argon2id's RFC 9106 secret key (`K`) parameter.
const APP_SECRET_PEPPER: &[u8; 32] = b"MyPassKey::v2::AppBound::KDFKey!";
/// Dedicated app-bound secret pepper for encrypted export / backup packages (`.mpkbackup`).
const BACKUP_SECRET_PEPPER: &[u8; 32] = b"MyPassKey::Backup::AppOnly::Key!";

pub const SALT_LEN: usize = 16;
pub const NONCE_LEN: usize = 12;
pub const KEY_LEN: usize = 32;

// OWASP strong desktop profile: 64 MiB memory, 3 iterations, 1 lane.
pub const DEFAULT_M_COST_KIB: u32 = 65_536;
pub const DEFAULT_T_COST: u32 = 3;
pub const DEFAULT_P_COST: u32 = 1;

// Safe bounds to guard against malformed/DoS vault headers.
const MIN_M_COST_KIB: u32 = 8_192;
const MAX_M_COST_KIB: u32 = 524_288; // 512 MiB cap
const MIN_T_COST: u32 = 1;
const MAX_T_COST: u32 = 16;
const MIN_P_COST: u32 = 1;
const MAX_P_COST: u32 = 8;

const AAD_LEN: usize = VAULT_MAGIC_V2.len() + 12 + SALT_LEN;
const HEADER_LEN: usize = AAD_LEN + NONCE_LEN;
const GCM_TAG_LEN: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum KeyDomain {
    V2AppBound,
    Backup,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KdfParams {
    pub m_cost: u32,
    pub t_cost: u32,
    pub p_cost: u32,
}

impl Default for KdfParams {
    fn default() -> Self {
        Self {
            m_cost: DEFAULT_M_COST_KIB,
            t_cost: DEFAULT_T_COST,
            p_cost: DEFAULT_P_COST,
        }
    }
}

impl KdfParams {
    fn validate(self) -> Result<(), CryptoError> {
        if !(MIN_M_COST_KIB..=MAX_M_COST_KIB).contains(&self.m_cost)
            || !(MIN_T_COST..=MAX_T_COST).contains(&self.t_cost)
            || !(MIN_P_COST..=MAX_P_COST).contains(&self.p_cost)
        {
            return Err(CryptoError::InvalidFormat(
                "Vault key derivation parameters are out of safe bounds.",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CryptoError {
    InvalidFormat(&'static str),
    KdfFailed(String),
    EncryptionFailed,
    DecryptionFailed,
}

impl std::fmt::Display for CryptoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidFormat(msg) => write!(f, "Invalid vault file format: {msg}"),
            Self::KdfFailed(msg) => write!(f, "Key derivation failed: {msg}"),
            Self::EncryptionFailed => write!(f, "Failed to encrypt vault data."),
            Self::DecryptionFailed => {
                write!(f, "Incorrect master password or unrecognized vault file.")
            }
        }
    }
}

impl std::error::Error for CryptoError {}

pub fn generate_salt() -> [u8; SALT_LEN] {
    let mut salt = [0u8; SALT_LEN];
    OsRng.fill_bytes(&mut salt);
    salt
}

fn generate_nonce() -> [u8; NONCE_LEN] {
    let mut nonce = [0u8; NONCE_LEN];
    OsRng.fill_bytes(&mut nonce);
    nonce
}

/// Derives a 256-bit AES key using Argon2id bound to MyPassKey's application secret (v2).
pub fn derive_key(
    master_password: &str,
    salt: &[u8; SALT_LEN],
    params: KdfParams,
) -> Result<Zeroizing<[u8; KEY_LEN]>, CryptoError> {
    derive_key_for_domain(master_password, salt, params, KeyDomain::V2AppBound)
}

fn derive_key_for_domain(
    password: &str,
    salt: &[u8; SALT_LEN],
    params: KdfParams,
    domain: KeyDomain,
) -> Result<Zeroizing<[u8; KEY_LEN]>, CryptoError> {
    params.validate()?;
    let argon_params = Params::new(params.m_cost, params.t_cost, params.p_cost, Some(KEY_LEN))
        .map_err(|e| CryptoError::KdfFailed(e.to_string()))?;

    let argon2 = match domain {
        KeyDomain::V2AppBound => Argon2::new_with_secret(
            APP_SECRET_PEPPER,
            Algorithm::Argon2id,
            Version::V0x13,
            argon_params,
        )
        .map_err(|e| CryptoError::KdfFailed(e.to_string()))?,
        KeyDomain::Backup => Argon2::new_with_secret(
            BACKUP_SECRET_PEPPER,
            Algorithm::Argon2id,
            Version::V0x13,
            argon_params,
        )
        .map_err(|e| CryptoError::KdfFailed(e.to_string()))?,
    };

    let mut key = Zeroizing::new([0u8; KEY_LEN]);
    argon2
        .hash_password_into(password.as_bytes(), salt, &mut *key)
        .map_err(|e| CryptoError::KdfFailed(e.to_string()))?;

    Ok(key)
}

fn seal_with_magic(
    magic: [u8; 8],
    plaintext: &[u8],
    key: &[u8; KEY_LEN],
    salt: &[u8; SALT_LEN],
    params: KdfParams,
) -> Result<Vec<u8>, CryptoError> {
    params.validate()?;
    let nonce_bytes = generate_nonce();
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| CryptoError::EncryptionFailed)?;

    let mut aad = Vec::with_capacity(AAD_LEN);
    aad.extend_from_slice(&magic);
    aad.extend_from_slice(&params.m_cost.to_le_bytes());
    aad.extend_from_slice(&params.t_cost.to_le_bytes());
    aad.extend_from_slice(&params.p_cost.to_le_bytes());
    aad.extend_from_slice(salt);

    let ciphertext = cipher
        .encrypt(
            Nonce::from_slice(&nonce_bytes),
            Payload {
                msg: plaintext,
                aad: &aad,
            },
        )
        .map_err(|_| CryptoError::EncryptionFailed)?;

    let mut out = Vec::with_capacity(HEADER_LEN + ciphertext.len());
    out.extend_from_slice(&aad);
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

struct ParsedHeader<'a> {
    params: KdfParams,
    salt: [u8; SALT_LEN],
    aad: &'a [u8],
    nonce: &'a [u8],
    ciphertext: &'a [u8],
}

fn parse_header(blob: &[u8]) -> Result<ParsedHeader<'_>, CryptoError> {
    if blob.len() < HEADER_LEN + GCM_TAG_LEN {
        return Err(CryptoError::InvalidFormat(
            "File is too short to be a valid MyPassKey archive.",
        ));
    }

    let read_u32 = |range: std::ops::Range<usize>| -> Result<u32, CryptoError> {
        let slice = blob
            .get(range)
            .ok_or(CryptoError::InvalidFormat("Truncated header."))?;
        let arr: [u8; 4] = slice
            .try_into()
            .map_err(|_| CryptoError::InvalidFormat("Invalid header field length."))?;
        Ok(u32::from_le_bytes(arr))
    };

    let params = KdfParams {
        m_cost: read_u32(8..12)?,
        t_cost: read_u32(12..16)?,
        p_cost: read_u32(16..20)?,
    };
    params.validate()?;

    let salt_slice = blob
        .get(20..36)
        .ok_or(CryptoError::InvalidFormat("Missing salt in header."))?;
    let salt: [u8; SALT_LEN] = salt_slice
        .try_into()
        .map_err(|_| CryptoError::InvalidFormat("Invalid salt length."))?;

    let aad = blob
        .get(0..AAD_LEN)
        .ok_or(CryptoError::InvalidFormat("Missing AAD header."))?;
    let nonce = blob
        .get(AAD_LEN..HEADER_LEN)
        .ok_or(CryptoError::InvalidFormat("Missing AEAD nonce."))?;
    let ciphertext = blob
        .get(HEADER_LEN..)
        .ok_or(CryptoError::InvalidFormat("Missing ciphertext payload."))?;

    Ok(ParsedHeader {
        params,
        salt,
        aad,
        nonce,
        ciphertext,
    })
}

/// Encrypts plaintext using a pre-derived v2 256-bit app-bound key:
/// `[MAGIC_V2 (8)] [m_cost (4)] [t_cost (4)] [p_cost (4)] [salt (16)] [nonce (12)] [ciphertext + tag]`
pub fn encrypt_with_key(
    plaintext: &[u8],
    key: &[u8; KEY_LEN],
    salt: &[u8; SALT_LEN],
    params: KdfParams,
) -> Result<Vec<u8>, CryptoError> {
    seal_with_magic(*VAULT_MAGIC_V2, plaintext, key, salt, params)
}

pub struct DecryptedBlob {
    pub plaintext: Zeroizing<Vec<u8>>,
    pub key: Zeroizing<[u8; KEY_LEN]>,
    pub salt: [u8; SALT_LEN],
    pub params: KdfParams,
}

/// Validates the vault header, derives the key, and decrypts + authenticates the payload.
pub fn decrypt_with_password(
    blob: &[u8],
    master_password: &str,
) -> Result<DecryptedBlob, CryptoError> {
    let header = parse_header(blob)?;
    if blob.get(0..8) != Some(VAULT_MAGIC_V2.as_slice()) {
        return Err(CryptoError::InvalidFormat(
            "File was not created by MyPassKey.",
        ));
    }

    let key = derive_key_for_domain(
        master_password,
        &header.salt,
        header.params,
        KeyDomain::V2AppBound,
    )?;
    let cipher = Aes256Gcm::new_from_slice(&*key).map_err(|_| CryptoError::DecryptionFailed)?;

    let plaintext = cipher
        .decrypt(
            Nonce::from_slice(header.nonce),
            Payload {
                msg: header.ciphertext,
                aad: header.aad,
            },
        )
        .map_err(|_| CryptoError::DecryptionFailed)?;

    Ok(DecryptedBlob {
        plaintext: Zeroizing::new(plaintext),
        key,
        salt: header.salt,
        params: header.params,
    })
}

/// Validates the vault header, verifies its salt matches `expected_salt` in constant time,
/// and decrypts + authenticates the payload with a pre-derived 256-bit vault key (used by
/// device-local quick unlock such as Windows Hello).
pub fn decrypt_with_key(
    blob: &[u8],
    key: &[u8; KEY_LEN],
    expected_salt: &[u8; SALT_LEN],
) -> Result<DecryptedBlob, CryptoError> {
    let header = parse_header(blob)?;
    if blob.get(0..8) != Some(VAULT_MAGIC_V2.as_slice()) {
        return Err(CryptoError::InvalidFormat(
            "File was not created by MyPassKey.",
        ));
    }
    if !bool::from(header.salt.ct_eq(expected_salt)) {
        return Err(CryptoError::DecryptionFailed);
    }

    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| CryptoError::DecryptionFailed)?;
    let plaintext = cipher
        .decrypt(
            Nonce::from_slice(header.nonce),
            Payload {
                msg: header.ciphertext,
                aad: header.aad,
            },
        )
        .map_err(|_| CryptoError::DecryptionFailed)?;

    Ok(DecryptedBlob {
        plaintext: Zeroizing::new(plaintext),
        key: Zeroizing::new(*key),
        salt: header.salt,
        params: header.params,
    })
}

/// Encrypts exported data into a dedicated `.mpkbackup` blob bound to MyPassKey's backup secret key
/// and the user's Master / Admin password. Unreadable outside MyPassKey.
pub fn encrypt_backup_with_password(
    plaintext: &[u8],
    admin_password: &str,
) -> Result<Vec<u8>, CryptoError> {
    if admin_password.is_empty() {
        return Err(CryptoError::DecryptionFailed);
    }
    let salt = generate_salt();
    let params = KdfParams::default();
    let key = derive_key_for_domain(admin_password, &salt, params, KeyDomain::Backup)?;
    seal_with_magic(*BACKUP_MAGIC, plaintext, &key, &salt, params)
}

/// Decrypts either a dedicated `.mpkbackup` export file OR an existing `.mpk` vault file
/// using the required Master / Admin password.
pub fn decrypt_backup_or_vault(
    blob: &[u8],
    admin_password: &str,
) -> Result<Zeroizing<Vec<u8>>, CryptoError> {
    if admin_password.is_empty() {
        return Err(CryptoError::DecryptionFailed);
    }
    let header = parse_header(blob)?;

    if blob.get(0..8) == Some(BACKUP_MAGIC.as_slice()) {
        let key = derive_key_for_domain(
            admin_password,
            &header.salt,
            header.params,
            KeyDomain::Backup,
        )?;
        let cipher = Aes256Gcm::new_from_slice(&*key).map_err(|_| CryptoError::DecryptionFailed)?;
        let plaintext = cipher
            .decrypt(
                Nonce::from_slice(header.nonce),
                Payload {
                    msg: header.ciphertext,
                    aad: header.aad,
                },
            )
            .map_err(|_| CryptoError::DecryptionFailed)?;
        Ok(Zeroizing::new(plaintext))
    } else {
        decrypt_with_password(blob, admin_password).map(|d| d.plaintext)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_v2_encryption_app_bound_and_tamper_rejection() {
        let params = KdfParams {
            m_cost: 8_192,
            t_cost: 1,
            p_cost: 1,
        };
        let salt = generate_salt();
        let key = derive_key("CorrectHorseBatteryStaple!", &salt, params).unwrap();
        let secret = b"{\"entries\":[\"top-secret\"]}";

        let encrypted = encrypt_with_key(secret, &key, &salt, params).unwrap();
        assert_eq!(&encrypted[0..8], VAULT_MAGIC_V2);
        assert_ne!(&encrypted, secret);

        // Plain Argon2id without the app-bound secret pepper must NOT derive the same key.
        let plain_params =
            Params::new(params.m_cost, params.t_cost, params.p_cost, Some(KEY_LEN)).unwrap();
        let mut plain_key = [0u8; KEY_LEN];
        Argon2::new(Algorithm::Argon2id, Version::V0x13, plain_params)
            .hash_password_into(b"CorrectHorseBatteryStaple!", &salt, &mut plain_key)
            .unwrap();
        assert_ne!(&*key, &plain_key);

        let decrypted = decrypt_with_password(&encrypted, "CorrectHorseBatteryStaple!").unwrap();
        assert_eq!(&*decrypted.plaintext, secret);

        // Key-based decrypt (Windows Hello quick unlock path) succeeds only with exact key & salt.
        let key_decrypted = decrypt_with_key(&encrypted, &key, &salt).unwrap();
        assert_eq!(&*key_decrypted.plaintext, secret);
        let mut wrong_salt = salt;
        wrong_salt[0] ^= 0x01;
        assert!(matches!(
            decrypt_with_key(&encrypted, &key, &wrong_salt),
            Err(CryptoError::DecryptionFailed)
        ));
        let mut wrong_key = *key;
        wrong_key[0] ^= 0x01;
        assert!(matches!(
            decrypt_with_key(&encrypted, &wrong_key, &salt),
            Err(CryptoError::DecryptionFailed)
        ));

        let wrong = decrypt_with_password(&encrypted, "WrongPassword");
        assert!(matches!(wrong, Err(CryptoError::DecryptionFailed)));

        // Tampering with header metadata must fail AEAD authentication.
        let mut tampered = encrypted.clone();
        tampered[20] ^= 0xFF;
        assert!(decrypt_with_password(&tampered, "CorrectHorseBatteryStaple!").is_err());

        // Foreign file header must be rejected cleanly.
        let mut foreign = encrypted.clone();
        foreign[0..8].copy_from_slice(b"NOTVAULT");
        assert!(matches!(
            decrypt_with_password(&foreign, "CorrectHorseBatteryStaple!"),
            Err(CryptoError::InvalidFormat(_))
        ));
    }

    #[test]
    fn backup_encryption_requires_password_and_is_unreadable_outside_app() {
        let payload = br#"{"entries":[{"title":"BankAdmin","password":"SuperSecret#99"}]}"#;
        let encrypted = encrypt_backup_with_password(payload, "AdminMaster#2026").unwrap();

        assert_eq!(&encrypted[0..8], BACKUP_MAGIC);
        let as_lossy = String::from_utf8_lossy(&encrypted);
        assert!(!as_lossy.contains("BankAdmin"));
        assert!(!as_lossy.contains("SuperSecret#99"));

        assert!(decrypt_backup_or_vault(&encrypted, "").is_err());
        assert!(decrypt_backup_or_vault(&encrypted, "WrongAdminPass").is_err());

        let mut tampered = encrypted.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 0x01;
        assert!(decrypt_backup_or_vault(&tampered, "AdminMaster#2026").is_err());

        let decrypted = decrypt_backup_or_vault(&encrypted, "AdminMaster#2026").unwrap();
        assert_eq!(&*decrypted, payload);
    }
}
