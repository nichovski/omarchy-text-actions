use crate::{
    actions::Action,
    config::{Config, Model},
    input::Input,
    prompt::{self, Prompt, Request},
    Result,
};
use anyhow::Context;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;

pub const MAX_RESPONSE_BYTES: usize = 2_000_000;
pub const MAX_RESULT_BYTES: usize = 100_000;
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);

pub async fn resolve_key(model: &Model) -> Result<String> {
    if !model.api_key.is_empty() {
        return Ok(model.api_key.clone());
    }
    if !model.api_key_env.is_empty() {
        let value = std::env::var(&model.api_key_env).unwrap_or_default();
        anyhow::ensure!(
            !value.is_empty(),
            "Configured API key environment variable is empty"
        );
        return Ok(value);
    }
    anyhow::ensure!(
        !model.key_command.is_empty(),
        "No API key configured. Open Settings."
    );
    let mut command = key_command(&model.key_command);
    let output = tokio::time::timeout(REQUEST_TIMEOUT, command.output())
        .await
        .context("Key command timed out")?
        .context("Cannot run key command")?;
    anyhow::ensure!(output.status.success(), "Key command failed");
    let key = String::from_utf8(output.stdout)
        .context("Key command returned invalid text")?
        .trim_end_matches(['\r', '\n'])
        .to_string();
    anyhow::ensure!(!key.is_empty(), "Key command produced no key");
    Ok(key)
}
fn key_command(script: &str) -> tokio::process::Command {
    #[cfg(windows)]
    let mut command = {
        let mut command = tokio::process::Command::new("cmd.exe");
        command
            .args(["/D", "/S", "/C"])
            .raw_arg(format!("\"{script}\""))
            .creation_flags(0x0800_0000);
        command
    };
    #[cfg(not(windows))]
    let mut command = {
        let mut command = tokio::process::Command::new("/bin/sh");
        command.args(["-c", script]);
        command
    };
    command.kill_on_drop(true);
    command
}
pub fn body(model: &Model, prompt: &Prompt, input: &Input) -> Value {
    let user = match input {
        Input::Text(_) => json!(prompt.user),
        Input::Image(data) => {
            json!([{ "type": "text", "text": prompt.user }, {"type": "image_url", "image_url": {"url": data}}])
        }
    };
    let mut body = json!({"messages": [{"role": "system", "content": prompt.system}, {"role": "user", "content": user}]});
    if model.kind != "azure" {
        body["model"] = json!(model.model);
    }
    body
}
pub fn endpoint(model: &Model) -> Result<url::Url> {
    let mut url = if model.kind == "azure" {
        let mut url = url::Url::parse(&format!(
            "{}/openai/deployments/",
            model.endpoint.trim_end_matches('/')
        ))?;
        url.path_segments_mut()
            .map_err(|()| anyhow::anyhow!("Invalid Azure endpoint"))?
            .pop_if_empty()
            .push(&model.deployment)
            .push("chat")
            .push("completions");
        url.query_pairs_mut().append_pair(
            "api-version",
            if model.api_version.is_empty() {
                "2024-10-21"
            } else {
                &model.api_version
            },
        );
        url
    } else {
        url::Url::parse(&format!(
            "{}/chat/completions",
            model.base_url.trim_end_matches('/')
        ))?
    };
    anyhow::ensure!(
        matches!(url.scheme(), "http" | "https") && url.host_str().is_some(),
        "Invalid provider URL"
    );
    url.set_fragment(None);
    Ok(url)
}

