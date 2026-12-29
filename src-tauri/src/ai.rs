use serde_json::json;
use std::time::Duration;

const CHAT_COMPLETIONS_URL: &str = "https://api.mistral.ai/v1/chat/completions";
// Use Mistral's official GA alias for Mistral Small 4 (fast, cost-effective for tags & summaries).
// Previously `mistral-large-4` always returned chunked reasoning arrays (`[{type:"thinking"},{type:"text"}]`)
// which failed string-only extraction; `extract_message_text` now supports both formats.
pub const MODEL: &str = "mistral-small-latest";
const MAX_INPUT_CHARS: usize = 40_000;
const MAX_ERROR_BODY_CHARS: usize = 500;

fn log_error(message: &str) {
    crate::logging::append_global("ERROR", message);
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut out: String = text.chars().take(max_chars).collect();
    if text.chars().count() > max_chars {
        out.push('…');
    }
    out
}

pub fn extract_message_text(value: &serde_json::Value) -> Result<String, String> {
    let content = &value["choices"][0]["message"]["content"];
    if let Some(s) = content.as_str() {
        let trimmed = s.trim();
        if !trimmed.is_empty() {
            return Ok(trimmed.to_string());
        }
    }
    if let Some(chunks) = content.as_array() {
        let mut parts = Vec::new();
        for chunk in chunks {
            let chunk_type = chunk["type"].as_str().unwrap_or("");
            if chunk_type == "thinking" {
                continue;
            }
            if let Some(t) = chunk["text"].as_str() {
                let trimmed = t.trim();
                if !trimmed.is_empty() {
                    parts.push(trimmed);
                }
            }
        }
        let joined = parts.join("\n").trim().to_string();
        if !joined.is_empty() {
            return Ok(joined);
        }
    }
    Err("Antwort ohne Inhalt.".to_string())
}

pub fn format_api_error(status: reqwest::StatusCode, raw_body: &str) -> String {
    let hint = match status.as_u16() {
        401 => " (API-Schlüssel ungültig oder abgelaufen)",
        402 | 429 => " (Kontingent oder Rate-Limit erreicht)",
        404 => " (Modell oder Endpunkt nicht gefunden)",
        _ => "",
    };
    let detail = if let Ok(val) = serde_json::from_str::<serde_json::Value>(raw_body) {
        val["message"]
            .as_str()
            .or_else(|| val["detail"].as_str())
            .or_else(|| val["error"]["message"].as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| val.to_string())
    } else {
        raw_body.trim().to_string()
    };
    let clean_detail = crate::logging::redact_secrets(&truncate_chars(&detail, MAX_ERROR_BODY_CHARS));
    if clean_detail.is_empty() {
        format!("Mistral API Fehler {status}{hint}")
    } else {
        format!("Mistral API Fehler {status}{hint}: {clean_detail}")
    }
}

