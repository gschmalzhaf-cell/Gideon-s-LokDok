use serde_json::{json, Map, Value};
use std::time::Duration;

const CHAT_COMPLETIONS_URL: &str = "https://api.mistral.ai/v1/chat/completions";
const OCR_URL: &str = "https://api.mistral.ai/v1/ocr";
// Use Mistral's official GA alias for Mistral Small 4 (fast, cost-effective, natively multimodal / Vision-capable).
// Previously `mistral-large-4` always returned chunked reasoning arrays (`[{type:"thinking"},{type:"text"}]`)
// which failed string-only extraction; `extract_message_text` now supports both formats.
pub const MODEL: &str = "mistral-small-latest";
pub const OCR_MODEL: &str = "mistral-ocr-latest";
pub const MAX_VISION_IMAGE_BYTES: usize = 8 * 1024 * 1024; // 8 MB guard against OOM / API limits
pub const MAX_OCR_PDF_BYTES: usize = 25 * 1024 * 1024; // 25 MB guard for Mistral PDF OCR
const MAX_INPUT_CHARS: usize = 40_000;
const MAX_VISION_OCR_CHARS: usize = 12_000;
const MAX_ERROR_BODY_CHARS: usize = 500;

const SUPPORTED_VISION_MIMES: [&str; 5] = [
    "image/png",
    "image/jpeg",
    "image/webp",
    "image/gif",
    "image/bmp",
];

const CANONICAL_DOC_TYPES: [&str; 10] = [
    "Rechnung",
    "Angebot",
    "Auftrag",
    "Vertrag",
    "Quittung",
    "Bescheid",
    "Brief",
    "Bild / Foto",
    "Notiz",
    "Sonstiges",
];

fn log_error(message: &str) {
    crate::logging::append_global("ERROR", message);
}

fn log_info(message: &str) {
    crate::logging::append_global("INFO", message);
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut out: String = text.chars().take(max_chars).collect();
    if text.chars().count() > max_chars {
        out.push('…');
    }
    out
}

pub fn is_vision_supported_mime(mime_type: &str) -> bool {
    let normalized = mime_type.trim().to_ascii_lowercase();
    SUPPORTED_VISION_MIMES.contains(&normalized.as_str())
}

pub fn can_use_vision(mime_type: &str, image_bytes: &[u8]) -> Result<(), String> {
    if image_bytes.is_empty() {
        return Err("Bilddatei ist leer".to_string());
    }
    if image_bytes.len() > MAX_VISION_IMAGE_BYTES {
        return Err(format!(
            "Bild ist zu groß für Vision ({} Bytes, Limit {} Bytes)",
            image_bytes.len(),
            MAX_VISION_IMAGE_BYTES
        ));
    }
    if !is_vision_supported_mime(mime_type) {
        return Err(format!(
            "Bildformat '{}' wird von Mistral Vision nicht unterstützt",
            mime_type.trim()
        ));
    }
    Ok(())
}

pub fn extract_message_text(value: &Value) -> Result<String, String> {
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

pub fn strip_markdown_code_fences(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("```") {
        // Drop optional language tag on the opening fence line (e.g. ```json)
        let after_lang = match rest.find('\n') {
            Some(idx) => &rest[idx + 1..],
            None => rest,
        };
        let without_closing = match after_lang.rfind("```") {
            Some(idx) => &after_lang[..idx],
            None => after_lang,
        };
        return without_closing.trim().to_string();
    }
    trimmed.to_string()
}

fn canonicalize_doc_type(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    for canonical in CANONICAL_DOC_TYPES {
        if trimmed.eq_ignore_ascii_case(canonical) {
            return canonical.to_string();
        }
    }
    let lower = trimmed.to_ascii_lowercase();
    match lower.as_str() {
        "bild" | "foto" | "photo" | "image" | "grafik" => "Bild / Foto".to_string(),
        "beleg" | "kassenbon" | "bon" => "Quittung".to_string(),
        _ => trimmed.to_string(),
    }
}

fn value_as_clean_string(val: Option<&Value>) -> String {
    match val {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        _ => String::new(),
    }
}

fn value_as_tags_string(val: Option<&Value>) -> String {
    match val {
        Some(Value::String(s)) => s
            .split(',')
            .map(|part| part.trim())
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(", "),
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|item| item.as_str())
            .map(|part| part.trim())
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(", "),
        _ => String::new(),
    }
}

