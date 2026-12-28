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

export function kindLabel(kind: string): string {
  switch (kind) {
    case "bild":
      return "Bild / Scan";
    case "text":
      return "Textdatei";
    case "pdf":
      return "PDF";
    default:
      return "Datei";
  }
}

export type OcrMeta = {
  label: string;
  tone: "ok" | "muted" | "error";
  detail?: string;
};

export function ocrStatusMeta(status: string): OcrMeta {
  if (status === "erledigt") {
    return { label: "Text erkannt", tone: "ok" };
  }
  if (status === "uebersprungen") {
    return {
      label: "Kein OCR",
      tone: "muted",
      detail: "Für dieses Dateiformat wird aktuell noch kein automatisches OCR durchgeführt.",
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

export type DiagnosticHint = {
  text: string;
  action?: "choose-folder" | "open-ai" | "setup-ocr";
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
      text: "Optional für automatische Tags und Zusammenfassungen. Alle lokalen Funktionen laufen auch ohne Schlüssel.",
      action: "open-ai",
      actionLabel: "KI einrichten",
    };
  }
  if (check.name.includes("KI-Queue")) {
    return {
      text: "Einige KI-Aufgaben sind nach 3 Versuchen fehlgeschlagen. Du kannst sie in der KI-Ansicht erneut einreihen.",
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
  return null;
}
