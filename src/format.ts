import type { CheckEntry } from "./types";

const sizeFormatter = new Intl.NumberFormat("de-DE", {
  maximumFractionDigits: 1,
});

const dateTimeFormatter = new Intl.DateTimeFormat("de-DE", {
  day: "2-digit",
  month: "2-digit",
  year: "numeric",
  hour: "2-digit",
  minute: "2-digit",
});

const shortDateFormatter = new Intl.DateTimeFormat("de-DE", {
  day: "2-digit",
  month: "2-digit",
  year: "numeric",
});

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return "0 B";
  if (bytes < 1024) return `${bytes} B`;
  const kb = bytes / 1024;
  if (kb < 1024) return `${sizeFormatter.format(kb)} KB`;
  const mb = kb / 1024;
  if (mb < 1024) return `${sizeFormatter.format(mb)} MB`;
  return `${sizeFormatter.format(mb / 1024)} GB`;
}

export function formatDateTime(unixSeconds: number): string {
  if (!unixSeconds || !Number.isFinite(unixSeconds)) return "Unbekannt";
  return dateTimeFormatter.format(new Date(unixSeconds * 1000));
}

export function formatShortDate(unixSeconds: number): string {
  if (!unixSeconds || !Number.isFinite(unixSeconds)) return "–";
  return shortDateFormatter.format(new Date(unixSeconds * 1000));
}

export function formatReportTimestamp(raw: string): string {
  const num = Number(raw);
  if (Number.isFinite(num) && num > 0) {
    return formatDateTime(num);
  }
  return raw || "Gerade eben";
}

export function formatIsoDate(iso: string | null | undefined): string {
  if (!iso) return "";
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  return dateTimeFormatter.format(date);
}

export function folderBasename(dirPath: string): string {
  if (!dirPath) return "";
  const cleaned = dirPath.replace(/[\\/]+$/, "");
  const parts = cleaned.split(/[\\/]/);
  return parts[parts.length - 1] || dirPath;
}

export function parseTags(raw: string): string[] {
  if (!raw.trim()) return [];
  const seen = new Set<string>();
  const out: string[] = [];
  for (const part of raw.split(",")) {
    const tag = part.trim();
    const key = tag.toLowerCase();
    if (tag && !seen.has(key)) {
      seen.add(key);
      out.push(tag);
    }
  }
  return out;
}

const currencyNumberFormatter = new Intl.NumberFormat("de-DE", {
  minimumFractionDigits: 2,
  maximumFractionDigits: 2,
});

export function formatAmountCents(cents: number, currency = "EUR"): string {
  if (!Number.isFinite(cents)) return "";
  const formatted = currencyNumberFormatter.format(cents / 100);
  const curr = currency.trim() || "EUR";
  return `${formatted} ${curr}`;
}

export function parseAmountInput(raw: string): {
  amount_display: string;
  amount_cents: number | null;
  currency: string;
} {
  const trimmed = raw.trim();
  if (!trimmed) {
    return { amount_display: "", amount_cents: null, currency: "" };
  }
  let currency = "EUR";
  if (/\bUSD\b|\$/i.test(trimmed)) currency = "USD";
  else if (/\bCHF\b/i.test(trimmed)) currency = "CHF";
  else if (/\bGBP\b|£/i.test(trimmed)) currency = "GBP";
  else if (/\bEUR\b|€/i.test(trimmed)) currency = "EUR";

  const match = trimmed.match(/-?\d[\d.,\s]*/);
  if (!match) {
    return { amount_display: trimmed, amount_cents: null, currency: "" };
  }
  const numRaw = match[0].replace(/\s+/g, "");
  let normalized = numRaw;
  if (numRaw.includes(",") && numRaw.includes(".")) {
    // Assume German format 1.234,56 if comma comes last
    if (numRaw.lastIndexOf(",") > numRaw.lastIndexOf(".")) {
      normalized = numRaw.replace(/\./g, "").replace(",", ".");
    } else {
      normalized = numRaw.replace(/,/g, "");
    }
  } else if (numRaw.includes(",")) {
    normalized = numRaw.replace(",", ".");
  }
  const value = Number.parseFloat(normalized);
  if (!Number.isFinite(value)) {
    return { amount_display: trimmed, amount_cents: null, currency: "" };
  }
  const cents = Math.round(value * 100);
  return {
    amount_display: formatAmountCents(cents, currency),
    amount_cents: cents,
    currency,
  };
}

export function formatDocDate(iso: string | null | undefined): string {
  const trimmed = (iso || "").trim();
  if (!trimmed) return "";
  const m = trimmed.match(/^(\d{4})-(\d{2})-(\d{2})$/);
  if (m) {
    return `${m[3]}.${m[2]}.${m[1]}`;
  }
  return trimmed;
}

export function formatIban(iban: string): string {
  const clean = iban.replace(/\s+/g, "").toUpperCase();
  if (!clean) return "";
  return clean.replace(/(.{4})(?=.)/g, "$1 ");
}