fn value_as_amount_cents(val: Option<&Value>) -> Option<i64> {
    match val {
        Some(Value::Number(n)) => n
            .as_i64()
            .or_else(|| n.as_f64().filter(|f| f.is_finite()).map(|f| f.round() as i64)),
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else {
                trimmed.parse::<i64>().ok()
            }
        }
        _ => None,
    }
}

pub fn extract_and_normalize_analysis_json(raw: &str) -> Result<String, String> {
    let unfenced = strip_markdown_code_fences(raw);
    let parsed = serde_json::from_str::<Value>(&unfenced).or_else(|_| {
        if let (Some(start), Some(end)) = (unfenced.find('{'), unfenced.rfind('}')) {
            if start < end {
                return serde_json::from_str::<Value>(&unfenced[start..=end]);
            }
        }
        Err(serde_json::Error::io(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "Kein JSON-Objekt gefunden",
        )))
    });

    let value = parsed.map_err(|e| format!("KI-Analyse lieferte kein gültiges JSON: {e}"))?;
    let obj = value
        .as_object()
        .ok_or_else(|| "KI-Analyse lieferte kein JSON-Objekt.".to_string())?;

    let mut normalized = Map::new();
    normalized.insert(
        "doc_type".to_string(),
        Value::String(canonicalize_doc_type(&value_as_clean_string(obj.get("doc_type")))),
    );
    for field in [
        "topic",
        "sender_company",
        "recipient",
        "order_ref",
        "invoice_ref",
        "amount_display",
        "currency",
        "iban",
        "doc_date",
        "summary",
    ] {
        normalized.insert(
            field.to_string(),
            Value::String(value_as_clean_string(obj.get(field))),
        );
    }
    normalized.insert(
        "tags".to_string(),
        Value::String(value_as_tags_string(obj.get("tags"))),
    );
    normalized.insert(
        "amount_cents".to_string(),
        match value_as_amount_cents(obj.get("amount_cents")) {
            Some(cents) => Value::Number(cents.into()),
            None => Value::Null,
        },
    );

    serde_json::to_string(&Value::Object(normalized))
        .map_err(|e| format!("Normalisiertes Analyse-JSON konnte nicht serialisiert werden: {e}"))
}

