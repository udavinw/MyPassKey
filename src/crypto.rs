use aes_gcm::{
    aead::{Aead, KeyInit, Payload},
    Aes256Gcm, Nonce,
};
use argon2::{Algorithm, Argon2, Params, Version};
use rand::{rngs::OsRng, RngCore};
use zeroize::Zeroizing;

pub const VAULT_MAGIC: &[u8; 8] = b"PMVLT01\0";
pub const SALT_LEN: usize = 16;
pub const NONCE_LEN: usize = 12;
pub const KEY_LEN: usize = 32;

// Argon2id parameters: 64 MiB memory, 3 iterations, 1 lane (OWASP-recommended strong desktop profile)
pub const DEFAULT_M_COST_KIB: u32 = 65_536;
pub const DEFAULT_T_COST: u32 = 3;
pub const DEFAULT_P_COST: u32 = 1;

const HEADER_LEN: usize = VAULT_MAGIC.len() + 12 + SALT_LEN + NONCE_LEN;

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

#[derive(Debug)]
pub enum CryptoError {
    InvalidFormat(String),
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
                write!(f, "Incorrect master password or corrupted vault file.")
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

pub fn derive_key(
    master_password: &str,
    salt: &[u8; SALT_LEN],
    params: KdfParams,
) -> Result<Zeroizing<[u8; KEY_LEN]>, CryptoError> {
    let argon_params = Params::new(params.m_cost, params.t_cost, params.p_cost, Some(KEY_LEN))
        .map_err(|e| CryptoError::KdfFailed(e.to_string()))?;
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, argon_params);

    let mut key = Zeroizing::new([0u8; KEY_LEN]);
    argon2
        .hash_password_into(master_password.as_bytes(), salt, &mut *key)
        .map_err(|e| CryptoError::KdfFailed(e.to_string()))?;

    Ok(key)
}

/// Encrypts plaintext using a pre-derived 256-bit key and produces the full binary vault blob:
/// `[MAGIC (8)] [m_cost (4)] [t_cost (4)] [p_cost (4)] [salt (16)] [nonce (12)] [ciphertext + tag]`
/// The prefix before the nonce is authenticated as AEAD Associated Data (AAD).
pub fn encrypt_with_key(
    plaintext: &[u8],
    key: &[u8; KEY_LEN],
    salt: &[u8; SALT_LEN],
    params: KdfParams,
) -> Result<Vec<u8>, CryptoError> {
    let nonce_bytes = generate_nonce();
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| CryptoError::EncryptionFailed)?;

    let mut aad = Vec::with_capacity(VAULT_MAGIC.len() + 12 + SALT_LEN);
    aad.extend_from_slice(VAULT_MAGIC);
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

pub struct DecryptedBlob {
    pub plaintext: Zeroizing<Vec<u8>>,
    pub key: Zeroizing<[u8; KEY_LEN]>,
    pub salt: [u8; SALT_LEN],
    pub params: KdfParams,
}

/// Parses the vault header, derives the key from `master_password`, and decrypts + authenticates the payload.
pub fn decrypt_with_password(
    blob: &[u8],
    master_password: &str,
) -> Result<DecryptedBlob, CryptoError> {
    if blob.len() < HEADER_LEN + 16 {
        return Err(CryptoError::InvalidFormat("File is too short.".to_string()));
    }

    if &blob[0..8] != VAULT_MAGIC {
        return Err(CryptoError::InvalidFormat(
            "Unrecognized file header.".to_string(),
        ));
    }

    let m_cost = u32::from_le_bytes(blob[8..12].try_into().unwrap());
    let t_cost = u32::from_le_bytes(blob[12..16].try_into().unwrap());
    let p_cost = u32::from_le_bytes(blob[16..20].try_into().unwrap());
    let params = KdfParams {
        m_cost,
        t_cost,
        p_cost,
    };

    let mut salt = [0u8; SALT_LEN];
    salt.copy_from_slice(&blob[20..36]);

    let aad = &blob[0..36];
    let nonce_bytes = &blob[36..48];
    let ciphertext = &blob[48..];

    let key = derive_key(master_password, &salt, params)?;
    let cipher = Aes256Gcm::new_from_slice(&*key).map_err(|_| CryptoError::DecryptionFailed)?;

    let plaintext = cipher
        .decrypt(
            Nonce::from_slice(nonce_bytes),
            Payload {
                msg: ciphertext,
                aad,
            },
        )
        .map_err(|_| CryptoError::DecryptionFailed)?;

    Ok(DecryptedBlob {
        plaintext: Zeroizing::new(plaintext),
        key,
        salt,
        params,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_encryption_and_wrong_password_rejection() {
        let params = KdfParams {
            m_cost: 8_192,
            t_cost: 1,
            p_cost: 1,
        };
        let salt = generate_salt();
        let key = derive_key("CorrectHorseBatteryStaple!", &salt, params).unwrap();
        let secret = b"{\"entries\":[\"top-secret\"]}";

        let encrypted = encrypt_with_key(secret, &key, &salt, params).unwrap();
        assert_ne!(&encrypted, secret);

        let decrypted = decrypt_with_password(&encrypted, "CorrectHorseBatteryStaple!").unwrap();
        assert_eq!(&*decrypted.plaintext, secret);
        assert_eq!(decrypted.salt, salt);
        assert_eq!(decrypted.params, params);

        let wrong = decrypt_with_password(&encrypted, "WrongPassword");
        assert!(matches!(wrong, Err(CryptoError::DecryptionFailed)));

        // Tampering with header metadata must fail AEAD authentication
        let mut tampered = encrypted.clone();
        tampered[20] ^= 0xFF;
        let tampered_res = decrypt_with_password(&tampered, "CorrectHorseBatteryStaple!");
        assert!(tampered_res.is_err());
    }
}
