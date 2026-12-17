use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeName {
    TokyoNight,
    CatppuccinMocha,
    Gruvbox,
    Nord,
    RosePine,
    Monochrome,
}

impl ThemeName {
    pub const ALL: &'static [ThemeName] = &[
        ThemeName::TokyoNight,
        ThemeName::CatppuccinMocha,
        ThemeName::Gruvbox,
        ThemeName::Nord,
        ThemeName::RosePine,
        ThemeName::Monochrome,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            ThemeName::TokyoNight => "Tokyo Night",
            ThemeName::CatppuccinMocha => "Catppuccin Mocha",
            ThemeName::Gruvbox => "Gruvbox Dark",
            ThemeName::Nord => "Nord",
            ThemeName::RosePine => "Rosé Pine",
            ThemeName::Monochrome => "Monochrome",
        }
    }

    pub fn next(&self) -> Self {
        let idx = Self::ALL.iter().position(|t| t == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }

    pub fn prev(&self) -> Self {
        let idx = Self::ALL.iter().position(|t| t == self).unwrap_or(0);
        Self::ALL[(idx + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EmbeddingProviderKind {
    EmbeddingGemma2,
    LocalOnnx,
    LocalHash,
    Ollama,
    OpenAi,
}

impl EmbeddingProviderKind {
    pub const ALL: &'static [EmbeddingProviderKind] = &[
        EmbeddingProviderKind::EmbeddingGemma2,
        EmbeddingProviderKind::LocalOnnx,
        EmbeddingProviderKind::LocalHash,
        EmbeddingProviderKind::Ollama,
        EmbeddingProviderKind::OpenAi,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            Self::EmbeddingGemma2 => "EmbeddingGemma 2 (Multimodal ONNX, MRL)",
            Self::LocalOnnx => "Local ONNX (fastembed, offline)",
            Self::LocalHash => "Local Fast Hash (instant, zero-download)",
            Self::Ollama => "Ollama (/api/embeddings)",
            Self::OpenAi => "OpenAI-Compatible (/v1/embeddings)",
        }
    }

    pub fn next(&self) -> Self {
        let idx = Self::ALL.iter().position(|p| p == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LlmProviderKind {
    OpenAi,
    Anthropic,
    Ollama,
}

impl LlmProviderKind {
    pub const ALL: &'static [LlmProviderKind] = &[
        LlmProviderKind::OpenAi,
        LlmProviderKind::Anthropic,
        LlmProviderKind::Ollama,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            Self::OpenAi => "OpenAI-Compatible",
            Self::Anthropic => "Anthropic Claude",
            Self::Ollama => "Ollama (Local)",
        }
    }

    pub fn next(&self) -> Self {
        let idx = Self::ALL.iter().position(|p| p == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum KdfProfile {
    Interactive,
    Balanced,
    Paranoid,
}

impl KdfProfile {
    pub const ALL: &'static [KdfProfile] = &[
        KdfProfile::Interactive,
        KdfProfile::Balanced,
        KdfProfile::Paranoid,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            Self::Interactive => "Interactive (64 MiB, 3 iter)",
            Self::Balanced => "Balanced (128 MiB, 4 iter)",
            Self::Paranoid => "Paranoid (256 MiB, 6 iter)",
        }
    }

    pub fn params(&self) -> (u32, u32, u32) {
        match self {
            Self::Interactive => (65_536, 3, 1),
            Self::Balanced => (131_072, 4, 2),
            Self::Paranoid => (262_144, 6, 4),
        }
    }

    pub fn next(&self) -> Self {
        let idx = Self::ALL.iter().position(|p| p == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum McpSecretPolicy {
    Deny,
    MetadataOnly,
    ExplicitUnlock,
}

impl McpSecretPolicy {
    pub const ALL: &'static [McpSecretPolicy] = &[
        McpSecretPolicy::Deny,
        McpSecretPolicy::MetadataOnly,
        McpSecretPolicy::ExplicitUnlock,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            Self::Deny => "Deny All (Strictest)",
            Self::MetadataOnly => "Metadata Only (Titles/Tags, No Values)",
            Self::ExplicitUnlock => "Explicit Unlock (Allow When Vault Unlocked)",
        }
    }

    pub fn next(&self) -> Self {
        let idx = Self::ALL.iter().position(|p| p == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmbeddingConfig {
    pub provider: EmbeddingProviderKind,
    pub model: String,
    pub base_url: String,
    #[serde(default = "default_embedding_dim")]
    pub embedding_dim: usize,
    #[serde(default = "default_multimodal_assets")]
    pub multimodal_assets: bool,
    pub chunk_size: usize,
    pub chunk_overlap: usize,
    pub auto_index: bool,
}

fn default_embedding_dim() -> usize {
    512
}

fn default_multimodal_assets() -> bool {
    true
}

impl Default for EmbeddingConfig {
    fn default() -> Self {
        Self {
            provider: EmbeddingProviderKind::EmbeddingGemma2,
            model: "onnx-community/embeddinggemma-2-ONNX".to_string(),
            base_url: "http://localhost:11434".to_string(),
            embedding_dim: 512,
            multimodal_assets: true,
            chunk_size: 900,
            chunk_overlap: 150,
            auto_index: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmConfig {
    pub provider: LlmProviderKind,
    pub model: String,
    pub base_url: String,
    pub temperature: f32,
    pub max_tokens: u32,
    pub rag_top_k: usize,
    /// Optional env var name holding the API key (or stored encrypted in Vault as `llm-api-key`).
    pub api_key_env: String,
}

impl Default for LlmConfig {
    fn default() -> Self {
        Self {
            provider: LlmProviderKind::OpenAi,
            model: "gpt-4o-mini".to_string(),
            base_url: "https://api.openai.com/v1".to_string(),
            temperature: 0.3,
            max_tokens: 1536,
            rag_top_k: 6,
            api_key_env: "OPENAI_API_KEY".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecurityConfig {
    pub kdf_profile: KdfProfile,
    pub auto_lock_secs: u64,
    pub clipboard_clear_secs: u64,
    pub mcp_secret_policy: McpSecretPolicy,
    pub exclude_encrypted_from_index: bool,
}

impl Default for SecurityConfig {
    fn default() -> Self {
        Self {
            kdf_profile: KdfProfile::Interactive,
            auto_lock_secs: 600,
            clipboard_clear_secs: 25,
            mcp_secret_policy: McpSecretPolicy::MetadataOnly,
            exclude_encrypted_from_index: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiConfig {
    pub animations: bool,
    pub fps: u16,
    pub show_graph_labels: bool,
    pub editor: Option<String>,
    pub sidebar_width_pct: u16,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            animations: true,
            fps: 60,
            show_graph_labels: true,
            editor: None,
            sidebar_width_pct: 24,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub vault_path: PathBuf,
    pub theme: ThemeName,
    pub embeddings: EmbeddingConfig,
    pub llm: LlmConfig,
    pub security: SecurityConfig,
    pub ui: UiConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        let default_vault = dirs::document_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("courvee-vault");
        Self {
            vault_path: default_vault,
            theme: ThemeName::TokyoNight,
            embeddings: EmbeddingConfig::default(),
            llm: LlmConfig::default(),
            security: SecurityConfig::default(),
            ui: UiConfig::default(),
        }
    }
}

impl AppConfig {
    pub fn global_config_path() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("courvee-notes")
            .join("config.toml")
    }

    pub fn load_or_default(vault_override: Option<PathBuf>) -> Result<Self> {
        let path = Self::global_config_path();
        let mut cfg = if path.exists() {
            let content = fs::read_to_string(&path)
                .with_context(|| format!("Failed to read config at {}", path.display()))?;
            toml::from_str::<AppConfig>(&content).unwrap_or_default()
        } else {
            // One-time safe migration from legacy ~/.config/courvee/config.toml if it belongs to courvee-notes
            let legacy = dirs::config_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join("courvee")
                .join("config.toml");
            if legacy.exists() {
                if let Ok(content) = fs::read_to_string(&legacy) {
                    if content.contains("vault_path") {
                        if let Ok(migrated) = toml::from_str::<AppConfig>(&content) {
                            let _ = migrated.save();
                            migrated
                        } else {
                            AppConfig::default()
                        }
                    } else {
                        AppConfig::default()
                    }
                } else {
                    AppConfig::default()
                }
            } else {
                AppConfig::default()
            }
        };

        if let Some(vp) = vault_override {
            cfg.vault_path = vp;
        }
        Ok(cfg)
    }

    pub fn save(&self) -> Result<()> {
        let path = Self::global_config_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let serialized = toml::to_string_pretty(self)?;
        fs::write(&path, serialized)
            .with_context(|| format!("Failed to write config at {}", path.display()))?;
        Ok(())
    }

    pub fn index_dir(&self) -> PathBuf {
        self.vault_path.join(".courvee")
    }

    pub fn db_path(&self) -> PathBuf {
        self.index_dir().join("index.db")
    }

    pub fn secrets_vault_path(&self) -> PathBuf {
        self.vault_path.join(".courvee-vault.cvec")
    }

    pub fn resolve_editor(&self) -> String {
        self.ui
            .editor
            .clone()
            .or_else(|| std::env::var("VISUAL").ok())
            .or_else(|| std::env::var("EDITOR").ok())
            .unwrap_or_else(|| "vi".to_string())
    }

    pub fn ensure_vault_dirs(&self) -> Result<()> {
        fs::create_dir_all(&self.vault_path)?;
        fs::create_dir_all(self.index_dir())?;
        // Ensure .courvee/ is gitignored if inside a git repo or vault
        let gitignore = self.vault_path.join(".gitignore");
        if gitignore.exists() {
            let text = fs::read_to_string(&gitignore).unwrap_or_default();
            if !text.lines().any(|l| l.trim() == ".courvee/" || l.trim() == ".courvee") {
                let mut updated = text;
                if !updated.ends_with('\n') && !updated.is_empty() {
                    updated.push('\n');
                }
                updated.push_str(".courvee/\n");
                let _ = fs::write(&gitignore, updated);
            }
        }
        Ok(())
    }

    pub fn path_display(p: &Path) -> String {
        p.to_string_lossy().to_string()
    }
}