export function kindLabel(kind: string): string {
  switch (kind) {
    case "bild":
      return "Bild / Scan";
    case "text":
      return "Textdatei";
    case "pdf":
      return "PDF";
    case "sonstiges":
      return "Sonstiges";
    default:
      return "Datei";
  }
}

export type OcrMeta = {
  label: string;
  tone: "ok" | "warn" | "muted" | "error";
  detail?: string;
};

export function ocrStatusMeta(status: string, textLen?: number): OcrMeta {
  if (status === "erledigt") {
    const label =
      typeof textLen === "number" && textLen > 0
        ? `Text erkannt · ${textLen.toLocaleString("de-DE")} Zeichen`
        : "Text erkannt";
    return { label, tone: "ok" };
  }
  if (status === "kein_text") {
    return {
      label: "Kein Text erkannt",
      tone: "warn",
      detail:
        "Im Dokument wurde lokal kein lesbarer Text gefunden (z. B. reines Foto oder schwer lesbarer Scan). Bilder werden per Mistral Vision beschrieben; bei PDFs kannst du „OCR neu ausführen“ nutzen oder die Mistral KI-Queue starten (nutzt automatisch Mistral OCR).",
    };
  }
  if (status === "uebersprungen") {
    return {
      label: "Kein OCR",
      tone: "muted",
      detail:
        "Für diese Datei wurde noch kein automatisches OCR durchgeführt. Bei PDFs kannst du „OCR neu ausführen“ direkt im Inspektor oder in den Einstellungen starten.",
    };
  }
  if (status.startsWith("fehler:")) {
    return {
      label: "OCR-Fehler",
      tone: "error",
      detail: status.replace(/^fehler:\s*/i, ""),
    };
  }
  return { label: status || "Unbekannt", tone: "muted" };
}

export function aiTaskLabel(task: string): string {
  switch (task) {
    case "analyze":
      return "KI-Analyse";
    case "tags":
      return "Tags";
    case "summary":
    case "zusammenfassung":
      return "Zusammenfassung";
    default:
      return task;
  }
}

export function aiTaskStatusMeta(status: string): {
  label: string;
  tone: "ok" | "warn" | "error" | "muted";
} {
  switch (status) {
    case "erledigt":
    case "done":
      return { label: "Erledigt", tone: "ok" };
    case "ausstehend":
    case "offen":
    case "pending":
      return { label: "Ausstehend", tone: "warn" };
    case "laeuft":
      return { label: "Läuft…", tone: "warn" };
    case "fehlgeschlagen":
    case "failed":
      return { label: "Fehlgeschlagen", tone: "error" };
    default:
      return { label: status || "Unbekannt", tone: "muted" };
  }
}

export function logLineLevel(line: string): "error" | "warn" | "info" {
  if (/\b(ERROR|FEHLER)\b|fehlgeschlagen|HTTP [45]\d\d/i.test(line)) {
    return "error";
  }
  if (/\b(WARN|WARNUNG|HINWEIS)\b|kein_text|unbekanntes format/i.test(line)) {
    return "warn";
  }
  return "info";
}

export type DiagnosticHint = {
  text: string;
  action?: "choose-folder" | "open-ai" | "setup-ocr" | "copy-formats";
  actionLabel?: string;
};

export function diagnosticHint(check: CheckEntry): DiagnosticHint | null {
  if (check.ok) return null;
  if (check.name.includes("Ablageordner")) {
    return {
      text: "Wähle einen bestehenden Ordner auf deinem PC, in dem deine Dokumente liegen sollen.",
      action: "choose-folder",
      actionLabel: "Ablageordner wählen",
    };
  }
  if (check.name.includes("Mistral")) {
    return {
      text: "Optional für automatische strukturierte Felder, Bild-Beschreibungen (Vision) und Stakeholder-Profile. Alle lokalen Funktionen laufen auch ohne Schlüssel.",
      action: "open-ai",
      actionLabel: "KI einrichten",
    };
  }
  if (check.name.includes("KI-Queue")) {
    return {
      text: "Einige KI-Aufgaben sind fehlgeschlagen. Unten im Abschnitt „KI-Warteschlangen-Fehler“ siehst du den genauen Fehlertext – danach kannst du sie erneut einreihen.",
      action: "open-ai",
      actionLabel: "Zur KI-Warteschlange",
    };
  }
  if (check.name.includes("Tesseract")) {
    return {
      text: "Tesseract OCR (inkl. Sprachpakete Deutsch & Englisch) kann direkt in LokDok automatisch heruntergeladen und eingerichtet werden – ohne manuelle PATH-Konfiguration.",
      action: "setup-ocr",
      actionLabel: "Tesseract OCR jetzt einrichten",
    };
  }
  if (check.name.includes("Dateiformat")) {
    return {
      text: "Es wurden Dateien mit noch nicht nativ unterstütztem Format importiert. Kopiere unten das Format-Protokoll, damit Unterstützung für diese Formate ergänzt werden kann.",
      action: "copy-formats",
      actionLabel: "Format-Protokoll kopieren",
    };
  }
  return null;
}