pub fn format_api_error(status: reqwest::StatusCode, raw_body: &str) -> String {
    let hint = match status.as_u16() {
        401 => " (API-Schlüssel ungültig oder abgelaufen)",
        402 | 429 => " (Kontingent oder Rate-Limit erreicht)",
        404 => " (Modell oder Endpunkt nicht gefunden)",
        _ => "",
    };
    let detail = if let Ok(val) = serde_json::from_str::<Value>(raw_body) {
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

fn json_schema_instructions() -> &'static str {
    concat!(
        "Antworte AUSSCHLIESSLICH mit einem gültigen JSON-Objekt (ohne Markdown-Codeblock, ohne Zusatztext) mit exakt diesen Feldern:\n",
        "{\n",
        "  \"doc_type\": \"Eine der folgenden Arten: Rechnung, Angebot, Auftrag, Vertrag, Quittung, Bescheid, Brief, Bild / Foto, Notiz, Sonstiges\",\n",
        "  \"topic\": \"Kurzes deutsches Thema / Betreff (z. B. Stromabrechnung 2026, Küchenrenovierung, Ostsee-Urlaub)\",\n",
        "  \"sender_company\": \"Firma, Behörde oder Absender (oder leerer String \\\"\\\")\",\n",
        "  \"recipient\": \"Adressat / Empfänger (oder \\\"\\\")\",\n",
        "  \"order_ref\": \"Auftrags-, Vertrags- oder Kundennummer (oder \\\"\\\")\",\n",
        "  \"invoice_ref\": \"Rechnungsnummer oder Rechnungsreferenz (oder \\\"\\\")\",\n",
        "  \"amount_display\": \"Gesamtbetrag lesbar auf Deutsch z. B. \\\"984,20 EUR\\\" (oder \\\"\\\")\",\n",
        "  \"amount_cents\": 98420,\n",
        "  \"currency\": \"Währungscode z. B. \\\"EUR\\\" (oder \\\"\\\")\",\n",
        "  \"iban\": \"Kontonummer / IBAN falls vorhanden (oder \\\"\\\")\",\n",
        "  \"doc_date\": \"Dokumentdatum im Format YYYY-MM-DD (oder \\\"\\\")\",\n",
        "  \"tags\": \"4-6 prägnante deutsche Tags, kommagetrennt (Art, Thema, Firma, Inhalt)\",\n",
        "  \"summary\": \"2-3 klare deutsche Sätze zum Inhalt\"\n",
        "}\n",
        "Regeln: Wenn kein Betrag vorhanden ist, setze \"amount_cents\": null, \"amount_display\": \"\" und \"currency\": \"\". ",
        "Erfinde niemals Daten – lasse nicht vorhandene Felder leer (\"\")."
    )
}

pub fn build_document_analysis_request(file_name: &str, kind: &str, text: &str) -> Value {
    let clipped = truncate_chars(text.trim(), MAX_INPUT_CHARS);
    let safe_name = if file_name.trim().is_empty() {
        "Unbekannte Datei"
    } else {
        file_name.trim()
    };
    let safe_kind = if kind.trim().is_empty() {
        "dokument"
    } else {
        kind.trim()
    };
    let content_section = if clipped.is_empty() {
        "(Kein extrahierter Text vorhanden – klassifiziere vorsichtig anhand von Dateiname und Dateityp.)".to_string()
    } else {
        clipped
    };

    let prompt = format!(
        "Analysiere das folgende Dokument für ein deutsches privates/geschäftliches Dokumentenarchiv.\n\
         Dateiname: {safe_name}\n\
         Dateikategorie: {safe_kind}\n\n\
         {schema}\n\n\
         Dokumentinhalt:\n{content_section}",
        schema = json_schema_instructions()
    );

    json!({
        "model": MODEL,
        "response_format": { "type": "json_object" },
        "messages": [{ "role": "user", "content": prompt }],
    })
}

pub fn build_image_analysis_request(
    file_name: &str,
    mime_type: &str,
    image_bytes: &[u8],
    ocr_text: &str,
) -> Value {
    let safe_name = if file_name.trim().is_empty() {
        "Unbekanntes Bild"
    } else {
        file_name.trim()
    };
    let normalized_mime = mime_type.trim().to_ascii_lowercase();
    let encoded = crate::viewer::encode_base64(image_bytes);
    let data_url = format!("data:{normalized_mime};base64,{encoded}");

    let ocr_clipped = truncate_chars(ocr_text.trim(), MAX_VISION_OCR_CHARS);
    let ocr_section = if ocr_clipped.is_empty() {
        "OCR-Text: (kein Text per OCR erkannt)".to_string()
    } else {
        format!("Zusätzlicher OCR-Text (als Orientierung, bitte anhand des Bildes prüfen):\n{ocr_clipped}")
    };

    let prompt = format!(
        "Analysiere dieses Bild für ein deutsches Dokumentenarchiv.\n\
         Dateiname: {safe_name}\n\
         Wichtige Unterscheidung:\n\
         - Falls es sich um ein Foto, Motiv, eine Grafik oder ein Bild OHNE Dokumententext handelt: \
           beschreibe klar und anschaulich auf Deutsch in \"summary\", was auf dem Bild zu sehen ist, \
           setze \"doc_type\": \"Bild / Foto\", wähle ein passendes \"topic\" und vergib 4-6 beschreibende deutsche \"tags\".\n\
         - Falls es sich um einen Scan, Beleg, eine Quittung, Rechnung oder einen Brief handelt: \
           wähle die passende \"doc_type\" (z. B. \"Rechnung\", \"Quittung\", \"Brief\") und extrahiere ZUSÄTZLICH \
           \"sender_company\", \"recipient\", \"order_ref\", \"invoice_ref\", \"amount_display\", \"amount_cents\", \"currency\", \"iban\" und \"doc_date\".\n\n\
         {schema}\n\n\
         {ocr_section}",
        schema = json_schema_instructions()
    );

    json!({
        "model": MODEL,
        "response_format": { "type": "json_object" },
        "messages": [{
            "role": "user",
            "content": [
                { "type": "text", "text": prompt },
                { "type": "image_url", "image_url": { "url": data_url } }
            ]
        }],
    })
}

fn send_chat_request(
    api_key: &str,
    task_label: &str,
    body: &Value,
    timeout: Duration,
) -> Result<String, String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(timeout)
        .user_agent(format!("Gideons-LokDok/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| {
            let msg = format!("HTTP-Client-Fehler: {e}");
            log_error(&format!("Mistral KI ({task_label}, {MODEL}): {msg}"));
            msg
        })?;

    let response = client
        .post(CHAT_COMPLETIONS_URL)
        .bearer_auth(api_key)
        .json(body)
        .send()
        .map_err(|e| {
            let msg = format!("Netzwerkfehler: {e}");
            log_error(&format!("Mistral KI ({task_label}, {MODEL}): {msg}"));
            msg
        })?;

    let status = response.status();
    let raw_body = response.text().map_err(|e| {
        let msg = format!("Antwortkörper nicht lesbar (HTTP {status}): {e}");
        log_error(&format!("Mistral KI ({task_label}, {MODEL}): {msg}"));
        msg
    })?;

    if !status.is_success() {
        let msg = format_api_error(status, &raw_body);
        log_error(&format!("Mistral KI ({task_label}, {MODEL}): {msg}"));
        return Err(msg);
    }

    let value: Value = serde_json::from_str(&raw_body).map_err(|e| {
        let snippet = crate::logging::redact_secrets(&truncate_chars(raw_body.trim(), 300));
        let msg = format!("Antwort nicht als JSON lesbar (HTTP {status}): {e}");
        log_error(&format!(
            "Mistral KI ({task_label}, {MODEL}): {msg} | Body: {snippet}"
        ));
        msg
    })?;

    extract_message_text(&value).map_err(|msg| {
        let snippet = crate::logging::redact_secrets(&truncate_chars(&value.to_string(), 300));
        log_error(&format!(
            "Mistral KI ({task_label}, {MODEL}): {msg} | Antwort: {snippet}"
        ));
        msg
    })
}

