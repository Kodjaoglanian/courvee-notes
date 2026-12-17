use anyhow::{anyhow, Context, Result};
use courvee_core::{LlmConfig, LlmProviderKind, Vault};
use courvee_index::{Embedder, SearchHit, SearchIndex, SearchMode};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
    #[serde(default, skip_serializing)]
    pub thinking: Option<String>,
    #[serde(default, skip_serializing)]
    pub retrieved_notes: Vec<String>,
}

#[derive(Debug, Clone)]
pub enum AiStreamEvent {
    Status(String),
    Retrieved(Vec<SearchHit>),
    ThinkingDelta(String),
    ContentDelta(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RagAnswer {
    pub answer: String,
    pub citations: Vec<SearchHit>,
}

pub struct LlmClient {
    http: reqwest::Client,
    pub config: LlmConfig,
    api_key: Option<String>,
}

impl LlmClient {
    pub fn new(config: LlmConfig, api_key_override: Option<String>) -> Self {
        let env_or_literal = {
            let raw = config.api_key_env.trim();
            if raw.is_empty() {
                None
            } else if let Ok(val) = std::env::var(raw) {
                if val.trim().is_empty() { None } else { Some(val) }
            } else if raw.starts_with("sk-")
                || raw.starts_with("pk-")
                || raw.chars().any(|c| c.is_ascii_lowercase() || c == '-')
            {
                // User pasted a literal API key directly into the field
                Some(raw.to_string())
            } else {
                None
            }
        };

        let api_key = api_key_override
            .filter(|k| !k.trim().is_empty())
            .or(env_or_literal);

        Self {
            http: reqwest::Client::new(),
            config,
            api_key,
        }
    }

    fn is_local_endpoint(&self) -> bool {
        let u = self.config.base_url.to_lowercase();
        u.contains("localhost") || u.contains("127.0.0.1") || u.contains("0.0.0.0")
    }

    pub fn has_credentials(&self) -> bool {
        match self.config.provider {
            LlmProviderKind::Ollama => true,
            LlmProviderKind::OpenAi => self.api_key.is_some() || self.is_local_endpoint(),
            LlmProviderKind::Anthropic => self.api_key.is_some(),
        }
    }

    pub async fn chat(&self, system_prompt: &str, messages: &[ChatMessage]) -> Result<String> {
        match self.config.provider {
            LlmProviderKind::OpenAi => self.chat_openai(system_prompt, messages).await,
            LlmProviderKind::Anthropic => self.chat_anthropic(system_prompt, messages).await,
            LlmProviderKind::Ollama => self.chat_ollama(system_prompt, messages).await,
        }
    }

    async fn chat_openai(&self, system_prompt: &str, messages: &[ChatMessage]) -> Result<String> {
        let key = match self.api_key.as_deref() {
            Some(k) => Some(k),
            None if self.is_local_endpoint() => None,
            None => {
                return Err(anyhow!(
                    "Missing API key. Set env `{}`, paste a key, or store a Vault entry named `llm-api-key`.",
                    self.config.api_key_env
                ));
            }
        };

        let mut all_msgs = Vec::with_capacity(messages.len() + 1);
        all_msgs.push(ChatMessage {
            role: "system".to_string(),
            content: system_prompt.to_string(),
            thinking: None,
            retrieved_notes: Vec::new(),
        });
        all_msgs.extend_from_slice(messages);

        #[derive(Serialize)]
        struct Req<'a> {
            model: &'a str,
            messages: &'a [ChatMessage],
            temperature: f32,
            max_tokens: u32,
        }
        #[derive(Deserialize)]
        struct ChoiceMsg {
            content: Option<String>,
            reasoning_content: Option<String>,
        }
        #[derive(Deserialize)]
        struct Choice {
            message: ChoiceMsg,
        }
        #[derive(Deserialize)]
        struct Resp {
            choices: Vec<Choice>,
        }

        let url = format!("{}/chat/completions", self.config.base_url.trim_end_matches('/'));
        let mut req = self.http.post(&url).json(&Req {
            model: &self.config.model,
            messages: &all_msgs,
            temperature: self.config.temperature,
            max_tokens: self.config.max_tokens,
        });
        if let Some(k) = key {
            req = req.bearer_auth(k);
        }
        let resp = req
            .send()
            .await
            .context("OpenAI-compatible request failed")?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            return Err(anyhow!("LLM HTTP {status}: {body}"));
        }

        let parsed: Resp = resp.json().await?;
        let text = parsed
            .choices
            .into_iter()
            .next()
            .and_then(|c| {
                let main = c.message.content.unwrap_or_default();
                if !main.trim().is_empty() {
                    Some(main)
                } else {
                    c.message
                        .reasoning_content
                        .filter(|r| !r.trim().is_empty())
                }
            })
            .ok_or_else(|| {
                anyhow!(
                    "Model returned an empty response (try lowering RAG Top-K in [6 Settings] if using a small local model)"
                )
            })?;
        Ok(text)
    }

