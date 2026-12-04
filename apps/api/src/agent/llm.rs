//! The model behind the agent. `ChatModel` is what the agent loop calls; `GatewayModel` talks to
//! an OpenAI-compatible gateway (`POST {base}/chat/completions` with `tools`), tests inject a
//! scripted model with `AppState::with_model`. Contract: docs/contract/agent.md section 4.4.

use std::{future::Future, pin::Pin, time::Duration};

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

/// One answer of the model: either tool calls, or a final text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reply {
    pub content: Option<String>,
    pub tool_calls: Vec<ToolCall>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelError {
    /// Not reachable, timed out, or answered 429/5xx (or another refusal): `503 agent-unavailable`.
    Unavailable(String),
    /// Answered 2xx with a body that is not a chat completion: `502 agent-failed`.
    BadResponse(String),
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
        let body = self.body(messages, tools, choice, timeout);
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
            return Err(ModelError::Unavailable(format!(
                "gateway answered {status}"
            )));
        }
        let bytes = read_capped(res).await?;
        let value: Value = serde_json::from_slice(&bytes)
            .map_err(|e| ModelError::BadResponse(format!("gateway answer is not JSON: {e}")))?;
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
    let messages: Vec<Value> = messages
        .iter()
        .map(|m| match m {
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
        })
        .collect();
    let mut body = json!({ "model": model, "messages": messages });
    if !tools.is_empty()
        && let Some(obj) = body.as_object_mut()
    {
        obj.insert("tools".into(), Value::Array(tools.to_vec()));
        let choice = match choice {
            ToolChoice::Auto => "auto",
            ToolChoice::None => "none",
        };
        obj.insert("tool_choice".into(), json!(choice));
    }
    body
}

/// `choices[0].message` of a chat completion.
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
    })
}
