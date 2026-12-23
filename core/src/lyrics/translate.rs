// lyrics translation providers matching android's TranslationProviders.kt
// supports Google Translate (no key), DeepL, and any OpenAI-compatible chat endpoint

use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

#[derive(Clone, Copy, Debug)]
pub struct ProviderInfo {
    pub id: &'static str,
    pub label: &'static str,
    pub chat_url: &'static str,
    pub default_model: &'static str,
    pub needs_key: bool,
    pub is_ai: bool,
}

pub const PROVIDERS: &[ProviderInfo] = &[
    ProviderInfo { id: "Google", label: "Google Translate", chat_url: "", default_model: "", needs_key: false, is_ai: false },
    ProviderInfo { id: "DeepL", label: "DeepL", chat_url: "", default_model: "", needs_key: true, is_ai: false },
    ProviderInfo { id: "OpenRouter", label: "OpenRouter", chat_url: "https://openrouter.ai/api/v1/chat/completions", default_model: "openrouter/auto", needs_key: true, is_ai: true },
    ProviderInfo { id: "OpenAI", label: "OpenAI", chat_url: "https://api.openai.com/v1/chat/completions", default_model: "gpt-4o-mini", needs_key: true, is_ai: true },
    ProviderInfo { id: "Gemini", label: "Google Gemini", chat_url: "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions", default_model: "gemini-2.5-flash", needs_key: true, is_ai: true },
    ProviderInfo { id: "Claude", label: "Anthropic Claude", chat_url: "https://api.anthropic.com/v1/chat/completions", default_model: "claude-haiku-4-5", needs_key: true, is_ai: true },
    ProviderInfo { id: "Groq", label: "Groq", chat_url: "https://api.groq.com/openai/v1/chat/completions", default_model: "llama-3.3-70b-versatile", needs_key: true, is_ai: true },
    ProviderInfo { id: "DeepSeek", label: "DeepSeek", chat_url: "https://api.deepseek.com/chat/completions", default_model: "deepseek-chat", needs_key: true, is_ai: true },
    ProviderInfo { id: "Mistral", label: "Mistral", chat_url: "https://api.mistral.ai/v1/chat/completions", default_model: "mistral-small-latest", needs_key: true, is_ai: true },
    ProviderInfo { id: "Ollama", label: "Ollama (local)", chat_url: "http://localhost:11434/v1/chat/completions", default_model: "llama3.2", needs_key: false, is_ai: true },
    ProviderInfo { id: "Custom", label: "Custom", chat_url: "", default_model: "", needs_key: false, is_ai: true },
];

pub fn provider_by_id(id: &str) -> &'static ProviderInfo {
    PROVIDERS.iter().find(|p| p.id.eq_ignore_ascii_case(id)).unwrap_or(&PROVIDERS[0])
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslateConfig {
    pub provider: String,
    pub target_lang: String,
    pub api_key: String,
    pub base_url: String,
    pub model: String,
}

impl TranslateConfig {
    pub fn chat_url(&self) -> String {
        let p = provider_by_id(&self.provider);
        let typed = self.base_url.trim();
        if p.id == "Custom" || (p.id == "Ollama" && !typed.is_empty()) {
            if typed.ends_with("/chat/completions") {
                typed.to_string()
            } else {
                format!("{}/chat/completions", typed.trim_end_matches('/'))
            }
        } else {
            p.chat_url.to_string()
        }
    }
}

// plain http only on localhost or private LAN (e.g. Ollama); everything else must use https
pub fn allows_url(raw: &str) -> bool {
    let Ok(url) = url::Url::parse(raw) else { return false };
    match url.scheme() {
        "https" => true,
        "http" => {
            let Some(host) = url.host_str() else { return false };
            host == "localhost"
                || host == "127.0.0.1"
                || host == "::1"
                || host == "[::1]"
                || host.ends_with(".local")
                || is_private_ipv4(host)
        }
        _ => false,
    }
}

fn is_private_ipv4(host: &str) -> bool {
    let parts: Vec<u8> = host.split('.').filter_map(|p| p.parse().ok()).collect();
    if parts.len() != 4 {
        return false;
    }
    parts[0] == 10 || (parts[0] == 192 && parts[1] == 168) || (parts[0] == 172 && (16..=31).contains(&parts[1]))
}

pub struct TranslateCache {
    map: Mutex<HashMap<(String, String, String), Vec<String>>>,
}

impl Default for TranslateCache {
    fn default() -> Self {
        Self { map: Mutex::new(HashMap::new()) }
    }
}

impl TranslateCache {
    pub fn get(&self, song_id: &str, target_lang: &str, provider: &str) -> Option<Vec<String>> {
        self.map.lock().ok()?.get(&(song_id.into(), target_lang.into(), provider.into())).cloned()
    }

    pub fn insert(&self, song_id: String, target_lang: String, provider: String, lines: Vec<String>) {
        if let Ok(mut m) = self.map.lock() {
            if m.len() >= 64 {
                if let Some(k) = m.keys().next().cloned() {
                    m.remove(&k);
                }
            }
            m.insert((song_id, target_lang, provider), lines);
        }
    }
}

