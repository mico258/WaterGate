use anyhow::Context;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
struct AnthropicResponse {
    model: String,
    content: Vec<AnthropicBlock>,
    stop_reason: Option<String>,
    usage: AnthropicUsage,
}

#[derive(Deserialize)]
struct AnthropicBlock {
    #[serde(rename = "type")]
    kind: String,
    text: Option<String>,
}

#[derive(Deserialize)]
struct AnthropicUsage {
    input_tokens: u64,
    output_tokens: u64,
}

#[derive(Deserialize)]
struct OllamaResponse {
    model: String,
    message: OllamaMessage,
    done_reason: Option<String>,
    #[serde(default)]
    prompt_eval_count: u64,
    #[serde(default)]
    eval_count: u64,
}

#[derive(Deserialize)]
struct OllamaMessage {
    content: String,
}

pub fn anthropic_to_openai(body: &Value, id: &str, created: i64) -> anyhow::Result<Value> {
    let response: AnthropicResponse = serde_json::from_value(body.clone())
        .context("upstream response is not an Anthropic message")?;
    let text: String = response
        .content
        .iter()
        .filter(|block| block.kind == "text")
        .filter_map(|block| block.text.as_deref())
        .collect();
    let finish_reason = match response.stop_reason.as_deref() {
        Some("max_tokens") => "length",
        Some("tool_use") => "tool_calls",
        _ => "stop",
    };

    Ok(chat_completion(
        id,
        &response.model,
        created,
        &text,
        finish_reason,
        response.usage.input_tokens,
        response.usage.output_tokens,
    ))
}

pub fn ollama_to_openai(body: &Value, id: &str, created: i64) -> anyhow::Result<Value> {
    let response: OllamaResponse = serde_json::from_value(body.clone())
        .context("upstream response is not an Ollama chat response")?;
    let finish_reason = match response.done_reason.as_deref() {
        Some("length") => "length",
        _ => "stop",
    };

    Ok(chat_completion(
        id,
        &response.model,
        created,
        &response.message.content,
        finish_reason,
        response.prompt_eval_count,
        response.eval_count,
    ))
}

fn chat_completion(
    id: &str,
    model: &str,
    created: i64,
    text: &str,
    finish_reason: &str,
    prompt_tokens: u64,
    completion_tokens: u64,
) -> Value {
    json!({
        "id": id,
        "object": "chat.completion",
        "created": created,
        "model": model,
        "choices": [{
            "index": 0,
            "message": { "role": "assistant", "content": text },
            "finish_reason": finish_reason,
        }],
        "usage": {
            "prompt_tokens": prompt_tokens,
            "completion_tokens": completion_tokens,
            "total_tokens": prompt_tokens + completion_tokens,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anthropic_text_becomes_openai_choice_and_usage() {
        let body = json!({
            "model": "claude-sonnet-5-6",
            "content": [
                { "type": "text", "text": "Hello " },
                { "type": "text", "text": "world" }
            ],
            "stop_reason": "end_turn",
            "usage": { "input_tokens": 12, "output_tokens": 4 }
        });

        let normalized = anthropic_to_openai(&body, "msg_1", 1700000000).unwrap();

        assert_eq!(normalized["object"], "chat.completion");
        assert_eq!(normalized["id"], "msg_1");
        assert_eq!(
            normalized["choices"][0]["message"]["content"],
            "Hello world"
        );
        assert_eq!(normalized["choices"][0]["finish_reason"], "stop");
        assert_eq!(normalized["usage"]["prompt_tokens"], 12);
        assert_eq!(normalized["usage"]["completion_tokens"], 4);
        assert_eq!(normalized["usage"]["total_tokens"], 16);
    }

    #[test]
    fn anthropic_max_tokens_maps_to_length() {
        let body = json!({
            "model": "claude-sonnet-5-6",
            "content": [{ "type": "text", "text": "cut" }],
            "stop_reason": "max_tokens",
            "usage": { "input_tokens": 1, "output_tokens": 1 }
        });

        let normalized = anthropic_to_openai(&body, "msg_2", 0).unwrap();

        assert_eq!(normalized["choices"][0]["finish_reason"], "length");
    }

    #[test]
    fn anthropic_tool_use_without_text_has_empty_content() {
        let body = json!({
            "model": "claude-sonnet-5-6",
            "content": [{ "type": "tool_use", "id": "t1", "name": "lookup" }],
            "stop_reason": "tool_use",
            "usage": { "input_tokens": 3, "output_tokens": 2 }
        });

        let normalized = anthropic_to_openai(&body, "msg_3", 0).unwrap();

        assert_eq!(normalized["choices"][0]["message"]["content"], "");
        assert_eq!(normalized["choices"][0]["finish_reason"], "tool_calls");
    }

    #[test]
    fn anthropic_rejects_non_message_body() {
        let body = json!({ "error": { "type": "overloaded_error" } });

        assert!(anthropic_to_openai(&body, "msg_4", 0).is_err());
    }

    #[test]
    fn ollama_chat_becomes_openai_choice_and_usage() {
        let body = json!({
            "model": "llama3.2",
            "message": { "role": "assistant", "content": "Hi there" },
            "done": true,
            "done_reason": "stop",
            "prompt_eval_count": 7,
            "eval_count": 3
        });

        let normalized = ollama_to_openai(&body, "chatcmpl_1", 1700000000).unwrap();

        assert_eq!(normalized["model"], "llama3.2");
        assert_eq!(normalized["choices"][0]["message"]["content"], "Hi there");
        assert_eq!(normalized["choices"][0]["finish_reason"], "stop");
        assert_eq!(normalized["usage"]["total_tokens"], 10);
    }

    #[test]
    fn ollama_length_done_reason_maps_to_length() {
        let body = json!({
            "model": "llama3.2",
            "message": { "role": "assistant", "content": "cut" },
            "done_reason": "length"
        });

        let normalized = ollama_to_openai(&body, "chatcmpl_2", 0).unwrap();

        assert_eq!(normalized["choices"][0]["finish_reason"], "length");
        assert_eq!(normalized["usage"]["total_tokens"], 0);
    }

    #[test]
    fn ollama_rejects_body_without_message() {
        let body = json!({ "error": "model not found" });

        assert!(ollama_to_openai(&body, "chatcmpl_3", 0).is_err());
    }
}
