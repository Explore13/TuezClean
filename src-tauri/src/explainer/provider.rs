//! AI providers for "Explain": the local Ollama server or a cloud API chosen by the user.
//! Request bodies and reply parsing are pure functions so every provider is unit-tested.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default,
)]
#[serde(rename_all = "snake_case")]
pub enum AiProvider {
    #[default]
    Ollama,
    Gemini,
    #[serde(rename = "openai")]
    OpenAi,
    Anthropic,
    Grok,
}

/// Cloud providers, in the order shown in Settings.
pub const CLOUD: [AiProvider; 4] = [
    AiProvider::Gemini,
    AiProvider::OpenAi,
    AiProvider::Anthropic,
    AiProvider::Grok,
];

/// Room for the six short answer lines (and a little thinking on models that think by default).
const MAX_OUTPUT_TOKENS: u32 = 2_000;
const ANTHROPIC_VERSION: &str = "2026-10-21";

/// One HTTPS request to a cloud provider. `headers` may hold the API key, so it is never logged.
pub struct CloudRequest {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl AiProvider {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ollama => "Ollama",
            Self::Gemini => "Google Gemini",
            Self::OpenAi => "OpenAI",
            Self::Anthropic => "Anthropic Claude",
            Self::Grok => "xAI Grok",
        }
    }

    /// Keychain account name for this provider's API key.
    pub fn key_account(self) -> &'static str {
        match self {
            Self::Ollama => "ollama",
            Self::Gemini => "gemini",
            Self::OpenAi => "openai",
            Self::Anthropic => "anthropic",
            Self::Grok => "grok",
        }
    }

    pub fn is_cloud(self) -> bool {
        self != Self::Ollama
    }

    /// Small, fast default model. Users can type another name in Settings.
    pub fn default_model(self) -> &'static str {
        match self {
            Self::Ollama => "",
            Self::Gemini => "gemini-flash-lite-latest",
            Self::OpenAi => "gpt-5-mini",
            Self::Anthropic => "claude-haiku-5-5",
            Self::Grok => "grok-4-fast-non-reasoning",
        }
    }

    /// The HTTPS request for one prompt. Not used for Ollama (local HTTP).
    pub fn request(self, model: &str, api_key: &str, prompt: &str) -> CloudRequest {
        let user = json!([{ "role": "user", "content": prompt }]);
        match self {
            Self::Ollama => CloudRequest {
                url: String::new(),
                headers: Vec::new(),
                body: String::new(),
            },
            Self::Gemini => CloudRequest {
                url: format!(
                    "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent"
                ),
                headers: vec![("x-goog-api-key".into(), api_key.into())],
                body: json!({
                    "contents": [{ "role": "user", "parts": [{ "text": prompt }] }],
                    "generationConfig": { "maxOutputTokens": MAX_OUTPUT_TOKENS },
                })
                .to_string(),
            },
            Self::OpenAi | Self::Grok => CloudRequest {
                url: if self == Self::OpenAi {
                    "https://api.openai.com/v1/chat/completions".into()
                } else {
                    "https://api.x.ai/v1/chat/completions".into()
                },
                headers: vec![("Authorization".into(), format!("Bearer {api_key}"))],
                body: json!({ "model": model, "messages": user }).to_string(),
            },
            Self::Anthropic => {
                let mut body = json!({
                    "model": model,
                    "max_tokens": MAX_OUTPUT_TOKENS,
                    "messages": user,
                });
                // Low effort keeps the default model quick; other models may not accept it.
                if model == self.default_model() {
                    body["output_config"] = json!({ "effort": "low" });
                }
                CloudRequest {
                    url: "https://api.anthropic.com/v1/messages".into(),
                    headers: vec![
                        ("x-api-key".into(), api_key.into()),
                        ("anthropic-version".into(), ANTHROPIC_VERSION.into()),
                    ],
                    body: body.to_string(),
                }
            }
        }
    }

    /// The answer text from a successful (2xx) reply, or `None` if the shape is unexpected.
    pub fn reply_text(self, json: &Value) -> Option<String> {
        let text = match self {
            Self::Ollama => json["response"].as_str().map(str::to_owned),
            Self::OpenAi | Self::Grok => json["choices"][0]["message"]["content"]
                .as_str()
                .map(str::to_owned),
            Self::Anthropic => join_text(json["content"].as_array()?, |b| b["type"] == "text"),
            Self::Gemini => join_text(json["candidates"][0]["content"]["parts"].as_array()?, |p| {
                p["thought"] != true
            }),
        }?;
        let trimmed = text.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    }
}

fn join_text(blocks: &[Value], keep: impl Fn(&Value) -> bool) -> Option<String> {
    let parts: Vec<&str> = blocks
        .iter()
        .filter(|b| keep(b))
        .filter_map(|b| b["text"].as_str())
        .collect();
    (!parts.is_empty()).then(|| parts.join("\n"))
}

