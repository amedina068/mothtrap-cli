//! A small client of the Anthropic Messages API for the skill eval.
//!
//! The key goes only into the `x-api-key` header. No error text and no log
//! line holds the key.

use std::time::Duration;

use serde_json::{Value, json};

/// The API version header of the Messages API.
const API_VERSION: &str = "2023-06-01";

/// The highest number of output tokens of one answer. The answer is a short
/// JSON object, and the rest is room for the thinking of the model.
const MAX_TOKENS: u32 = 4096;

/// The number of tries of one request on `429`, `529` or a `5xx` status.
const TRIES: u32 = 3;

/// The longest wait between two tries.
const MAX_WAIT: Duration = Duration::from_secs(30);

/// The client of one eval run.
pub struct Client {
    http: reqwest::Client,
    base_url: String,
    key: String,
    model: String,
}

/// The text of one answer and its token counts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reply {
    pub text: String,
    pub input_tokens: u64,
    pub cache_read_tokens: u64,
    pub output_tokens: u64,
}

impl Client {
    pub fn new(base_url: &str, key: &str, model: &str) -> Result<Self, String> {
        install_crypto_provider();
        let http = reqwest::Client::builder()
            .user_agent(concat!("mothtrap-cli-xtask/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(120))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|error| format!("the HTTP client does not start: {error}"))?;
        Ok(Self {
            http,
            base_url: base_url.trim_end_matches('/').to_owned(),
            key: key.to_owned(),
            model: model.to_owned(),
        })
    }

    pub fn model(&self) -> &str {
        &self.model
    }

    /// Sends one prompt with the system text. The system text is the same for
    /// each prompt, so it has a cache mark: the next prompts read it from the
    /// prompt cache at a lower price.
    pub async fn ask(&self, system: &str, prompt: &str) -> Result<Reply, String> {
        let body = json!({
            "model": self.model,
            "max_tokens": MAX_TOKENS,
            "system": [{
                "type": "text",
                "text": system,
                "cache_control": {"type": "ephemeral"},
            }],
            "messages": [{"role": "user", "content": prompt}],
        });
        let url = format!("{}/v1/messages", self.base_url);
        let mut attempt = 0;
        loop {
            attempt += 1;
            let response = self
                .http
                .post(&url)
                .header("x-api-key", &self.key)
                .header("anthropic-version", API_VERSION)
                .header("content-type", "application/json")
                .body(body.to_string())
                .send()
                .await
                .map_err(|error| format!("the request to {url} failed: {}", error.without_url()))?;
            let status = response.status();
            let retry_after = response
                .headers()
                .get("retry-after")
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.trim().parse::<u64>().ok())
                .map(Duration::from_secs);
            let text = response
                .text()
                .await
                .map_err(|error| format!("the answer of {url} cannot be read: {}", error.without_url()))?;
            if status.is_success() {
                return reply(&text);
            }
            let retry = status.as_u16() == 429 || status.as_u16() == 529 || status.is_server_error();
            if retry && attempt < TRIES {
                let wait = retry_after.unwrap_or_else(|| Duration::from_secs(2u64.pow(attempt)));
                tokio::time::sleep(wait.min(MAX_WAIT)).await;
                continue;
            }
            return Err(format!("the API answered {status}: {}", error_message(&text)));
        }
    }
}

/// The text blocks and the token counts of a Messages API answer.
fn reply(text: &str) -> Result<Reply, String> {
    let value: Value = serde_json::from_str(text).map_err(|error| format!("the API answer is not JSON: {error}"))?;
    let blocks = value["content"]
        .as_array()
        .ok_or_else(|| "the API answer has no content".to_owned())?;
    let text: String = blocks
        .iter()
        .filter(|block| block["type"] == "text")
        .filter_map(|block| block["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let usage = &value["usage"];
    let count = |name: &str| usage[name].as_u64().unwrap_or_default();
    Ok(Reply {
        text,
        input_tokens: count("input_tokens"),
        cache_read_tokens: count("cache_read_input_tokens"),
        output_tokens: count("output_tokens"),
    })
}

/// The message of an API error body, or the start of the body.
fn error_message(text: &str) -> String {
    serde_json::from_str::<Value>(text)
        .ok()
        .and_then(|value| value["error"]["message"].as_str().map(str::to_owned))
        .unwrap_or_else(|| text.chars().take(200).collect())
}

/// Installs ring as the TLS provider, as the CLI does (`src/client.rs`).
#[expect(
    deprecated,
    reason = "rustls 0.23.48 deprecates the ring provider for its lack of post-quantum key exchange. The CLI makes the same choice."
)]
fn install_crypto_provider() {
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        // A parallel install can win the race. Its provider is the same.
        let _ = rustls::crypto::ring::default_provider().install_default();
    }
}

#[cfg(test)]
mod tests {
    use wiremock::matchers::{body_partial_json, header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;

    /// A key for the tests. It is not a real key.
    const KEY: &str = "test-key-not-real";

    fn answer(text: &str) -> Value {
        json!({
            "id": "msg_test",
            "type": "message",
            "role": "assistant",
            "content": [
                {"type": "thinking", "thinking": "The user wants a resolve.", "signature": "x"},
                {"type": "text", "text": text},
            ],
            "stop_reason": "end_turn",
            "usage": {"input_tokens": 120, "cache_read_input_tokens": 3000, "output_tokens": 40},
        })
    }

    #[tokio::test]
    async fn ask_sends_the_model_the_key_header_and_the_cached_system_text() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/messages"))
            .and(header("x-api-key", KEY))
            .and(header("anthropic-version", API_VERSION))
            .and(body_partial_json(json!({
                "model": "claude-test",
                "system": [{"type": "text", "text": "The skills.", "cache_control": {"type": "ephemeral"}}],
                "messages": [{"role": "user", "content": "Resolve MOTH-1."}],
            })))
            .respond_with(ResponseTemplate::new(200).set_body_json(answer("{\"skills\": []}")))
            .expect(1)
            .mount(&server)
            .await;

        let client = Client::new(&server.uri(), KEY, "claude-test").expect("a client");
        let reply = client.ask("The skills.", "Resolve MOTH-1.").await.expect("a reply");

        assert_eq!(
            reply,
            Reply {
                text: "{\"skills\": []}".to_owned(),
                input_tokens: 120,
                cache_read_tokens: 3000,
                output_tokens: 40,
            }
        );
    }

    #[tokio::test]
    async fn ask_retries_an_overloaded_answer() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(529).insert_header("retry-after", "0"))
            .up_to_n_times(1)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(200).set_body_json(answer("ok")))
            .mount(&server)
            .await;

        let client = Client::new(&server.uri(), KEY, "claude-test").expect("a client");

        assert_eq!(client.ask("s", "p").await.map(|reply| reply.text), Ok("ok".to_owned()));
    }

    #[tokio::test]
    async fn an_error_gives_the_message_and_never_the_key() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(401).set_body_json(json!({
                "type": "error",
                "error": {"type": "authentication_error", "message": "invalid x-api-key"},
            })))
            .expect(1)
            .mount(&server)
            .await;

        let client = Client::new(&server.uri(), KEY, "claude-test").expect("a client");
        let error = client.ask("s", "p").await.expect_err("an error");

        assert!(error.contains("401") && error.contains("invalid x-api-key"), "{error}");
        assert!(!error.contains(KEY), "{error}");
    }
}
