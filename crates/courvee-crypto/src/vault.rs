use crate::cipher::{
    decrypt_inline_secret, decrypt_with_key, decrypt_with_password, encrypt_inline_secret,
    encrypt_with_key, CvecEnvelope, KdfParams, MasterKey, INLINE_PREFIX,
};
use anyhow::{anyhow, Context, Result};
use chrono::Utc;
use rand::{rngs::OsRng, RngCore};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SecretCategory {
    ApiKey,
    Login,
    EnvVar,
    SshToken,
    SecretNote,
    Other,
}

impl SecretCategory {
    pub const ALL: &'static [SecretCategory] = &[
        SecretCategory::ApiKey,
        SecretCategory::Login,
        SecretCategory::EnvVar,
        SecretCategory::SshToken,
        SecretCategory::SecretNote,
        SecretCategory::Other,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            Self::ApiKey => "API Key",
            Self::Login => "Login",
            Self::EnvVar => "Env Var",
            Self::SshToken => "SSH / Token",
            Self::SecretNote => "Secret Note",
            Self::Other => "Other",
        }
    }

    pub fn icon(&self) -> &'static str {
        match self {
            Self::ApiKey => "🔑",
            Self::Login => "👤",
            Self::EnvVar => "⚙",
            Self::SshToken => "🛡",
            Self::SecretNote => "📝",
            Self::Other => "📦",
        }
    }

    pub fn next(&self) -> Self {
        let idx = Self::ALL.iter().position(|c| c == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecretEntry {
    pub id: String,
    pub title: String,
    pub category: SecretCategory,
    pub username: String,
    pub secret_value: String,
    pub url: String,
    pub tags: Vec<String>,
    pub notes: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecretMetadata {
    pub id: String,
    pub title: String,
    pub category: SecretCategory,
    pub username: String,
    pub url: String,
    pub tags: Vec<String>,
    pub updated_at: String,
}

impl From<&SecretEntry> for SecretMetadata {
    fn from(e: &SecretEntry) -> Self {
        Self {
            id: e.id.clone(),
            title: e.title.clone(),
            category: e.category,
            username: e.username.clone(),
            url: e.url.clone(),
            tags: e.tags.clone(),
            updated_at: e.updated_at.clone(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct VaultPayload {
    pub version: u32,
    pub entries: Vec<SecretEntry>,
}

pub struct SecretsVault {
    pub path: PathBuf,
    kdf: KdfParams,
    salt: [u8; 16],
    key: Option<MasterKey>,
    payload: VaultPayload,
}

impl SecretsVault {
    pub fn new_locked(path: impl AsRef<Path>, kdf: KdfParams) -> Self {
        Self {
            path: path.as_ref().to_path_buf(),
            kdf,
            salt: [0u8; 16],
            key: None,
            payload: VaultPayload {
                version: 1,
                entries: Vec::new(),
            },
        }
    }

    pub fn exists(&self) -> bool {
        self.path.exists()
    }

    pub fn is_unlocked(&self) -> bool {
        self.key.is_some()
    }

    pub fn lock(&mut self) {
        self.key = None;
        self.payload.entries.clear();
    }

    pub fn initialize(&mut self, master_password: &str, kdf: KdfParams) -> Result<()> {
        if master_password.len() < 6 {
            return Err(anyhow!("Master password must be at least 6 characters"));
        }
        let mut salt = [0u8; 16];
        OsRng.fill_bytes(&mut salt);
        let key = crate::cipher::derive_key(master_password, &salt, &kdf)?;
        self.kdf = kdf;
        self.salt = salt;
        self.key = Some(key);
        self.payload = VaultPayload {
            version: 1,
            entries: Vec::new(),
        };
        self.save()
    }

    pub fn unlock(&mut self, master_password: &str) -> Result<usize> {
        let raw = fs::read_to_string(&self.path)
            .with_context(|| format!("Secrets vault not found at {}", self.path.display()))?;
        let env: CvecEnvelope =
            serde_json::from_str(&raw).context("Invalid secrets vault envelope format")?;
        let (plaintext, key, salt) = decrypt_with_password(master_password, &env)?;
        let payload: VaultPayload =
            serde_json::from_slice(&plaintext).context("Corrupted secrets vault payload")?;
        let count = payload.entries.len();
        self.kdf = env.kdf;
        self.salt = salt;
        self.key = Some(key);
        self.payload = payload;
        Ok(count)
    }

    pub fn change_master_password(&mut self, new_password: &str, kdf: KdfParams) -> Result<()> {
        if !self.is_unlocked() {
            return Err(anyhow!("Vault must be unlocked before changing master password"));
        }
        if new_password.len() < 6 {
            return Err(anyhow!("New master password must be at least 6 characters"));
        }
        let mut salt = [0u8; 16];
        OsRng.fill_bytes(&mut salt);
        let new_key = crate::cipher::derive_key(new_password, &salt, &kdf)?;
        self.kdf = kdf;
        self.salt = salt;
        self.key = Some(new_key);
        self.save()
    }

    pub fn save(&self) -> Result<()> {
        let key = self
            .key
            .as_ref()
            .ok_or_else(|| anyhow!("Vault is locked"))?;
        let plaintext = serde_json::to_vec(&self.payload)?;
        let env = encrypt_with_key(key, &self.salt, &self.kdf, &plaintext)?;
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let serialized = serde_json::to_string_pretty(&env)?;
        fs::write(&self.path, serialized)?;
        Ok(())
    }

    pub fn entries(&self) -> &[SecretEntry] {
        &self.payload.entries
    }

    pub fn find_by_title(&self, title: &str) -> Option<&SecretEntry> {
        let lower = title.to_lowercase();
        self.payload
            .entries
            .iter()
            .find(|e| e.title.to_lowercase() == lower)
    }

    pub fn upsert_entry(&mut self, mut entry: SecretEntry) -> Result<String> {
        if !self.is_unlocked() {
            return Err(anyhow!("Vault is locked"));
        }
        let now = Utc::now().format("%Y-%m-%d %H:%M:%S UTC").to_string();
        if entry.id.is_empty() {
            entry.id = Uuid::new_v4().to_string();
            entry.created_at = now.clone();
        }
        entry.updated_at = now;
        let id = entry.id.clone();

        if let Some(existing) = self.payload.entries.iter_mut().find(|e| e.id == id) {
            *existing = entry;
        } else {
            self.payload.entries.push(entry);
        }
        self.payload
            .entries
            .sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
        self.save()?;
        Ok(id)
    }

    pub fn delete_entry(&mut self, id: &str) -> Result<bool> {
        if !self.is_unlocked() {
            return Err(anyhow!("Vault is locked"));
        }
        let before = self.payload.entries.len();
        self.payload.entries.retain(|e| e.id != id);
        let removed = self.payload.entries.len() < before;
        if removed {
            self.save()?;
        }
        Ok(removed)
    }

    /// Encrypt a `.md` file into a `.md.cvec` file using the currently unlocked master key.
    pub fn encrypt_note_file(&self, md_path: &Path) -> Result<PathBuf> {
        let key = self.key.as_ref().ok_or_else(|| anyhow!("Vault is locked"))?;
        let plaintext = fs::read(md_path)?;
        let env = encrypt_with_key(key, &self.salt, &self.kdf, &plaintext)?;
        let out_path = PathBuf::from(format!("{}.cvec", md_path.display()));
        fs::write(&out_path, serde_json::to_string_pretty(&env)?)?;
        fs::remove_file(md_path)?;
        Ok(out_path)
    }

    /// Decrypt a `.md.cvec` file in memory without writing plaintext to disk.
    pub fn decrypt_note_file_in_memory(&self, cvec_path: &Path) -> Result<String> {
        let key = self.key.as_ref().ok_or_else(|| anyhow!("Vault is locked"))?;
        let raw = fs::read_to_string(cvec_path)?;
        let env: CvecEnvelope = serde_json::from_str(&raw)?;
        let pt = decrypt_with_key(key, &env)?;
        String::from_utf8(pt).context("Decrypted note is not valid UTF-8")
    }

    /// Permanently decrypt a `.md.cvec` file back to `.md`.
    pub fn decrypt_note_file_to_disk(&self, cvec_path: &Path) -> Result<PathBuf> {
        let text = self.decrypt_note_file_in_memory(cvec_path)?;
        let raw_path = cvec_path.to_string_lossy();
        let out_path = PathBuf::from(raw_path.trim_end_matches(".cvec"));
        fs::write(&out_path, text)?;
        fs::remove_file(cvec_path)?;
        Ok(out_path)
    }

    /// Encrypt any plaintext ```secret``` blocks inside Markdown content.
    pub fn encrypt_inline_blocks(&self, markdown: &str) -> Result<String> {
        let key = self.key.as_ref().ok_or_else(|| anyhow!("Vault is locked"))?;
        static RE: OnceLock<Regex> = OnceLock::new();
        let re = RE.get_or_init(|| Regex::new(r"(?s)```secret\n(.*?)\n```").unwrap());
        let mut err: Option<anyhow::Error> = None;
        let replaced = re.replace_all(markdown, |caps: &regex::Captures| {
            let inner = caps[1].trim();
            if inner.starts_with(INLINE_PREFIX) {
                return caps[0].to_string();
            }
            match encrypt_inline_secret(key, inner) {
                Ok(tok) => format!("```secret\n{tok}\n```"),
                Err(e) => {
                    err = Some(e);
                    caps[0].to_string()
                }
            }
        });
        if let Some(e) = err {
            return Err(e);
        }
        Ok(replaced.to_string())
    }

    /// Decrypt inline ```secret``` blocks for display in memory when unlocked.
    pub fn decrypt_inline_blocks(&self, markdown: &str) -> String {
        let Some(key) = self.key.as_ref() else {
            return markdown.to_string();
        };
        static RE: OnceLock<Regex> = OnceLock::new();
        let re = RE.get_or_init(|| Regex::new(r"(?s)```secret\n(.*?)\n```").unwrap());
        re.replace_all(markdown, |caps: &regex::Captures| {
            let inner = caps[1].trim();
            if inner.starts_with(INLINE_PREFIX) {
                match decrypt_inline_secret(key, inner) {
                    Ok(plain) => format!("```secret [UNLOCKED]\n{plain}\n```"),
                    Err(_) => "```secret [DECRYPTION ERROR]\n<invalid key or corrupted>\n```"
                        .to_string(),
                }
            } else {
                caps[0].to_string()
            }
        })
        .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vault_roundtrip_and_inline_secret_blocks() {
        let dir = std::env::temp_dir().join(format!("courvee-crypto-test-{}", Uuid::new_v4()));
        let vault_path = dir.join(".courvee-vault.cvec");
        let kdf = KdfParams {
            mem_kib: 8192,
            iterations: 1,
            parallelism: 1,
        };
        let mut vault = SecretsVault::new_locked(&vault_path, kdf.clone());
        vault.initialize("super-secret-pass!", kdf.clone()).unwrap();
        assert!(vault.is_unlocked());

        vault
            .upsert_entry(SecretEntry {
                id: String::new(),
                title: "OpenAI API Key".into(),
                category: SecretCategory::ApiKey,
                username: "org-123".into(),
                secret_value: "sk-test-9999".into(),
                url: "https://platform.openai.com".into(),
                tags: vec!["ai".into(), "llm".into()],
                notes: "Production key".into(),
                created_at: String::new(),
                updated_at: String::new(),
            })
            .unwrap();

        let md = "Hello\n```secret\nDB_PASS=hunter2\n```\nEnd";
        let enc_md = vault.encrypt_inline_blocks(md).unwrap();
        assert!(!enc_md.contains("hunter2"));
        assert!(enc_md.contains(INLINE_PREFIX));
        let dec_md = vault.decrypt_inline_blocks(&enc_md);
        assert!(dec_md.contains("DB_PASS=hunter2"));

        vault.lock();
        assert!(!vault.is_unlocked());

        // Wrong password fails
        assert!(vault.unlock("wrong-pass").is_err());
        // Right password succeeds
        let count = vault.unlock("super-secret-pass!").unwrap();
        assert_eq!(count, 1);
        assert_eq!(vault.entries()[0].secret_value, "sk-test-9999");

        let _ = fs::remove_dir_all(&dir);
    }
}
