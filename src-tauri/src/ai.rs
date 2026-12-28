use serde_json::json;

const CHAT_COMPLETIONS_URL: &str = "https://api.mistral.ai/v1/chat/completions";
const MODEL: &str = "mistral-medium-latest";

pub fn generate(api_key: &str, task: &str, text: &str) -> Result<String, String> {
    let prompt = match task {
        "tags" => format!(
            "Gib zu folgendem Dokument 3-5 Tags als Komma-getrennte Liste zurück, ohne Erklärung:\n\n{text}"
        ),
        "summary" => format!(
            "Fasse folgendes Dokument in 2-3 Sätzen zusammen:\n\n{text}"
        ),
        _ => return Err(format!("Unbekannte KI-Aufgabe: {task}")),
    };
    let body = json!({
        "model": MODEL,
        "messages": [{ "role": "user", "content": prompt }],
    });
    let response = reqwest::blocking::Client::new()
        .post(CHAT_COMPLETIONS_URL)
        .bearer_auth(api_key)
        .json(&body)
        .send()
        .map_err(|e| format!("Netzwerkfehler: {e}"))?;
    let status = response.status();
    let value: serde_json::Value = response
        .json()
        .map_err(|e| format!("Antwort nicht lesbar: {e}"))?;
    if !status.is_success() {
        return Err(format!("Mistral API Fehler {status}: {value}"));
    }
    value["choices"][0]["message"]["content"]
        .as_str()
        .map(|s| s.to_string())
        .ok_or_else(|| "Antwort ohne Inhalt.".to_string())
}