pub fn analyze_document(
    api_key: &str,
    file_name: &str,
    kind: &str,
    text: &str,
) -> Result<String, String> {
    let key = api_key.trim();
    if key.is_empty() {
        let msg = "Kein Mistral-API-Schlüssel hinterlegt.".to_string();
        log_error(&format!("Mistral KI (analyze): {msg}"));
        return Err(msg);
    }

    let body = build_document_analysis_request(file_name, kind, text);
    let raw = send_chat_request(key, "analyze", &body, Duration::from_secs(60))?;
    extract_and_normalize_analysis_json(&raw).map_err(|msg| {
        let snippet = crate::logging::redact_secrets(&truncate_chars(&raw, 300));
        log_error(&format!(
            "Mistral KI (analyze, {MODEL}): {msg} | Antwort: {snippet}"
        ));
        msg
    })
}

fn analyze_image_with_handlers<FV, FT>(
    api_key: &str,
    file_name: &str,
    mime_type: &str,
    image_bytes: &[u8],
    ocr_text: &str,
    vision_call: FV,
    text_fallback: FT,
) -> Result<String, String>
where
    FV: FnOnce(&str, &Value) -> Result<String, String>,
    FT: FnOnce(&str, &str, &str, &str) -> Result<String, String>,
{
    let key = api_key.trim();
    if key.is_empty() {
        let msg = "Kein Mistral-API-Schlüssel hinterlegt.".to_string();
        log_error(&format!("Mistral KI (vision-analyze): {msg}"));
        return Err(msg);
    }

    if let Err(reason) = can_use_vision(mime_type, image_bytes) {
        log_info(&format!(
            "Mistral Vision für '{}' übersprungen ({reason}) – Fallback auf Textanalyse.",
            file_name
        ));
        return text_fallback(key, file_name, "bild", ocr_text);
    }

    let body = build_image_analysis_request(file_name, mime_type, image_bytes, ocr_text);
    let raw = vision_call(key, &body)?;
    extract_and_normalize_analysis_json(&raw).map_err(|msg| {
        let snippet = crate::logging::redact_secrets(&truncate_chars(&raw, 300));
        log_error(&format!(
            "Mistral KI (vision-analyze, {MODEL}): {msg} | Antwort: {snippet}"
        ));
        msg
    })
}

