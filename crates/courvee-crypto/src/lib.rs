pub mod cipher;
pub mod vault;

pub use cipher::{
    decrypt_inline_secret, decrypt_with_key, decrypt_with_password, derive_key,
    encrypt_inline_secret, encrypt_with_key, encrypt_with_password, generate_password,
    password_strength, CvecEnvelope, KdfParams, MasterKey, ENVELOPE_MAGIC, INLINE_PREFIX,
};
pub use vault::{SecretCategory, SecretEntry, SecretMetadata, SecretsVault};