    async fn chat_anthropic(&self, system_prompt: &str, messages: &[ChatMessage]) -> Result<String> {
        let key = self.api_key.as_deref().ok_or_else(|| {
            anyhow!(
                "Missing Anthropic API key. Set env `{}` or store `llm-api-key` in Vault.",
                self.config.api_key_env
            )
        })?;

        #[derive(Serialize)]
        struct Req<'a> {
            model: &'a str,
            max_tokens: u32,
            temperature: f32,
            system: &'a str,
            messages: &'a [ChatMessage],
        }
        #[derive(Deserialize)]
        struct ContentBlock {
            text: Option<String>,
        }
        #[derive(Deserialize)]
        struct Resp {
            content: Vec<ContentBlock>,
        }

        let base = if self.config.base_url.contains("openai") {
            "https://api.anthropic.com/v1"
        } else {
            self.config.base_url.trim_end_matches('/')
        };
        let url = format!("{base}/messages");

        let resp = self
            .http
            .post(&url)
            .header("x-api-key", key)
            .header("anthropic-version", "2023-06-01")
            .json(&Req {
                model: &self.config.model,
                max_tokens: self.config.max_tokens,
                temperature: self.config.temperature,
                system: system_prompt,
                messages,
            })
            .send()
            .await
            .context("Anthropic request failed")?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            return Err(anyhow!("Anthropic HTTP {status}: {body}"));
        }

        let parsed: Resp = resp.json().await?;
        let text = parsed
            .content
            .into_iter()
            .filter_map(|b| b.text)
            .collect::<Vec<_>>()
            .join("\n");
        if text.is_empty() {
            Err(anyhow!("Empty Anthropic response"))
        } else {
            Ok(text)
        }
    }

    async fn chat_ollama(&self, system_prompt: &str, messages: &[ChatMessage]) -> Result<String> {
        let mut all_msgs = Vec::with_capacity(messages.len() + 1);
        all_msgs.push(ChatMessage {
            role: "system".to_string(),
            content: system_prompt.to_string(),
            thinking: None,
            retrieved_notes: Vec::new(),
        });
        all_msgs.extend_from_slice(messages);

        #[derive(Serialize)]
        struct Req<'a> {
            model: &'a str,
            messages: &'a [ChatMessage],
            stream: bool,
        }
        #[derive(Deserialize)]
        struct Msg {
            content: String,
        }
        #[derive(Deserialize)]
        struct Resp {
            message: Msg,
        }

        let url = format!("{}/api/chat", self.config.base_url.trim_end_matches('/'));
        let resp = self
            .http
            .post(&url)
            .json(&Req {
                model: &self.config.model,
                messages: &all_msgs,
                stream: false,
            })
            .send()
            .await
            .context("Ollama chat request failed")?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            return Err(anyhow!("Ollama HTTP {status}: {body}"));
        }
        let parsed: Resp = resp.json().await?;
        Ok(parsed.message.content)
    }

    /// Retrieve top-K notes via hybrid search and answer the user's question grounded in the vault.
    pub async fn ask_vault(
        &self,
        vault: &Vault,
        index: &SearchIndex,
        embedder: &Embedder,
        question: &str,
        history: &[ChatMessage],
    ) -> Result<RagAnswer> {
        let hits = index
            .search(vault, embedder, question, SearchMode::Hybrid, self.config.rag_top_k)
            .await?;

        let mut context_buf = String::new();
        for (i, hit) in hits.iter().enumerate() {
            if let Some(note) = vault.get_note(&hit.rel_path) {
                let excerpt: String = note.body_plain.chars().take(1000).collect();
                context_buf.push_str(&format!(
                    "### [{}] {} (path: `{}`)\nTags: {}\n{}\n\n",
                    i + 1,
                    note.title,
                    note.rel_path,
                    note.tags.join(", "),
                    excerpt
                ));
            }
        }

        let system = format!(
            "You are Courvee Memory, an intelligent personal knowledge base assistant.\n\
             Answer using the retrieved vault notes below. Always cite notes with [[path]] wikilinks.\n\
             Respond in the same language as the user's question. Be concise, accurate, and actionable.\n\
             If the vault does not contain the answer, say so honestly.\n\n\
             === RETRIEVED VAULT CONTEXT ===\n{context_buf}"
        );

        let mut msgs = history.to_vec();
        msgs.push(ChatMessage {
            role: "user".to_string(),
            content: question.to_string(),
            thinking: None,
            retrieved_notes: Vec::new(),
        });

        let answer = self.chat(&system, &msgs).await?;
        Ok(RagAnswer {
            answer,
            citations: hits,
        })
    }

    /// Streaming RAG query: emits live status, retrieved notes, thinking/reasoning tokens,
    /// and answer tokens as they arrive.
    pub async fn ask_vault_streaming(
        &self,
        vault: &Vault,
        index: &SearchIndex,
        embedder: &Embedder,
        question: &str,
        history: &[ChatMessage],
        tx: mpsc::UnboundedSender<AiStreamEvent>,
    ) -> Result<RagAnswer> {
        let _ = tx.send(AiStreamEvent::Status(
            "Searching vault (Hybrid BM25 + Vector + Graph)...".to_string(),
        ));

        let hits = index
            .search(
                vault,
                embedder,
                question,
                SearchMode::Hybrid,
                self.config.rag_top_k,
            )
            .await?;

        let _ = tx.send(AiStreamEvent::Retrieved(hits.clone()));

        let mut context_buf = String::new();
        for (i, hit) in hits.iter().enumerate() {
            if let Some(note) = vault.get_note(&hit.rel_path) {
                let excerpt: String = note.body_plain.chars().take(1000).collect();
                context_buf.push_str(&format!(
                    "### [{}] {} (path: `{}`)\nTags: {}\n{}\n\n",
                    i + 1,
                    note.title,
                    note.rel_path,
                    note.tags.join(", "),
                    excerpt
                ));
            }
        }

        let _ = tx.send(AiStreamEvent::Status(format!(
            "Passing {} notes to {}...",
            hits.len(),
            self.config.model
        )));

        let system = format!(
            "You are Courvee Memory, an intelligent personal knowledge base assistant.\n\
             Answer using the retrieved vault notes below. Always cite notes with [[path]] wikilinks.\n\
             Respond in the same language as the user's question. Be concise, accurate, and actionable.\n\
             If the vault does not contain the answer, say so honestly.\n\n\
             === RETRIEVED VAULT CONTEXT ===\n{context_buf}"
        );

        let mut msgs = history.to_vec();
        msgs.push(ChatMessage {
            role: "user".to_string(),
            content: question.to_string(),
            thinking: None,
            retrieved_notes: Vec::new(),
        });

        let answer = match self.config.provider {
            LlmProviderKind::OpenAi => self.chat_openai_stream(&system, &msgs, &tx).await?,
            _ => {
                let full = self.chat(&system, &msgs).await?;
                let _ = tx.send(AiStreamEvent::ContentDelta(full.clone()));
                full
            }
        };

        Ok(RagAnswer {
            answer,
            citations: hits,
        })
    }

    async fn chat_openai_stream(
        &self,
        system_prompt: &str,
        messages: &[ChatMessage],
        tx: &mpsc::UnboundedSender<AiStreamEvent>,
    ) -> Result<String> {
        let key = match self.api_key.as_deref() {
            Some(k) => Some(k),
            None if self.is_local_endpoint() => None,
            None => {
                return Err(anyhow!(
                    "Missing API key. Set env `{}`, paste a key, or store a Vault entry named `llm-api-key`.",
                    self.config.api_key_env
                ));
            }
        };

        let mut all_msgs = Vec::with_capacity(messages.len() + 1);
        all_msgs.push(ChatMessage {
            role: "system".to_string(),
            content: system_prompt.to_string(),
            thinking: None,
            retrieved_notes: Vec::new(),
        });
        all_msgs.extend_from_slice(messages);

        #[derive(Serialize)]
        struct Req<'a> {
            model: &'a str,
            messages: &'a [ChatMessage],
            temperature: f32,
            max_tokens: u32,
            stream: bool,
        }
        #[derive(Deserialize)]
        struct Delta {
            content: Option<String>,
            reasoning_content: Option<String>,
        }
        #[derive(Deserialize)]
        struct StreamChoice {
            delta: Delta,
        }
        #[derive(Deserialize)]
        struct StreamChunk {
            choices: Vec<StreamChoice>,
        }

        let url = format!("{}/chat/completions", self.config.base_url.trim_end_matches('/'));
        let mut req = self.http.post(&url).json(&Req {
            model: &self.config.model,
            messages: &all_msgs,
            temperature: self.config.temperature,
            max_tokens: self.config.max_tokens,
            stream: true,
        });
        if let Some(k) = key {
            req = req.bearer_auth(k);
        }

        let resp = req
            .send()
            .await
            .context("OpenAI-compatible stream request failed")?;
        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            return Err(anyhow!("LLM HTTP {status}: {body}"));
        }

        let mut stream = resp.bytes_stream();
        let mut buf = String::new();
        let mut full_content = String::new();
        let mut full_thinking = String::new();
        let mut in_think_tag = false;

        while let Some(chunk_res) = stream.next().await {
            let bytes = chunk_res.context("Stream read error")?;
            buf.push_str(&String::from_utf8_lossy(&bytes));

            while let Some(nl) = buf.find('\n') {
                let line = buf[..nl].trim().to_string();
                buf.drain(..=nl);

                let Some(data) = line.strip_prefix("data:") else {
                    continue;
                };
                let data = data.trim();
                if data.is_empty() || data == "[DONE]" {
                    continue;
                }
                if let Ok(parsed) = serde_json::from_str::<StreamChunk>(data) {
                    if let Some(choice) = parsed.choices.into_iter().next() {
                        if let Some(rc) = choice.delta.reasoning_content {
                            if !rc.is_empty() {
                                full_thinking.push_str(&rc);
                                let _ = tx.send(AiStreamEvent::ThinkingDelta(rc));
                            }
                        }
                        if let Some(c) = choice.delta.content {
                            if !c.is_empty() {
                                // Handle models that emit <think>...</think> inside content
                                if c.contains("<think>") {
                                    in_think_tag = true;
                                    let cleaned = c.replace("<think>", "");
                                    if !cleaned.is_empty() {
                                        full_thinking.push_str(&cleaned);
                                        let _ = tx.send(AiStreamEvent::ThinkingDelta(cleaned));
                                    }
                                } else if c.contains("</think>") {
                                    in_think_tag = false;
                                    let cleaned = c.replace("</think>", "");
                                    if !cleaned.is_empty() {
                                        full_content.push_str(&cleaned);
                                        let _ = tx.send(AiStreamEvent::ContentDelta(cleaned));
                                    }
                                } else if in_think_tag {
                                    full_thinking.push_str(&c);
                                    let _ = tx.send(AiStreamEvent::ThinkingDelta(c));
                                } else {
                                    full_content.push_str(&c);
                                    let _ = tx.send(AiStreamEvent::ContentDelta(c));
                                }
                            }
                        }
                    }
                }
            }
        }

        if full_content.trim().is_empty() && !full_thinking.trim().is_empty() {
            let _ = tx.send(AiStreamEvent::ContentDelta(full_thinking.clone()));
            return Ok(full_thinking);
        }
        if full_content.trim().is_empty() {
            return Err(anyhow!(
                "Model returned an empty response (try lowering RAG Top-K in [6 Settings])"
            ));
        }
        Ok(full_content)
    }
}
