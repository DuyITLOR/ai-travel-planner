//! The model behind the agent. `ChatModel` is what the agent loop calls; `GatewayModel` talks to
//! an OpenAI-compatible gateway (`POST {base}/chat/completions` with `tools`), tests inject a
//! scripted model with `AppState::with_model`. Contract: docs/contract/agent.md section 4.4.

use std::{collections::HashMap, future::Future, pin::Pin, sync::Mutex, time::Duration};

use serde_json::{Value, json};

use crate::config::LlmGatewayConfig;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    /// The arguments as the model wrote them: a JSON object in a string.
    pub arguments: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    System(String),
    User(String),
    Assistant {
        content: Option<String>,
        tool_calls: Vec<ToolCall>,
    },
    Tool {
        call_id: String,
        content: String,
    },
}

/// The tokens one completion used, as the gateway's `usage` reports them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Usage {
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
}

impl Usage {
    /// The context this call filled: prompt and answer together (contract section 4.1 `context`).
    pub fn total(&self) -> u64 {
        self.prompt_tokens.saturating_add(self.completion_tokens)
    }
}

/// One answer of the model: either tool calls, or a final text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reply {
    pub content: Option<String>,
    pub tool_calls: Vec<ToolCall>,
    /// `None` when the gateway sent no usable `usage`.
    pub usage: Option<Usage>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelError {
    /// Not reachable, timed out, or answered 429/5xx (or another refusal): `503 agent-unavailable`.
    Unavailable(String),
    /// Answered 2xx with a body that is not a chat completion: `502 agent-failed`.
    BadResponse(String),
}

/// How a refusal of the gateway starts its `Unavailable` text, followed by the status.
const REFUSED: &str = "gateway answered ";

impl ModelError {
    /// Whether trying again may help: a 429, a 5xx, a timeout, an unreachable gateway or a bad
    /// body may pass on the next attempt. Another 4xx (a bad key, an unknown model, a request
    /// the gateway will never take) is answered the same way every time.
    pub fn is_retryable(&self) -> bool {
        let Self::Unavailable(text) = self else {
            return true;
        };
        let status = text
            .strip_prefix(REFUSED)
            .and_then(|rest| rest.get(..3))
            .and_then(|code| code.parse::<u16>().ok());
        match status {
            Some(408 | 429) => true,
            Some(code) => !(400..500).contains(&code),
            None => true,
        }
    }
}

pub type ModelFuture<'a> = Pin<Box<dyn Future<Output = Result<Reply, ModelError>> + Send + 'a>>;

/// Whether the model may call the tools it is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolChoice {
    /// The model decides (`"tool_choice": "auto"`).
    Auto,
    /// The model must answer in text (`"tool_choice": "none"`). The tools are still listed,
    /// because some gateways refuse a history of tool calls when no tool is declared.
    None,
}

pub trait ChatModel: Send + Sync {
    /// One chat completion. `timeout` bounds the whole call.
    fn complete<'a>(
        &'a self,
        messages: &'a [Message],
        tools: &'a [Value],
        choice: ToolChoice,
        timeout: Duration,
    ) -> ModelFuture<'a>;
}

/// The most a gateway answer may weigh. One completion of this agent is a JSON schedule or a
/// few tool calls, a few KiB; 2 MiB leaves room for a verbose model while a broken or hostile
/// gateway cannot fill the api's memory.
pub const MAX_ANSWER_BYTES: usize = 2 * 1024 * 1024;

/// An OpenAI-compatible `/chat/completions` endpoint (Ollama `/v1`, Gemini OpenAI-compat, ...).
pub struct GatewayModel {
    client: reqwest::Client,
    url: String,
    api_key: String,
    model: String,
    send_timeout: bool,
    /// `extra_content` of the tool calls this gateway answered, by call id. Gemini's
    /// OpenAI-compat endpoint puts a `thought_signature` there and answers 400 to a later
    /// request whose assistant tool call comes back without it; other gateways send none.
    extras: Mutex<HashMap<String, Value>>,
}

/// `extras` is emptied past this many calls: a run makes at most 12, and a call whose
/// signature is gone only fails the one run still using it.
const EXTRAS_MAX: usize = 4096;

