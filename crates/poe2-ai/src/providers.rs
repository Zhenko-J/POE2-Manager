//! One question, one answer, for each provider. Request shapes read in their documentation
//! on 2026-12-23.

use serde_json::{Value, json};

use crate::{AiError, AiReply, AiTransport};

const CLAUDE_URL: &str = "https://api.anthropic.com/v1/messages";
const CLAUDE_MODEL: &str = "claude-opus-5-6";
const CLAUDE_VERSION: &str = "2026-10-21";
/// Another Claude model answers when the first one declines by mistake.
const CLAUDE_FALLBACK: &str = "server-side-fallback-2026-07-01";
/// Thinking included; an answer is a few hundred tokens.
const CLAUDE_MAX_TOKENS: u32 = 16_000;
const OPENAI_URL: &str = "https://api.openai.com/v1/responses";
const OPENAI_MODELS_URL: &str = "https://api.openai.com/v1/models";
const OPENAI_MODEL: &str = "gpt-6.3-astra";
const GEMINI_URL: &str = "https://generativelanguage.googleapis.com/v1beta/interactions";
const GEMINI_MODEL: &str = "gemini-3.8-flash";
const GEMINI_REVISION: &str = "2026-05-20";
const JSON: &str = "application/json";
/// Longest part of a provider's error text shown.
const MAX_DETAIL: usize = 200;

/// What to send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prompt {
    /// How to answer.
    pub instructions: String,
    /// Facts, earlier exchanges and the question.
    pub input: String,
}

/// Who answers, and with what right.
#[derive(Clone, PartialEq, Eq)]
pub enum Credential {
    /// Claude API key.
    ClaudeKey(String),
    /// OpenAI API key.
    OpenAiKey(String),
    /// Gemini API key.
    GeminiKey(String),
    /// Access token of a ChatGPT account that allowed the use of its plan.
    ChatGptToken(String),
}

/// Never shows the secret.
impl std::fmt::Debug for Credential {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Credential({})", self.provider())
    }
}

impl Credential {
    /// Name shown to the player.
    #[must_use]
    pub fn provider(&self) -> &'static str {
        match self {
            Self::ClaudeKey(_) => "Claude",
            Self::OpenAiKey(_) => "OpenAI",
            Self::GeminiKey(_) => "Gemini",
            Self::ChatGptToken(_) => "ChatGPT",
        }
    }
}

/// The answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    /// Plain text.
    pub text: String,
    /// Model that answered.
    pub model: String,
}

/// Asks once; nothing is retried, because each request can cost the player money.
///
/// # Errors
///
/// See [`AiError`].
pub fn ask(
    transport: &impl AiTransport,
    credential: &Credential,
    prompt: &Prompt,
) -> Result<Answer, AiError> {
    let provider = credential.provider();
    let (text, model) = match credential {
        Credential::ClaudeKey(key) => {
            let body = json!({
                "model": CLAUDE_MODEL,
                "max_tokens": CLAUDE_MAX_TOKENS,
                "thinking": {"type": "adaptive"},
                "output_config": {"effort": "medium"},
                "fallbacks": "default",
                "system": prompt.instructions,
                "messages": [{"role": "user", "content": prompt.input}],
            });
            let headers = [
                ("x-api-key", key.as_str()),
                ("anthropic-version", CLAUDE_VERSION),
                ("anthropic-beta", CLAUDE_FALLBACK),
            ];
            let reply = send(transport, provider, CLAUDE_URL, &headers, &body)?;
            (claude_text(&reply)?, claude_model(&reply))
        }
        Credential::GeminiKey(key) => {
            let body = json!({
                "model": GEMINI_MODEL,
                "system_instruction": prompt.instructions,
                "input": prompt.input,
                "store": false,
            });
            let headers = [
                ("x-goog-api-key", key.as_str()),
                ("Api-Revision", GEMINI_REVISION),
            ];
            let reply = send(transport, provider, GEMINI_URL, &headers, &body)?;
            (gemini_text(&reply), GEMINI_MODEL.to_owned())
        }
        Credential::OpenAiKey(key) => {
            let text = openai(transport, provider, key, OPENAI_MODEL, prompt)?;
            (text, OPENAI_MODEL.to_owned())
        }
        Credential::ChatGptToken(token) => {
            let model = chatgpt_model(transport, token)?;
            (openai(transport, provider, token, &model, prompt)?, model)
        }
    };
    if text.trim().is_empty() {
        return Err(AiError::Provider {
            provider,
            status: 200,
            detail: "the answer is empty".to_owned(),
        });
    }
    Ok(Answer {
        text: text.trim().to_owned(),
        model,
    })
}