pub fn analyze_image(
    api_key: &str,
    file_name: &str,
    mime_type: &str,
    image_bytes: &[u8],
    ocr_text: &str,
) -> Result<String, String> {
    analyze_image_with_handlers(
        api_key,
        file_name,
        mime_type,
        image_bytes,
        ocr_text,
        |key, body| send_chat_request(key, "vision-analyze", body, Duration::from_secs(90)),
        analyze_document,
    )
}

pub fn generate(api_key: &str, task: &str, text: &str) -> Result<String, String> {
    if task == "analyze" {
        return analyze_document(api_key, "", "dokument", text);
    }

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

    send_chat_request(key, task, &body, Duration::from_secs(60))
}

pub fn build_pdf_ocr_request(pdf_bytes: &[u8]) -> Value {
    let encoded = crate::viewer::encode_base64(pdf_bytes);
    let data_url = format!("data:application/pdf;base64,{encoded}");
    json!({
        "model": OCR_MODEL,
        "document": {
            "type": "document_url",
            "document_url": data_url
        }
    })
}

pub fn extract_ocr_markdown(value: &Value) -> Result<String, String> {
    let pages = value["pages"]
        .as_array()
        .ok_or_else(|| "Mistral OCR Antwort enthält keine Seiten ('pages').".to_string())?;
    let mut parts = Vec::new();
    for page in pages {
        if let Some(md) = page["markdown"].as_str() {
            let trimmed = md.trim();
            if !trimmed.is_empty() {
                parts.push(trimmed);
            }
        }
    }
    let joined = parts.join("\n\n").trim().to_string();
    if joined.is_empty() {
        return Err("Mistral OCR erkannte keinen Text im PDF.".to_string());
    }
    Ok(joined)
}