pub async fn translate_lines(http: &Client, cfg: &TranslateConfig, lines: &[String]) -> Result<Vec<String>, String> {
    if lines.is_empty() {
        return Ok(Vec::new());
    }
    let lang = if cfg.target_lang.trim().is_empty() { "en" } else { cfg.target_lang.trim() };
    let p = provider_by_id(&cfg.provider);
    if p.id == "Google" {
        return google_translate(http, lang, lines).await;
    }
    if p.id == "DeepL" {
        return deepl_translate(http, &cfg.api_key, lang, lines).await;
    }
    openai_translate(http, cfg, p, lang, lines).await
}

async fn google_translate(http: &Client, target_lang: &str, lines: &[String]) -> Result<Vec<String>, String> {
    let joined = lines.join("\n");
    let resp = http
        .get("https://translate.googleapis.com/translate_a/single")
        .query(&[("client", "gtx"), ("sl", "auto"), ("tl", target_lang), ("dt", "t"), ("q", &joined)])
        .timeout(Duration::from_secs(12))
        .send()
        .await
        .map_err(|e| format!("Google Translate failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Google Translate returned HTTP {}", resp.status().as_u16()));
    }
    let body: Value = resp.json().await.map_err(|e| format!("Bad translation response: {e}"))?;
    let mut out = String::new();
    if let Some(arr) = body.get(0).and_then(Value::as_array) {
        for seg in arr {
            if let Some(s) = seg.get(0).and_then(Value::as_str) {
                out.push_str(s);
            }
        }
    }
    Ok(align_lines(&out, lines.len()))
}

async fn deepl_translate(http: &Client, api_key: &str, target_lang: &str, lines: &[String]) -> Result<Vec<String>, String> {
    let key = api_key.trim();
    if key.is_empty() {
        return Err("Add a DeepL API key in Settings -> Now playing.".into());
    }
    let host = if key.ends_with(":fx") { "https://api-free.deepl.com/v2/translate" } else { "https://api.deepl.com/v2/translate" };
    let resp = http
        .post(host)
        .header("Authorization", format!("DeepL-Auth-Key {key}"))
        .json(&json!({ "text": lines, "target_lang": target_lang.to_uppercase() }))
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(|e| format!("DeepL failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("DeepL returned HTTP {}", resp.status().as_u16()));
    }
    let body: Value = resp.json().await.map_err(|e| format!("Bad DeepL response: {e}"))?;
    let items = body.get("translations").and_then(Value::as_array).ok_or("Missing DeepL translations")?;
    let out: Vec<String> = items.iter().map(|t| t.get("text").and_then(Value::as_str).unwrap_or_default().to_string()).collect();
    Ok(out)
}

async fn openai_translate(http: &Client, cfg: &TranslateConfig, p: &ProviderInfo, target_lang: &str, lines: &[String]) -> Result<Vec<String>, String> {
    if p.needs_key && cfg.api_key.trim().is_empty() {
        return Err(format!("Add an API key for {} in Settings -> Now playing.", p.label));
    }
    let url = cfg.chat_url();
    if !allows_url(&url) {
        return Err("Translation URL must use https:// (or localhost/LAN http://).".into());
    }
    let model = if cfg.model.trim().is_empty() { p.default_model } else { cfg.model.trim() };
    let prompt = format!(
        "Translate each lyric line into language code '{target_lang}'. Return ONLY the translated lines in exact order, one per line, with no numbering or commentary.\n\n{}",
        lines.join("\n")
    );
    let mut req = http
        .post(&url)
        .json(&json!({
            "model": model,
            "messages": [{ "role": "user", "content": prompt }],
            "temperature": 0.2
        }))
        .timeout(Duration::from_secs(25));
    if !cfg.api_key.trim().is_empty() {
        req = req.bearer_auth(cfg.api_key.trim());
    }
    let resp = req.send().await.map_err(|e| format!("{} failed: {e}", p.label))?;
    if !resp.status().is_success() {
        return Err(format!("{} returned HTTP {}", p.label, resp.status().as_u16()));
    }
    let body: Value = resp.json().await.map_err(|e| format!("Bad {} response: {e}", p.label))?;
    let content = body
        .pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{} returned no text.", p.label))?;
    Ok(align_lines(content.trim(), lines.len()))
}

fn align_lines(text: &str, expected: usize) -> Vec<String> {
    let mut out: Vec<String> = text.lines().map(|l| l.trim().to_string()).collect();
    out.resize(expected, String::new());
    out.truncate(expected);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_guard_allows_https_and_local_http_only() {
        assert!(allows_url("https://api.openai.com/v1/chat/completions"));
        assert!(allows_url("http://localhost:11434/v1/chat/completions"));
        assert!(allows_url("http://127.0.0.1:8080/v1/chat/completions"));
        assert!(allows_url("http://192.168.1.50:11434/v1/chat/completions"));
        assert!(!allows_url("http://example.com/v1/chat/completions"));
        assert!(!allows_url("file:///etc/passwd"));
    }

    #[test]
    fn align_lines_pads_or_truncates_to_expected() {
        assert_eq!(align_lines("a\nb", 3), vec!["a", "b", ""]);
        assert_eq!(align_lines("a\nb\nc\nd", 2), vec!["a", "b"]);
    }
}