fn send(
    transport: &impl AiTransport,
    provider: &'static str,
    url: &str,
    headers: &[(&str, &str)],
    body: &Value,
) -> Result<AiReply, AiError> {
    let reply = transport
        .post(url, headers, JSON, &body.to_string())
        .map_err(|reason| AiError::Network { provider, reason })?;
    check(provider, reply)
}

fn check(provider: &'static str, reply: AiReply) -> Result<AiReply, AiError> {
    if reply.status == 200 {
        return Ok(reply);
    }
    let body: Value = serde_json::from_str(&reply.body).unwrap_or_default();
    // Gemini wraps its error in a list.
    let body = body.get(0).unwrap_or(&body);
    Err(failure(provider, reply.status, body))
}

/// Turns an error body into words. The three providers use `error.message`; ChatGPT's
/// admission check uses `detail`.
fn failure(provider: &'static str, status: u16, body: &Value) -> AiError {
    let error = body.get("error").unwrap_or(body);
    let text = |value: &Value| value.as_str().map(str::to_owned);
    let detail: String = error
        .get("message")
        .and_then(text)
        .or_else(|| body.get("detail").and_then(text))
        .unwrap_or_default()
        .chars()
        .take(MAX_DETAIL)
        .collect();
    let code = error.get("code").and_then(Value::as_str).unwrap_or("");
    let bad_gemini_key = error
        .get("details")
        .and_then(Value::as_array)
        .is_some_and(|details| details.iter().any(|d| d["reason"] == "API_KEY_INVALID"));
    if bad_gemini_key || status == 401 {
        // The detail may quote a part of the key: it is not repeated.
        return AiError::Refused(provider);
    }
    if status == 402 || status == 429 || code.ends_with("usage_limit_exceeded") {
        return AiError::Limit { provider, detail };
    }
    if status >= 500 || code.ends_with("unavailable") {
        return AiError::Busy(provider);
    }
    AiError::Provider {
        provider,
        status,
        detail,
    }
}

fn claude_text(reply: &AiReply) -> Result<String, AiError> {
    let body: Value = serde_json::from_str(&reply.body).unwrap_or_default();
    match body["stop_reason"].as_str() {
        Some("refusal") => return Err(AiError::Declined("Claude")),
        Some("max_tokens") => {
            return Ok(format!(
                "{}\n(cut: the answer was too long)",
                texts(&body["content"])
            ));
        }
        _ => {}
    }
    Ok(texts(&body["content"]))
}

/// The model that answered: another one can stand in for the one asked.
fn claude_model(reply: &AiReply) -> String {
    let body: Value = serde_json::from_str(&reply.body).unwrap_or_default();
    body["model"].as_str().unwrap_or(CLAUDE_MODEL).to_owned()
}

/// Every `text` block of a list of blocks.
fn texts(blocks: &Value) -> String {
    let blocks = blocks.as_array().map(Vec::as_slice).unwrap_or_default();
    blocks
        .iter()
        .filter(|block| block["type"] == "text")
        .filter_map(|block| block["text"].as_str())
        .collect()
}