pub fn ocr_pdf(api_key: &str, file_name: &str, pdf_bytes: &[u8]) -> Result<String, String> {
    let key = api_key.trim();
    if key.is_empty() {
        let msg = "Kein Mistral-API-Schlüssel hinterlegt.".to_string();
        log_error(&format!("Mistral OCR ({file_name}): {msg}"));
        return Err(msg);
    }
    if pdf_bytes.is_empty() {
        return Err("PDF-Datei ist leer.".to_string());
    }
    if pdf_bytes.len() > MAX_OCR_PDF_BYTES {
        return Err(format!(
            "PDF ist zu groß für Mistral OCR ({} Bytes, Limit {} Bytes)",
            pdf_bytes.len(),
            MAX_OCR_PDF_BYTES
        ));
    }

    let body = build_pdf_ocr_request(pdf_bytes);
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(120))
        .user_agent(format!("Gideons-LokDok/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| {
            let msg = format!("HTTP-Client-Fehler: {e}");
            log_error(&format!("Mistral OCR ({file_name}, {OCR_MODEL}): {msg}"));
            msg
        })?;

    let response = client
        .post(OCR_URL)
        .bearer_auth(key)
        .json(&body)
        .send()
        .map_err(|e| {
            let msg = format!("Netzwerkfehler: {e}");
            log_error(&format!("Mistral OCR ({file_name}, {OCR_MODEL}): {msg}"));
            msg
        })?;

    let status = response.status();
    let raw_body = response.text().map_err(|e| {
        let msg = format!("Antwortkörper nicht lesbar (HTTP {status}): {e}");
        log_error(&format!("Mistral OCR ({file_name}, {OCR_MODEL}): {msg}"));
        msg
    })?;

    if !status.is_success() {
        let msg = format_api_error(status, &raw_body);
        log_error(&format!("Mistral OCR ({file_name}, {OCR_MODEL}): {msg}"));
        return Err(msg);
    }

    let value: Value = serde_json::from_str(&raw_body).map_err(|e| {
        let snippet = crate::logging::redact_secrets(&truncate_chars(raw_body.trim(), 300));
        let msg = format!("Mistral OCR Antwort nicht als JSON lesbar (HTTP {status}): {e}");
        log_error(&format!(
            "Mistral OCR ({file_name}, {OCR_MODEL}): {msg} | Body: {snippet}"
        ));
        msg
    })?;

    let extracted = extract_ocr_markdown(&value).map_err(|msg| {
        log_error(&format!("Mistral OCR ({file_name}, {OCR_MODEL}): {msg}"));
        msg
    })?;

    log_info(&format!(
        "Mistral OCR erfolgreich für '{}': {} Zeichen extrahiert ({OCR_MODEL})",
        file_name,
        extracted.chars().count()
    ));
    Ok(extracted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::StatusCode;
    use std::cell::Cell;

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
    fn strips_markdown_code_fences_from_json() {
        let fenced = "```json\n{\"doc_type\":\"Rechnung\"}\n```";
        assert_eq!(
            strip_markdown_code_fences(fenced),
            "{\"doc_type\":\"Rechnung\"}"
        );

        let plain_fence = "```\n{\"doc_type\":\"Brief\"}\n```";
        assert_eq!(
            strip_markdown_code_fences(plain_fence),
            "{\"doc_type\":\"Brief\"}"
        );

        let raw = "  {\"doc_type\":\"Notiz\"}  ";
        assert_eq!(strip_markdown_code_fences(raw), "{\"doc_type\":\"Notiz\"}");
    }

    #[test]
    fn extracts_and_normalizes_structured_analysis_json() {
        let raw = "```json\n{\n\
            \"doc_type\": \"rechnung\",\n\
            \"topic\": \"  Stromabrechnung 2026 \",\n\
            \"sender_company\": \"Stadtwerke Musterstadt GmbH\",\n\
            \"recipient\": null,\n\
            \"order_ref\": \"KD-44102\",\n\
            \"invoice_ref\": \"RE-2026-0815\",\n\
            \"amount_display\": \"984,20 EUR\",\n\
            \"amount_cents\": 98420,\n\
            \"currency\": \"EUR\",\n\
            \"iban\": \"DE89370400440532013000\",\n\
            \"doc_date\": \"2026-02-14\",\n\
            \"tags\": [\"Rechnung\", \"Strom\", \"Stadtwerke\", \"Energie\"],\n\
            \"summary\": \"Jahresabrechnung für Stromlieferung.\"\n\
        }\n```";

        let normalized = extract_and_normalize_analysis_json(raw).unwrap();
        let val: Value = serde_json::from_str(&normalized).unwrap();
        assert_eq!(val["doc_type"], "Rechnung");
        assert_eq!(val["topic"], "Stromabrechnung 2026");
        assert_eq!(val["sender_company"], "Stadtwerke Musterstadt GmbH");
        assert_eq!(val["recipient"], "");
        assert_eq!(val["order_ref"], "KD-44102");
        assert_eq!(val["invoice_ref"], "RE-2026-0815");
        assert_eq!(val["amount_display"], "984,20 EUR");
        assert_eq!(val["amount_cents"], 98420);
        assert_eq!(val["currency"], "EUR");
        assert_eq!(val["iban"], "DE89370400440532013000");
        assert_eq!(val["doc_date"], "2026-02-14");
        assert_eq!(val["tags"], "Rechnung, Strom, Stadtwerke, Energie");
        assert_eq!(val["summary"], "Jahresabrechnung für Stromlieferung.");

        // Also handles surrounding prose and null amount_cents
        let wrapped = "Hier ist das Ergebnis:\n{\"doc_type\":\"foto\",\"topic\":\"Ostsee\",\"tags\":\"Urlaub, Strand\",\"summary\":\"Strand am Meer.\",\"amount_cents\":null}";
        let normalized2 = extract_and_normalize_analysis_json(wrapped).unwrap();
        let val2: Value = serde_json::from_str(&normalized2).unwrap();
        assert_eq!(val2["doc_type"], "Bild / Foto");
        assert_eq!(val2["topic"], "Ostsee");
        assert!(val2["amount_cents"].is_null());
        assert_eq!(val2["iban"], "");

        // Rejects non-JSON / JSON array
        assert!(extract_and_normalize_analysis_json("kein json").is_err());
        assert!(extract_and_normalize_analysis_json("[1, 2, 3]").is_err());
    }

    #[test]
    fn builds_document_and_multimodal_vision_payloads() {
        let doc_req = build_document_analysis_request("rechnung.pdf", "pdf", "Rechnung über 100 EUR");
        assert_eq!(doc_req["model"], MODEL);
        assert_eq!(doc_req["response_format"]["type"], "json_object");
        let prompt = doc_req["messages"][0]["content"].as_str().unwrap();
        assert!(prompt.contains("rechnung.pdf"));
        assert!(prompt.contains("Rechnung über 100 EUR"));
        assert!(prompt.contains("\"amount_cents\""));

        let png_bytes = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        let vis_req = build_image_analysis_request("urlaub.png", "IMAGE/PNG", &png_bytes, "");
        assert_eq!(vis_req["model"], MODEL);
        assert_eq!(vis_req["response_format"]["type"], "json_object");
        let parts = vis_req["messages"][0]["content"].as_array().unwrap();
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0]["type"], "text");
        assert!(parts[0]["text"].as_str().unwrap().contains("Bild / Foto"));
        assert_eq!(parts[1]["type"], "image_url");
        let url = parts[1]["image_url"]["url"].as_str().unwrap();
        assert_eq!(
            url,
            format!("data:image/png;base64,{}", crate::viewer::encode_base64(&png_bytes))
        );
    }

    #[test]
    fn vision_guard_and_fallback_handling() {
        assert!(can_use_vision("image/png", b"abc").is_ok());
        assert!(can_use_vision("image/JPEG", b"abc").is_ok());
        assert!(can_use_vision("image/webp", b"abc").is_ok());
        assert!(can_use_vision("image/bmp", b"abc").is_ok());
        assert!(can_use_vision("image/tiff", b"abc").is_err());
        assert!(can_use_vision("image/png", &[]).is_err());

        // Oversized image falls back to text analysis without calling vision endpoint
        let oversized = vec![0u8; MAX_VISION_IMAGE_BYTES + 1];
        assert!(can_use_vision("image/jpeg", &oversized).is_err());

        let vision_called = Cell::new(false);
        let fallback_called = Cell::new(false);
        let res = analyze_image_with_handlers(
            "dummy-key",
            "gross.jpg",
            "image/jpeg",
            &oversized,
            "OCR Text",
            |_, _| {
                vision_called.set(true);
                Ok("{}".to_string())
            },
            |_, name, kind, text| {
                fallback_called.set(true);
                assert_eq!(name, "gross.jpg");
                assert_eq!(kind, "bild");
                assert_eq!(text, "OCR Text");
                Ok("{\"doc_type\":\"Bild / Foto\",\"summary\":\"Fallback\"}".to_string())
            },
        )
        .unwrap();
        assert!(!vision_called.get());
        assert!(fallback_called.get());
        assert!(res.contains("Fallback"));

        // Unsupported TIFF MIME also falls back cleanly
        let tiff_vision = Cell::new(false);
        let tiff_fallback = Cell::new(false);
        let _ = analyze_image_with_handlers(
            "dummy-key",
            "fax.tif",
            "image/tiff",
            b"II*\0",
            "Faxtext",
            |_, _| {
                tiff_vision.set(true);
                Ok("{}".to_string())
            },
            |_, name, _, text| {
                tiff_fallback.set(true);
                assert_eq!(name, "fax.tif");
                assert_eq!(text, "Faxtext");
                Ok("{\"doc_type\":\"Brief\"}".to_string())
            },
        )
        .unwrap();
        assert!(!tiff_vision.get());
        assert!(tiff_fallback.get());

        // Valid PNG invokes Vision endpoint and normalizes JSON response
        let png_vision = Cell::new(false);
        let png_res = analyze_image_with_handlers(
            "dummy-key",
            "ostsee.png",
            "image/png",
            b"\x89PNG\r\n\x1a\n",
            "",
            |_, body| {
                png_vision.set(true);
                assert_eq!(body["messages"][0]["content"][1]["type"], "image_url");
                Ok("```json\n{\"doc_type\":\"Bild / Foto\",\"topic\":\"Strand\",\"tags\":[\"Ostsee\",\"Strand\"],\"summary\":\"Ein sonniger Strand.\"}\n```".to_string())
            },
            |_, _, _, _| panic!("fallback should not run for valid PNG"),
        )
        .unwrap();
        assert!(png_vision.get());
        let parsed: Value = serde_json::from_str(&png_res).unwrap();
        assert_eq!(parsed["doc_type"], "Bild / Foto");
        assert_eq!(parsed["tags"], "Ostsee, Strand");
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
        assert!(generate("   ", "analyze", "Hallo").is_err());
        assert!(analyze_document("   ", "a.txt", "text", "Hallo").is_err());
        assert!(analyze_image("   ", "a.png", "image/png", b"abc", "").is_err());
        assert!(ocr_pdf("   ", "a.pdf", b"%PDF-1.4").is_err());
        assert!(ocr_pdf("dummy-key", "a.pdf", &[]).is_err());
        assert!(generate("dummy-key", "unknown", "Hallo").is_err());
    }

    #[test]
    fn builds_and_parses_mistral_pdf_ocr_payloads() {
        let sample_pdf = b"%PDF-1.4\n%test";
        let req = build_pdf_ocr_request(sample_pdf);
        assert_eq!(req["model"], OCR_MODEL);
        assert_eq!(req["document"]["type"], "document_url");
        assert_eq!(
            req["document"]["document_url"].as_str().unwrap(),
            format!(
                "data:application/pdf;base64,{}",
                crate::viewer::encode_base64(sample_pdf)
            )
        );

        let resp = json!({
            "pages": [
                { "index": 0, "markdown": "  # Rechnung RE-2026-01\nBetrag: 199,00 EUR  " },
                { "index": 1, "markdown": "   " },
                { "index": 2, "markdown": "IBAN: DE89370400440532013000" }
            ]
        });
        let md = extract_ocr_markdown(&resp).unwrap();
        assert_eq!(
            md,
            "# Rechnung RE-2026-01\nBetrag: 199,00 EUR\n\nIBAN: DE89370400440532013000"
        );

        assert!(extract_ocr_markdown(&json!({ "pages": [] })).is_err());
        assert!(extract_ocr_markdown(&json!({ "pages": [{ "markdown": "   " }] })).is_err());
        assert!(extract_ocr_markdown(&json!({})).is_err());
    }
}