/// The error message a provider put in a failed reply (all use `error.message`).
pub fn error_message(json: &Value) -> Option<&str> {
    json["error"]["message"]
        .as_str()
        .or_else(|| json["error"].as_str())
}

/// Model names go into URLs and request bodies: letters, digits and `. _ : / -` only.
pub fn valid_model(model: &str) -> bool {
    !model.is_empty()
        && model.len() <= 200
        && !model.contains("..")
        && model
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '/' | '-'))
}

/// API keys: printable ASCII without spaces or quotes, at most 512 characters.
pub fn valid_api_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 512
        && key
            .chars()
            .all(|c| c.is_ascii_graphic() && !matches!(c, '"' | '\'' | '\\'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(req: &CloudRequest) -> Value {
        serde_json::from_str(&req.body).unwrap()
    }

    #[test]
    fn serializes_with_stable_names() {
        assert_eq!(
            serde_json::to_string(&AiProvider::OpenAi).unwrap(),
            "\"openai\""
        );
        assert_eq!(
            serde_json::from_str::<AiProvider>("\"grok\"").unwrap(),
            AiProvider::Grok
        );
    }

    #[test]
    fn every_cloud_provider_has_a_valid_default_model() {
        for p in CLOUD {
            assert!(p.is_cloud());
            assert!(valid_model(p.default_model()), "{p:?}");
        }
        assert!(!AiProvider::Ollama.is_cloud());
    }

    #[test]
    fn requests_put_the_key_in_a_header_not_the_url_or_body() {
        for p in CLOUD {
            let req = p.request(p.default_model(), "KEY123", "hello");
            assert!(req.url.starts_with("https://"), "{p:?}");
            assert!(!req.url.contains("KEY123") && !req.body.contains("KEY123"));
            assert!(req.headers.iter().any(|(_, v)| v.contains("KEY123")));
            assert!(req.body.contains("hello"));
        }
    }

    #[test]
    fn request_shapes() {
        let a = AiProvider::Anthropic.request("claude-haiku-5-5", "k", "p");
        assert_eq!(body(&a)["output_config"]["effort"], "low");
        assert!(a.headers.iter().any(|(h, _)| h == "anthropic-version"));
        let custom = AiProvider::Anthropic.request("claude-sonnet-5-5", "k", "p");
        assert!(body(&custom).get("output_config").is_none());

        let g = AiProvider::Gemini.request("gemini-x", "k", "p");
        assert!(g.url.ends_with("/models/gemini-x:generateContent"));
        assert_eq!(body(&g)["contents"][0]["parts"][0]["text"], "p");

        let o = AiProvider::OpenAi.request("gpt-5-mini", "k", "p");
        assert_eq!(body(&o)["messages"][0]["content"], "p");
        assert!(
            AiProvider::Grok
                .request("g", "k", "p")
                .url
                .contains("api.x.ai")
        );
    }

    #[test]
    fn reads_reply_text_for_each_provider() {
        let openai = json!({"choices":[{"message":{"content":" WHAT: a cache "}}]});
        assert_eq!(
            AiProvider::OpenAi.reply_text(&openai).unwrap(),
            "WHAT: a cache"
        );
        let anthropic =
            json!({"content":[{"type":"thinking","thinking":""},{"type":"text","text":"WHAT: x"}]});
        assert_eq!(
            AiProvider::Anthropic.reply_text(&anthropic).unwrap(),
            "WHAT: x"
        );
        let gemini = json!({"candidates":[{"content":{"parts":[{"text":"plan","thought":true},{"text":"WHAT: y"}]}}]});
        assert_eq!(AiProvider::Gemini.reply_text(&gemini).unwrap(), "WHAT: y");
        assert!(AiProvider::Gemini.reply_text(&json!({})).is_none());
        assert!(
            AiProvider::OpenAi
                .reply_text(&json!({"choices":[{"message":{"content":"  "}}]}))
                .is_none()
        );
    }

    #[test]
    fn error_messages() {
        assert_eq!(
            error_message(&json!({"error":{"message":"bad key"}})),
            Some("bad key")
        );
        assert_eq!(error_message(&json!({"error":"nope"})), Some("nope"));
        assert_eq!(error_message(&json!({})), None);
    }

    #[test]
    fn validates_models_and_keys() {
        assert!(valid_model("qwen2.5-coder:14b"));
        assert!(valid_model("library/llama3"));
        assert!(!valid_model("../x"));
        assert!(!valid_model("a b"));
        assert!(!valid_model("a?key=1"));
        assert!(!valid_model(""));
        assert!(valid_api_key("sk-ant-api03_AbC-123"));
        assert!(!valid_api_key("has space"));
        assert!(!valid_api_key("quote\"d"));
        assert!(!valid_api_key(""));
    }
}