fn gemini_text(reply: &AiReply) -> String {
    let body: Value = serde_json::from_str(&reply.body).unwrap_or_default();
    let steps = body["steps"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    steps
        .iter()
        .filter(|step| step["type"] == "model_output")
        .map(|step| texts(&step["content"]))
        .collect()
}

/// The same request serves a key and a ChatGPT account: the second accepts only streamed,
/// unstored requests.
fn openai(
    transport: &impl AiTransport,
    provider: &'static str,
    secret: &str,
    model: &str,
    prompt: &Prompt,
) -> Result<String, AiError> {
    let body = json!({
        "model": model,
        "instructions": prompt.instructions,
        "input": [{"role": "user", "content": prompt.input}],
        "store": false,
        "stream": true,
    });
    let bearer = format!("Bearer {secret}");
    let headers = [("Authorization", bearer.as_str())];
    let reply = send(transport, provider, OPENAI_URL, &headers, &body)?;
    openai_text(provider, &reply.body)
}

/// Reads the events of a streamed answer; only `response.completed` makes it valid.
fn openai_text(provider: &'static str, stream: &str) -> Result<String, AiError> {
    let (mut text, mut completed) = (String::new(), false);
    for line in stream.lines() {
        let Some(data) = line.strip_prefix("data:") else {
            continue;
        };
        let event: Value = serde_json::from_str(data.trim()).unwrap_or_default();
        match event["type"].as_str().unwrap_or("") {
            "response.output_text.delta" => text.push_str(event["delta"].as_str().unwrap_or("")),
            "response.refusal.done" => return Err(AiError::Declined(provider)),
            "response.completed" => completed = true,
            "response.failed" | "response.incomplete" => {
                return Err(failure(provider, 200, &event["response"]));
            }
            "error" => return Err(failure(provider, 200, &event)),
            _ => {}
        }
    }
    if completed {
        Ok(text)
    } else {
        Err(AiError::Network {
            provider,
            reason: "the answer was cut".to_owned(),
        })
    }
}

/// The first model the account shows: OpenAI lists them in its own order of preference.
fn chatgpt_model(transport: &impl AiTransport, token: &str) -> Result<String, AiError> {
    let provider = "ChatGPT";
    let bearer = format!("Bearer {token}");
    let reply = transport
        .get(OPENAI_MODELS_URL, &[("Authorization", bearer.as_str())])
        .map_err(|reason| AiError::Network { provider, reason })?;
    let reply = check(provider, reply)?;
    let body: Value = serde_json::from_str(&reply.body).unwrap_or_default();
    let models = body["models"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    models
        .iter()
        .find(|model| model["visibility"] == "list")
        .and_then(|model| model["slug"].as_str())
        .map(str::to_owned)
        .ok_or_else(|| AiError::Provider {
            provider,
            status: 200,
            detail: "this account has no model to offer".to_owned(),
        })
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    /// Answers in order and remembers what was sent.
    struct Fake {
        replies: RefCell<Vec<AiReply>>,
        sent: RefCell<Vec<(String, String, String)>>,
    }

    impl Fake {
        fn new(replies: &[(u16, &str)]) -> Self {
            let replies = replies.iter().rev();
            Self {
                replies: RefCell::new(
                    replies
                        .map(|(status, body)| AiReply {
                            status: *status,
                            body: (*body).to_owned(),
                        })
                        .collect(),
                ),
                sent: RefCell::default(),
            }
        }

        fn answer(&self, url: &str, headers: &[(&str, &str)], body: &str) -> AiReply {
            self.sent
                .borrow_mut()
                .push((url.to_owned(), format!("{headers:?}"), body.to_owned()));
            self.replies.borrow_mut().pop().expect("a reply")
        }
    }

    impl AiTransport for Fake {
        fn post(
            &self,
            url: &str,
            headers: &[(&str, &str)],
            _: &str,
            body: &str,
        ) -> Result<AiReply, String> {
            Ok(self.answer(url, headers, body))
        }

        fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<AiReply, String> {
            Ok(self.answer(url, headers, ""))
        }
    }

    fn prompt() -> Prompt {
        Prompt {
            instructions: "Be brief".to_owned(),
            input: "Which ring?".to_owned(),
        }
    }

    const STREAM: &str = "event: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"delta\":\"Buy \"}\n\n\
        data: {\"type\":\"response.output_text.delta\",\"delta\":\"life.\"}\n\ndata: {\"type\":\"response.completed\",\"response\":{}}\n\n";

    #[test]
    fn claude_answers_without_its_thinking() {
        let fake = Fake::new(&[(
            200,
            r#"{"stop_reason":"end_turn","content":[{"type":"thinking","thinking":""},{"type":"text","text":"Buy life. "}]}"#,
        )]);

        let answer = ask(&fake, &Credential::ClaudeKey("k".to_owned()), &prompt()).expect("answer");

        assert_eq!(answer.text, "Buy life.");
        let sent = fake.sent.borrow();
        let body: Value = serde_json::from_str(&sent[0].2).expect("json");
        assert_eq!(body["model"], CLAUDE_MODEL);
        assert_eq!(body["fallbacks"], "default");
        assert!(body.get("temperature").is_none(), "refused by the API");
    }

    #[test]
    fn a_refusal_is_not_an_answer() {
        let fake = Fake::new(&[(200, r#"{"stop_reason":"refusal","content":[]}"#)]);

        let error = ask(&fake, &Credential::ClaudeKey("k".to_owned()), &prompt());

        assert_eq!(error, Err(AiError::Declined("Claude")));
    }

    #[test]
    fn gemini_stores_nothing_and_its_steps_are_read() {
        let fake = Fake::new(&[(
            200,
            r#"{"steps":[{"type":"thought"},{"type":"model_output","content":[{"type":"text","text":"Buy life."}]}]}"#,
        )]);

        let answer = ask(&fake, &Credential::GeminiKey("k".to_owned()), &prompt()).expect("answer");

        assert_eq!(answer.text, "Buy life.");
        assert!(fake.sent.borrow()[0].2.contains("\"store\":false"));
    }

    #[test]
    fn a_chatgpt_account_uses_its_first_listed_model() {
        let fake = Fake::new(&[
            (
                200,
                r#"{"models":[{"slug":"hidden","visibility":"hide"},{"slug":"gpt-a","visibility":"list"},{"slug":"gpt-b","visibility":"list"}]}"#,
            ),
            (200, STREAM),
        ]);

        let answer =
            ask(&fake, &Credential::ChatGptToken("t".to_owned()), &prompt()).expect("answer");

        assert_eq!(
            (answer.text.as_str(), answer.model.as_str()),
            ("Buy life.", "gpt-a")
        );
        let sent = fake.sent.borrow();
        assert!(sent[1].2.contains("\"stream\":true") && sent[1].2.contains("\"store\":false"));
        assert!(
            !sent[1].2.contains("max_output_tokens"),
            "refused by this route"
        );
    }

    #[test]
    fn a_cut_or_failed_stream_is_an_error() {
        let cut = STREAM
            .split("data: {\"type\":\"response.completed\"")
            .next()
            .expect("start");
        assert!(matches!(
            openai_text("ChatGPT", cut),
            Err(AiError::Network { .. })
        ));

        let limit = "data: {\"type\":\"response.failed\",\"response\":{\"error\":{\"code\":\"subscription_sharing_usage_limit_exceeded\",\"message\":\"Limit\"}}}";
        assert!(matches!(
            openai_text("ChatGPT", limit),
            Err(AiError::Limit { .. })
        ));
    }

    #[test]
    fn a_bad_key_is_said_without_quoting_it() {
        let gemini = r#"[{"error":{"code":400,"message":"API key not valid.","details":[{"reason":"API_KEY_INVALID"}]}}]"#;
        let openai = r#"{"error":{"code":"invalid_api_key","message":"Incorrect API key provided: sk-secret"}}"#;
        for (credential, status, body) in [
            (Credential::GeminiKey("sk-secret".to_owned()), 400, gemini),
            (Credential::OpenAiKey("sk-secret".to_owned()), 401, openai),
        ] {
            let error = ask(&Fake::new(&[(status, body)]), &credential, &prompt()).expect_err("no");

            assert!(matches!(error, AiError::Refused(_)), "{error}");
            assert!(!format!("{error}{credential:?}").contains("secret"));
        }
    }

    #[test]
    fn limits_and_outages_are_told_apart() {
        let key = Credential::ClaudeKey("k".to_owned());
        let answer = |status| ask(&Fake::new(&[(status, "{}")]), &key, &prompt());

        assert!(matches!(answer(429), Err(AiError::Limit { .. })));
        assert!(matches!(answer(402), Err(AiError::Limit { .. })));
        assert_eq!(answer(529), Err(AiError::Busy("Claude")));
        assert!(matches!(
            answer(404),
            Err(AiError::Provider { status: 404, .. })
        ));
    }
}