/// The `extra_content` of each tool call in a chat completion, by call id.
pub fn tool_call_extras(answer: &Value) -> Vec<(String, Value)> {
    answer
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|c| c.first())
        .and_then(|c| c.get("message"))
        .and_then(|m| m.get("tool_calls"))
        .and_then(Value::as_array)
        .map(|calls| {
            calls
                .iter()
                .filter_map(|c| {
                    let id = c.get("id")?.as_str().filter(|s| !s.is_empty())?;
                    let extra = c.get("extra_content").filter(|e| !e.is_null())?;
                    Some((id.to_string(), extra.clone()))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Puts each remembered `extra_content` back on the assistant tool call with its id.
pub fn restore_tool_call_extras(body: &mut Value, extras: &HashMap<String, Value>) {
    if extras.is_empty() {
        return;
    }
    let Some(messages) = body.get_mut("messages").and_then(Value::as_array_mut) else {
        return;
    };
    for call in messages
        .iter_mut()
        .filter_map(|m| m.get_mut("tool_calls").and_then(Value::as_array_mut))
        .flatten()
    {
        let extra = call
            .get("id")
            .and_then(Value::as_str)
            .and_then(|id| extras.get(id));
        if let (Some(extra), Some(obj)) = (extra.cloned(), call.as_object_mut()) {
            obj.insert("extra_content".into(), extra);
        }
    }
}

impl GatewayModel {
    pub fn from_config(config: &LlmGatewayConfig) -> anyhow::Result<Self> {
        // reqwest is built with `rustls-no-provider`, and until now only the JWKS fetch in
        // `auth.rs` installed one, lazily. Install ring before building the client; a second
        // install returns Err and is harmless.
        let _ = rustls::crypto::ring::default_provider().install_default();
        let client = reqwest::Client::builder().build()?;
        Ok(Self {
            client,
            url: format!(
                "{}/chat/completions",
                config.base_url.trim().trim_end_matches('/')
            ),
            api_key: config.api_key.clone(),
            model: config.model.clone(),
            send_timeout: config.send_timeout,
            extras: Mutex::new(HashMap::new()),
        })
    }

    /// The request body this gateway gets. `timeout` (seconds) is added only with
    /// `LLM_GATEWAY_SEND_TIMEOUT`: a LiteLLM proxy cuts each upstream call at its own default
    /// (30 s), well inside the 90 s of contract section 4.4, while OpenAI and Gemini's
    /// OpenAI-compat endpoint may refuse the unknown member with 400.
    pub fn body(
        &self,
        messages: &[Message],
        tools: &[Value],
        choice: ToolChoice,
        timeout: Duration,
    ) -> Value {
        let mut body = request_body_with(&self.model, messages, tools, choice);
        if self.send_timeout
            && let Some(object) = body.as_object_mut()
        {
            object.insert("timeout".into(), Value::from(timeout.as_secs().max(1)));
        }
        body
    }

    async fn call(
        &self,
        messages: &[Message],
        tools: &[Value],
        choice: ToolChoice,
        timeout: Duration,
    ) -> Result<Reply, ModelError> {
        let mut body = self.body(messages, tools, choice, timeout);
        {
            let extras = self.extras.lock().unwrap_or_else(|e| e.into_inner());
            restore_tool_call_extras(&mut body, &extras);
        }
        let bytes = serde_json::to_vec(&body)
            .map_err(|e| ModelError::BadResponse(format!("encoding the request: {e}")))?;
        let res = self
            .client
            .post(&self.url)
            .timeout(timeout)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .header(
                reqwest::header::AUTHORIZATION,
                format!("Bearer {}", self.api_key),
            )
            .body(bytes)
            .send()
            .await
            .map_err(|e| ModelError::Unavailable(format!("gateway unreachable: {e}")))?;
        let status = res.status();
        if !status.is_success() {
            // 429 and 5xx are the contract's cases; another refusal (bad key, unknown model)
            // is a configuration fault of the api, so it is not the model's answer either.
            return Err(ModelError::Unavailable(format!("{REFUSED}{status}")));
        }
        let bytes = read_capped(res).await?;
        let value: Value = serde_json::from_slice(&bytes)
            .map_err(|e| ModelError::BadResponse(format!("gateway answer is not JSON: {e}")))?;
        let new = tool_call_extras(&value);
        if !new.is_empty() {
            let mut extras = self.extras.lock().unwrap_or_else(|e| e.into_inner());
            if extras.len().saturating_add(new.len()) > EXTRAS_MAX {
                extras.clear();
            }
            extras.extend(new);
        }
        parse_reply(&value)
    }
}

/// The answer's body, refused once it is over `MAX_ANSWER_BYTES`: by its `Content-Length`
/// before reading, or while reading when no length is announced.
pub async fn read_capped(mut res: reqwest::Response) -> Result<Vec<u8>, ModelError> {
    let too_big =
        || ModelError::BadResponse(format!("gateway answer over {MAX_ANSWER_BYTES} bytes"));
    if res
        .content_length()
        .is_some_and(|n| usize::try_from(n).map_or(true, |n| n > MAX_ANSWER_BYTES))
    {
        return Err(too_big());
    }
    let mut out = Vec::new();
    while let Some(chunk) = res
        .chunk()
        .await
        .map_err(|e| ModelError::Unavailable(format!("reading the gateway answer: {e}")))?
    {
        if out.len().saturating_add(chunk.len()) > MAX_ANSWER_BYTES {
            return Err(too_big());
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

impl ChatModel for GatewayModel {
    fn complete<'a>(
        &'a self,
        messages: &'a [Message],
        tools: &'a [Value],
        choice: ToolChoice,
        timeout: Duration,
    ) -> ModelFuture<'a> {
        Box::pin(self.call(messages, tools, choice, timeout))
    }
}

/// The `/chat/completions` request body, the model free to call `tools`.
pub fn request_body(model: &str, messages: &[Message], tools: &[Value]) -> Value {
    request_body_with(model, messages, tools, ToolChoice::Auto)
}

/// The `/chat/completions` request body with an explicit `tool_choice`.
pub fn request_body_with(
    model: &str,
    messages: &[Message],
    tools: &[Value],
    choice: ToolChoice,
) -> Value {
    let mut body = json!({ "model": model, "messages": messages_json(messages) });
    if !tools.is_empty()
        && let Some(obj) = body.as_object_mut()
    {
        obj.insert("tools".into(), Value::Array(tools.to_vec()));
        obj.insert("tool_choice".into(), json!(choice.as_str()));
    }
    body
}

impl ToolChoice {
    /// The `tool_choice` member of a request.
    pub fn as_str(self) -> &'static str {
        match self {
            ToolChoice::Auto => "auto",
            ToolChoice::None => "none",
        }
    }
}

/// The `messages` array of a `/chat/completions` request. The prompt log (`agent::prompt_log`,
/// contract section 4.9) writes the same array, so what it shows is what the gateway gets.
///
/// The leading system messages (the turn's prompt, then the group note) go as one, joined by a
/// blank line: Gemini's OpenAI-compatible endpoint keeps only one system message (section 4.9).
pub fn messages_json(messages: &[Message]) -> Vec<Value> {
    let lead = messages
        .iter()
        .take_while(|m| matches!(m, Message::System(_)))
        .count();
    let mut out = Vec::with_capacity(messages.len());
    if lead > 0 {
        let joined: Vec<&str> = messages[..lead]
            .iter()
            .filter_map(|m| match m {
                Message::System(text) => Some(text.as_str()),
                _ => None,
            })
            .collect();
        out.push(json!({ "role": "system", "content": joined.join("\n\n") }));
    }
    out.extend(messages[lead..].iter().map(|m| match m {
        Message::System(text) => json!({ "role": "system", "content": text }),
        Message::User(text) => json!({ "role": "user", "content": text }),
        Message::Assistant {
            content,
            tool_calls,
        } => {
            let mut v = json!({ "role": "assistant", "content": content });
            // Some gateways refuse an empty `tool_calls` array.
            if !tool_calls.is_empty()
                && let Some(obj) = v.as_object_mut()
            {
                obj.insert(
                    "tool_calls".into(),
                    tool_calls
                        .iter()
                        .map(|c| {
                            json!({
                                "id": c.id,
                                "type": "function",
                                "function": { "name": c.name, "arguments": c.arguments },
                            })
                        })
                        .collect(),
                );
            }
            v
        }
        Message::Tool { call_id, content } => {
            json!({ "role": "tool", "tool_call_id": call_id, "content": content })
        }
    }));
    out
}

/// The top-level `usage` of a chat completion. A gateway that leaves it out, or sends it
/// without a whole `prompt_tokens`, reports nothing; a missing `completion_tokens` is 0.
fn parse_usage(value: &Value) -> Option<Usage> {
    let usage = value.get("usage")?.as_object()?;
    let prompt_tokens = usage.get("prompt_tokens")?.as_u64()?;
    let completion_tokens = match usage.get("completion_tokens") {
        None | Some(Value::Null) => 0,
        Some(v) => v.as_u64()?,
    };
    Some(Usage {
        prompt_tokens,
        completion_tokens,
    })
}

/// `choices[0].message` of a chat completion, with its `usage`.
pub fn parse_reply(value: &Value) -> Result<Reply, ModelError> {
    let message = value
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|c| c.first())
        .and_then(|c| c.get("message"))
        .ok_or_else(|| ModelError::BadResponse("no choices[0].message".into()))?;
    let content = message
        .get("content")
        .and_then(Value::as_str)
        .map(str::to_string)
        .filter(|c| !c.trim().is_empty());
    let tool_calls = message
        .get("tool_calls")
        .and_then(Value::as_array)
        .map(|calls| {
            calls
                .iter()
                .enumerate()
                .filter_map(|(i, c)| {
                    let f = c.get("function")?;
                    let name = f.get("name")?.as_str()?.to_string();
                    // OpenAI sends a string; some Ollama versions send the object itself.
                    let arguments = match f.get("arguments") {
                        Some(Value::String(s)) => s.clone(),
                        Some(Value::Null) | None => "{}".to_string(),
                        Some(other) => other.to_string(),
                    };
                    let id = c
                        .get("id")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .map_or_else(|| format!("call_{i}"), str::to_string);
                    Some(ToolCall {
                        id,
                        name,
                        arguments,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Reply {
        content,
        tool_calls,
        usage: parse_usage(value),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_429_408_5xx_or_transport_error_is_worth_retrying() {
        let refused = |code: u16| {
            let status = reqwest::StatusCode::from_u16(code).unwrap();
            ModelError::Unavailable(format!("{REFUSED}{status}"))
        };
        for code in [400, 401, 403, 404, 422] {
            assert!(!refused(code).is_retryable(), "{code}");
        }
        for code in [408, 429, 500, 502, 503, 504] {
            assert!(refused(code).is_retryable(), "{code}");
        }
        assert!(ModelError::Unavailable("gateway unreachable: timed out".into()).is_retryable());
        assert!(ModelError::BadResponse("no choices[0].message".into()).is_retryable());
    }

    fn completion(usage: Option<Value>) -> Value {
        let mut v = json!({ "choices": [{ "message": { "content": "{}" } }] });
        if let (Some(u), Some(obj)) = (usage, v.as_object_mut()) {
            obj.insert("usage".into(), u);
        }
        v
    }

    fn usage_of(usage: Option<Value>) -> Option<Usage> {
        parse_reply(&completion(usage)).map(|r| r.usage).unwrap()
    }

    #[test]
    fn parse_reply_reads_the_usage_of_the_completion() {
        assert_eq!(
            usage_of(Some(
                json!({ "prompt_tokens": 3000, "completion_tokens": 120, "total_tokens": 3120 })
            )),
            Some(Usage {
                prompt_tokens: 3000,
                completion_tokens: 120,
            })
        );
        assert_eq!(
            usage_of(Some(json!({ "prompt_tokens": 900 }))),
            Some(Usage {
                prompt_tokens: 900,
                completion_tokens: 0,
            })
        );
    }

    #[test]
    fn parse_reply_without_or_with_a_malformed_usage_has_none() {
        assert_eq!(usage_of(None), None);
        for bad in [
            json!(null),
            json!("3120"),
            json!([3000, 120]),
            json!({}),
            json!({ "prompt_tokens": -1, "completion_tokens": 5 }),
            json!({ "prompt_tokens": 1.5 }),
            json!({ "prompt_tokens": "3000" }),
            json!({ "prompt_tokens": 3000, "completion_tokens": "120" }),
        ] {
            assert_eq!(usage_of(Some(bad.clone())), None, "{bad}");
        }
        // A usage does not make a broken completion usable.
        assert!(parse_reply(&json!({ "usage": { "prompt_tokens": 1 } })).is_err());
    }

    #[test]
    fn the_total_saturates() {
        let u = Usage {
            prompt_tokens: u64::MAX,
            completion_tokens: 1,
        };
        assert_eq!(u.total(), u64::MAX);
    }

    /// Gemini's OpenAI-compat endpoint: the signature of a tool call must come back with it.
    #[test]
    fn a_tool_calls_extra_content_goes_back_with_the_same_call() {
        let answer = json!({ "choices": [{ "message": { "tool_calls": [
            { "id": "call_1", "type": "function",
              "function": { "name": "get_menu", "arguments": "{}" },
              "extra_content": { "google": { "thought_signature": "sig-1" } } },
            { "id": "call_2", "type": "function",
              "function": { "name": "get_menu", "arguments": "{}" } }
        ]}}]});
        let found = tool_call_extras(&answer);
        assert_eq!(found.len(), 1);
        let extras: HashMap<String, Value> = found.into_iter().collect();

        let call = |id: &str| ToolCall {
            id: id.into(),
            name: "get_menu".into(),
            arguments: "{}".into(),
        };
        let mut body = request_body(
            "m",
            &[
                Message::User("hi".into()),
                Message::Assistant {
                    content: None,
                    tool_calls: vec![call("call_1"), call("call_2")],
                },
            ],
            &[],
        );
        restore_tool_call_extras(&mut body, &extras);
        let calls = &body["messages"][1]["tool_calls"];
        assert_eq!(
            calls[0]["extra_content"]["google"]["thought_signature"],
            "sig-1"
        );
        assert!(calls[1].get("extra_content").is_none());
        assert_eq!(calls[0]["function"]["name"], "get_menu");
    }

    #[test]
    fn an_answer_without_tool_calls_has_no_extras() {
        assert!(
            tool_call_extras(&json!({ "choices": [{ "message": { "content": "hi" } }] }))
                .is_empty()
        );
        assert!(tool_call_extras(&json!({})).is_empty());
    }
}