pub fn generate(api_key: &str, task: &str, text: &str) -> Result<String, String> {
    let key = api_key.trim();
    if key.is_empty() {
        let msg = "Kein Mistral-API-Schlüssel hinterlegt.".to_string();
        log_error(&format!("Mistral KI ({task}): {msg}"));
        return Err(msg);
    }

    let clipped = truncate_chars(text.trim(), MAX_INPUT_CHARS);
    let prompt = match task {
        "tags" => format!(
            "Gib zu folgendem Dokument 3-5 Tags als Komma-getrennte Liste zurück, ohne Erklärung:\n\n{clipped}"
        ),
        "summary" => format!(
            "Fasse folgendes Dokument in 2-3 Sätzen zusammen:\n\n{clipped}"
        ),
        _ => {
            let msg = format!("Unbekannte KI-Aufgabe: {task}");
            log_error(&msg);
            return Err(msg);
        }
    };

    let body = json!({
        "model": MODEL,
        "messages": [{ "role": "user", "content": prompt }],
    });

    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(60))
        .user_agent(format!("Gideons-LokDok/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| {
            let msg = format!("HTTP-Client-Fehler: {e}");
            log_error(&format!("Mistral KI ({task}, {MODEL}): {msg}"));
            msg
        })?;

    let response = client
        .post(CHAT_COMPLETIONS_URL)
        .bearer_auth(key)
        .json(&body)
        .send()
        .map_err(|e| {
            let msg = format!("Netzwerkfehler: {e}");
            log_error(&format!("Mistral KI ({task}, {MODEL}): {msg}"));
            msg
        })?;

    let status = response.status();
    let raw_body = response.text().map_err(|e| {
        let msg = format!("Antwortkörper nicht lesbar (HTTP {status}): {e}");
        log_error(&format!("Mistral KI ({task}, {MODEL}): {msg}"));
        msg
    })?;

    if !status.is_success() {
        let msg = format_api_error(status, &raw_body);
        log_error(&format!("Mistral KI ({task}, {MODEL}): {msg}"));
        return Err(msg);
    }

    let value: serde_json::Value = serde_json::from_str(&raw_body).map_err(|e| {
        let snippet = crate::logging::redact_secrets(&truncate_chars(raw_body.trim(), 300));
        let msg = format!("Antwort nicht als JSON lesbar (HTTP {status}): {e}");
        log_error(&format!(
            "Mistral KI ({task}, {MODEL}): {msg} | Body: {snippet}"
        ));
        msg
    })?;

    extract_message_text(&value).map_err(|msg| {
        let snippet = crate::logging::redact_secrets(&truncate_chars(&value.to_string(), 300));
        log_error(&format!(
            "Mistral KI ({task}, {MODEL}): {msg} | Antwort: {snippet}"
        ));
        msg
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::StatusCode;

    #[test]
    fn extracts_plain_string_content() {
        let val = json!({
            "choices": [{
                "message": { "role": "assistant", "content": "  Rechnung, Strom, 2026  " }
            }]
        });
        assert_eq!(extract_message_text(&val).unwrap(), "Rechnung, Strom, 2026");
    }

    #[test]
    fn extracts_text_from_reasoning_chunk_array() {
        let val = json!({
            "choices": [{
                "message": {
                    "role": "assistant",
                    "content": [
                        {
                            "type": "thinking",
                            "thinking": [{ "type": "text", "text": "Interne Überlegung" }]
                        },
                        {
                            "type": "text",
                            "text": "Vertrag, Miete, Wohnung"
                        }
                    ]
                }
            }]
        });
        assert_eq!(extract_message_text(&val).unwrap(), "Vertrag, Miete, Wohnung");
    }

    #[test]
    fn rejects_empty_content() {
        let val = json!({ "choices": [{ "message": { "content": "" } }] });
        assert!(extract_message_text(&val).is_err());

        let thinking_only = json!({
            "choices": [{
                "message": {
                    "content": [{ "type": "thinking", "thinking": [{ "type": "text", "text": "..." }] }]
                }
            }]
        });
        assert!(extract_message_text(&thinking_only).is_err());
    }

    #[test]
    fn formats_api_errors_with_hints_and_redaction() {
        let unauth = format_api_error(
            StatusCode::UNAUTHORIZED,
            r#"{"message":"Unauthorized Bearer secret123"}"#,
        );
        assert!(unauth.contains("401"));
        assert!(unauth.contains("API-Schlüssel ungültig"));
        assert!(!unauth.contains("secret123"));
        assert!(unauth.contains("[REDACTED]"));

        let bad_req = format_api_error(
            StatusCode::BAD_REQUEST,
            r#"{"message":"Invalid model"}"#,
        );
        assert!(bad_req.contains("400"));
        assert!(bad_req.contains("Invalid model"));

        let gateway = format_api_error(StatusCode::BAD_GATEWAY, "<html>502 Bad Gateway</html>");
        assert!(gateway.contains("502"));
        assert!(gateway.contains("502 Bad Gateway"));
    }

    #[test]
    fn rejects_empty_key_and_unknown_task() {
        assert!(generate("   ", "tags", "Hallo").is_err());
        assert!(generate("dummy-key", "unknown", "Hallo").is_err());
    }
}