pub struct Provider {
    client: reqwest::Client,
    max_response: usize,
}
impl Provider {
    pub fn new() -> Result<Self> {
        Self::with_limits(REQUEST_TIMEOUT, MAX_RESPONSE_BYTES)
    }
    pub fn with_limits(timeout: Duration, max_response: usize) -> Result<Self> {
        Ok(Self {
            client: reqwest::Client::builder()
                .timeout(timeout)
                .redirect(reqwest::redirect::Policy::none())
                .build()?,
            max_response,
        })
    }
    async fn chat(&self, model: &Model, prompt: &Prompt, input: &Input) -> Result<Value> {
        let key = resolve_key(model).await?;
        let request = self
            .client
            .post(endpoint(model)?)
            .json(&body(model, prompt, input));
        let request = if model.kind == "azure" {
            request.header("api-key", key)
        } else {
            request.bearer_auth(key)
        };
        let mut response = request.send().await.map_err(|error| {
            if error.is_timeout() {
                anyhow::anyhow!("Provider request timed out")
            } else {
                anyhow::anyhow!("Provider request failed")
            }
        })?;
        let status = response.status();
        anyhow::ensure!(
            response.content_length().unwrap_or_default() <= self.max_response as u64,
            "Provider response exceeds byte limit"
        );
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| anyhow::anyhow!("Cannot read provider response"))?
        {
            anyhow::ensure!(
                bytes.len() + chunk.len() <= self.max_response,
                "Provider response exceeds byte limit"
            );
            bytes.extend_from_slice(&chunk);
        }
        let value: Value =
            serde_json::from_slice(&bytes).context("Provider returned invalid JSON")?;
        if !status.is_success() && value["error"]["code"] != "content_filter" {
            anyhow::bail!(
                "Provider returned HTTP {}: {}",
                status.as_u16(),
                error_detail(&value)
            );
        }
        Ok(value)
    }
    pub async fn run(
        &self,
        config: &Config,
        actions: &[Action],
        request: &Request,
    ) -> Result<Completion> {
        let prompt = prompt::build(request, actions, &config.profile)?;
        let model = config.select(&request.model)?;
        let mut response = self.chat(model, &prompt, &request.input).await?;
        let mut note = String::new();
        let mut answered_by = model.label.clone();
        if response["error"]["code"] == "content_filter" {
            let categories = filter_categories(&response);
            anyhow::ensure!(!request.input.is_image(), "Content filter blocked this screenshot ({categories}). Select text or pick another model.");
            let fallback = config.models.iter().find(|m| m.id == config.fallback_model && m.id != model.id).context(format!("Content filter blocked this text ({categories}). Pick another model or set a fallback."))?;
            response = self.chat(fallback, &prompt, &request.input).await?;
            answered_by.clone_from(&fallback.label);
            note = format!(
                "The content filter blocked this ({categories}), so {} answered.",
                fallback.label
            );
        }
        anyhow::ensure!(
            response.get("error").is_none_or(Value::is_null),
            "Provider rejected the request: {}",
            error_detail(&response)
        );
        let text = response["choices"][0]["message"]["content"]
            .as_str()
            .filter(|s| !s.is_empty())
            .context("Provider returned no text")?;
        let mut end = text.len().min(MAX_RESULT_BYTES);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        Ok(Completion {
            text: text[..end].into(),
            note,
            model: answered_by,
        })
    }
}
fn error_detail(response: &Value) -> String {
    let message = response["error"]["message"]
        .as_str()
        .unwrap_or("Provider rejected the request");
    let code = response["error"]["code"].as_str().unwrap_or_default();
    let mut detail = if code.is_empty() {
        message.to_string()
    } else {
        format!("{code}: {message}")
    };
    let mut end = detail.len().min(MAX_RESULT_BYTES);
    while !detail.is_char_boundary(end) {
        end -= 1;
    }
    detail.truncate(end);
    detail
}
fn filter_categories(response: &Value) -> String {
    let categories = response["error"]["innererror"]["content_filter_result"]
        .as_object()
        .map(|categories| {
            categories
                .iter()
                .filter(|(_, v)| v["filtered"] == true)
                .map(|(k, v)| format!("{k}: {}", v["severity"].as_str().unwrap_or("detected")))
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    if categories.is_empty() {
        "no details".into()
    } else {
        categories
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Completion {
    pub text: String,
    pub note: String,
    pub model: String,
}
