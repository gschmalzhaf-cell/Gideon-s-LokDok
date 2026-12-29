import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open, save } from "@tauri-apps/plugin-dialog";
import type {
  AiStatus,
  AiTaskInfo,
  DiagnoseReport,
  DocumentInfo,
  DocumentPreview,
  OcrSetupProgress,
  OcrStatus,
  SyncResult,
  UpdateInfo,
  UpdateProgress,
} from "./types";

declare global {
  interface Window {
    __TAURI_INTERNALS__?: unknown;
  }
}

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && Boolean(window.__TAURI_INTERNALS__);
}

function demoModeParam(): string | null {
  if (typeof window === "undefined" || isTauriRuntime()) return null;
  return new URLSearchParams(window.location.search).get("demo");
}

export function isDemoMode(): boolean {
  return demoModeParam() !== null;
}

// --- strictly-gated browser preview state (never active inside Tauri) ---
function utf8ToBase64(text: string): string {
  const bytes = new TextEncoder().encode(text);
  let binary = "";
  for (let i = 0; i < bytes.length; i++) {
    binary += String.fromCharCode(bytes[i]);
  }
  return btoa(binary);
}

function makeTextPreview(text: string): string {
  const compact = text.replace(/\s+/g, " ").trim();
  if (compact.length <= 180) return compact;
  return `${compact.slice(0, 179).trimEnd()}…`;
}

function createDemoScanSvg(
  title: string,
  subtitle: string,
  lines: string[],
  accent = "#1b604c"
): string {
  const esc = (s: string) =>
    s
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;");
  const body = lines
    .map(
      (line, idx) =>
        `<text x="64" y="${230 + idx * 34}" font-family="Segoe UI, Arial, sans-serif" font-size="18" fill="#23302b">${esc(line)}</text>`
    )
    .join("");
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="840" height="1120" viewBox="0 0 840 1120">
  <rect width="840" height="1120" fill="#fcfcfa"/>
  <rect x="32" y="32" width="776" height="1056" rx="6" fill="#ffffff" stroke="#d9dfd7" stroke-width="2"/>
  <rect x="32" y="32" width="776" height="128" rx="6" fill="${accent}"/>
  <text x="64" y="92" font-family="Segoe UI, Arial, sans-serif" font-size="30" font-weight="700" fill="#ffffff">${esc(title)}</text>
  <text x="64" y="130" font-family="Segoe UI, Arial, sans-serif" font-size="17" fill="#d9efe7">${esc(subtitle)}</text>
  <line x1="64" y1="192" x2="776" y2="192" stroke="#dde3dc" stroke-width="1.5"/>
  ${body}
  <rect x="64" y="880" width="712" height="120" rx="8" fill="#f4f7f5" stroke="#cfe0d8" stroke-width="1.5"/>
  <text x="88" y="926" font-family="Segoe UI, Arial, sans-serif" font-size="15" font-weight="600" fill="#1b604c">LokDok Vorschau-Scan (Demo-Modus)</text>
  <text x="88" y="958" font-family="Segoe UI, Arial, sans-serif" font-size="14" fill="#4c5b55">Originaldatei lokal im Ablageordner gespeichert · OCR-Text rechts zum Vergleich</text>
</svg>`;
  return utf8ToBase64(svg);
}

function createDemoPhotoSvg(): string {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="960" height="640" viewBox="0 0 960 640">
  <defs>
    <linearGradient id="sky" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0%" stop-color="#87bdd8"/>
      <stop offset="100%" stop-color="#e3f1f7"/>
    </linearGradient>
    <linearGradient id="sea" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0%" stop-color="#2c6f91"/>
      <stop offset="100%" stop-color="#1b4d68"/>
    </linearGradient>
  </defs>
  <rect width="960" height="360" fill="url(#sky)"/>
  <circle cx="760" cy="130" r="48" fill="#ffe699"/>
  <rect y="360" width="960" height="170" fill="url(#sea)"/>
  <path d="M0 500 Q 240 470 480 510 T 960 495 L 960 640 L 0 640 Z" fill="#e6d3a7"/>
  <path d="M220 360 L 290 250 L 360 360 Z" fill="#ffffff" opacity="0.92"/>
  <rect x="287" y="245" width="4" height="120" fill="#5e4b3c"/>
</svg>`;
  return utf8ToBase64(svg);
}

function createMinimalDemoPdfBase64(): string {
  const stream =
    "BT /F1 20 Tf 56 760 Td (Finanzamt Musterstadt - Steuerbescheid 2025) Tj 0 -34 Td /F1 12 Tf (Steuernummer: 112/458/90214 - Bescheid ueber Einkommensteuer) Tj 0 -22 Td (Festgesetzte Einkommensteuer: 4.182,00 EUR) Tj 0 -22 Td (Erstattung: 318,40 EUR auf hinterlegtes Konto) Tj 0 -36 Td (Hinweis: LokDok Demo-PDF zur Pruefung des eingebauten Betrachters.) Tj ET";
  const objects = [
    "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n",
    "2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n",
    "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>\nendobj\n",
    "4 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n",
    `5 0 obj\n<< /Length ${stream.length} >>\nstream\n${stream}\nendstream\nendobj\n`,
  ];
  let pdf = "%PDF-1.4\n";
  const offsets: number[] = [0];
  for (const obj of objects) {
    offsets.push(pdf.length);
    pdf += obj;
  }
  const xrefOffset = pdf.length;
  pdf += `xref\n0 ${objects.length + 1}\n0000000000 65535 f \n`;
  for (let i = 1; i <= objects.length; i++) {
    pdf += `${String(offsets[i]).padStart(10, "0")} 00000 n \n`;
  }
  pdf += `trailer\n<< /Size ${objects.length + 1} /Root 1 0 R >>\nstartxref\n${xrefOffset}\n%%EOF`;
  return utf8ToBase64(pdf);
}

const demoTextMap = new Map<string, string>([
  [
    "Stromrechnung_Stadtwerke_2026.png",
    "Stadtwerke Musterstadt GmbH\nJahresabrechnung Strom 2026\nKundennummer: 408219\nVerbrauch: 2.840 kWh\nGesamtbetrag: 984,20 EUR\nGuthaben: 42,60 EUR – wird bis zum 15.01.2027 auf Ihr Konto überwiesen.",
  ],
  [
    "Mietvertrag_Hauptstrasse_14.txt",
    "Wohnraummietvertrag\nZwischen Vermieter Dr. K. Lindner und Mieter G. Schmalzhaf.\nMietobjekt: Hauptstraße 14, 2. OG links, inkl. Kellerabteil und Stellplatz Nr. 4.\nKaltmiete: 920,00 EUR zzgl. 180,00 EUR Nebenkostenvorauszahlung.\nKündigungsfrist: gesetzlich (3 Monate).",
  ],
  [
    "Garantie_Werkzeugkoffer_Bosch.jpg",
    "Kassenbon Baumarkt Süd\nDatum: 14.11.2026\nArtikel: Bosch Professional Bohrhammer GBH 2-26\nPreis: 189,00 EUR inkl. MwSt.\nHerstellergarantie: 3 Jahre nach Online-Registrierung.",
  ],
  ["Urlaubsfoto_Ostsee.jpg", ""],
  ["Steuerbescheid_2025.pdf", ""],
  [
    "Notizen_Hausratversicherung.md",
    "# Hausratversicherung – Checkliste 2026\n\n- Versicherungssumme auf 65.000 EUR angepasst\n- Fahrradklausel bis 2.500 EUR eingeschlossen\n- Vertragsnummer: HR-88412-DE\n- Ansprechpartnerin: Frau Bergmann, Tel. 030 / 555-0192",
  ],
]);

function withTextStats(
  doc: Omit<DocumentInfo, "text_len" | "text_preview">
): DocumentInfo {
  const full = demoTextMap.get(doc.name) ?? "";
  const trimmed = full.trim();
  return {
    ...doc,
    text_len: trimmed.length,
    text_preview: makeTextPreview(trimmed),
  };
}

let demoAblageDir =
  demoModeParam() === "onboarding" ? "" : "C:\\Users\\Gideon\\Dokumente\\LokDok-Archiv";

let demoDocs: DocumentInfo[] = [
  withTextStats({
    name: "Stromrechnung_Stadtwerke_2026.png",
    size: 1_482_910,
    modified: 1798405200,
    kind: "bild",
    ocr_status: "erledigt",
    tags: "Rechnung, Energie, Steuer 2026",
    summary:
      "Jahresabrechnung der Stadtwerke Musterstadt über 2.840 kWh Stromverbrauch mit einem Guthaben von 42,60 EUR.",
  }),
  withTextStats({
    name: "Mietvertrag_Hauptstrasse_14.txt",
    size: 18_420,
    modified: 1798124400,
    kind: "text",
    ocr_status: "erledigt",
    tags: "Vertrag, Wohnung, Wichtig",
    summary:
      "Wohnraummietvertrag für Hauptstraße 14 inkl. Kellerabteil und Stellplatz bei 920 EUR Kaltmiete.",
  }),
  withTextStats({
    name: "Garantie_Werkzeugkoffer_Bosch.jpg",
    size: 892_140,
    modified: 1794657600,
    kind: "bild",
    ocr_status: "erledigt",
    tags: "Garantie, Quittung, Werkzeug",
    summary:
      "Kaufbeleg über einen Bosch Professional Bohrhammer (189,00 EUR) mit 3 Jahren Herstellergarantie.",
  }),
  withTextStats({
    name: "Urlaubsfoto_Ostsee.jpg",
    size: 2_310_400,
    modified: 1793100000,
    kind: "bild",
    ocr_status: "kein_text",
    tags: "Privat, Foto",
    summary: "",
  }),
  withTextStats({
    name: "Steuerbescheid_2025.pdf",
    size: 412_880,
    modified: 1796901000,
    kind: "pdf",
    ocr_status: "uebersprungen",
    tags: "Finanzamt, Steuer",
    summary: "",
  }),
  withTextStats({
    name: "Notizen_Hausratversicherung.md",
    size: 3_210,
    modified: 1798310000,
    kind: "text",
    ocr_status: "erledigt",
    tags: "Versicherung, Wohnung",
    summary:
      "Aktualisierte Checkliste zur Hausratversicherung (65.000 EUR Summe inkl. Fahrradklausel).",
  }),
];

let demoAiTasks: AiTaskInfo[] = [
  {
    id: 14,
    document_name: "Garantie_Werkzeugkoffer_Bosch.jpg",
    task: "summary",
    status: "fehlgeschlagen",
    retries: 3,
    error:
      "Mistral HTTP 429 (Rate Limit): Zu viele Anfragen in kurzer Zeit – bitte einige Sekunden warten und erneut versuchen.",
    updated_at: 1798490400,
  },
  {
    id: 13,
    document_name: "Garantie_Werkzeugkoffer_Bosch.jpg",
    task: "tags",
    status: "fehlgeschlagen",
    retries: 3,
    error:
      "Mistral HTTP 401 (Nicht autorisiert): API-Schlüssel ungültig oder abgelaufen. Bitte in „Mistral KI“ prüfen.",
    updated_at: 1798490340,
  },
  {
    id: 12,
    document_name: "Notizen_Hausratversicherung.md",
    task: "tags",
    status: "ausstehend",
    retries: 0,
    error: null,
    updated_at: 1798490200,
  },
  {
    id: 11,
    document_name: "Stromrechnung_Stadtwerke_2026.png",
    task: "summary",
    status: "erledigt",
    retries: 0,
    error: null,
    updated_at: 1798489800,
  },
  {
    id: 10,
    document_name: "Stromrechnung_Stadtwerke_2026.png",
    task: "tags",
    status: "erledigt",
    retries: 0,
    error: null,
    updated_at: 1798489780,
  },
];

let demoAi: AiStatus = {
  has_key: true,
  pending: 1,
  done: 8,
  failed: 2,
};

const demoLogs: string[] = [
  "[1798489750] INFO: LokDok v0.4.0 gestartet (windows / x86_64)",
  "[1798489762] INFO: OCR abgeschlossen für Stromrechnung_Stadtwerke_2026.png (194 Zeichen erkannt)",
  "[1798489795] WARN: OCR lieferte keinen lesbaren Text für Urlaubsfoto_Ostsee.jpg -> Status kein_text",
  "[1798490340] ERROR: KI-Aufgabe #13 (tags) für Garantie_Werkzeugkoffer_Bosch.jpg fehlgeschlagen: Mistral HTTP 401 (Nicht autorisiert)",
  "[1798490400] ERROR: KI-Aufgabe #14 (zusammenfassung) für Garantie_Werkzeugkoffer_Bosch.jpg fehlgeschlagen: Mistral HTTP 429 (Rate Limit)",
];

let demoAutoCheckUpdates = true;
let demoAutoInstallOcr = demoModeParam() === "ocr-manual" ? false : true;
let demoOcrAvailable =
  demoModeParam() === "ocr" || demoModeParam() === "ocr-manual" ? false : true;

function buildDemoDiagnoseReport(): DiagnoseReport {
  return {
    timestamp: String(Math.floor(Date.now() / 1000)),
    app_version: "0.4.0",
    os: "windows / x86_64",
    ai_model: "mistral-small-latest",
    checks: [
      {
        name: "Ablageordner schreibbar",
        ok: Boolean(demoAblageDir),
        detail: demoAblageDir || "Kein Ablageordner gewählt.",
      },
      {
        name: "Datenbank",
        ok: true,
        detail: `${demoDocs.length} Dokumente, Datei: AppData\\de.gideon.lokdok\\lokdok.db`,
      },
      {
        name: "Volltextindex konsistent",
        ok: true,
        detail: `${demoDocs.length} Dokumente, ${demoDocs.length} Indexeinträge`,
      },
      {
        name: "Mistral API-Schlüssel",
        ok: demoAi.has_key,
        detail: demoAi.has_key ? "hinterlegt" : "nicht hinterlegt",
      },
      {
        name: "KI-Queue",
        ok: demoAi.failed === 0,
        detail: `${demoAi.pending} ausstehend, ${demoAi.failed} fehlgeschlagen`,
      },
      {
        name: "OCR (Tesseract)",
        ok: demoOcrAvailable,
        detail: demoOcrAvailable
          ? "tesseract 5.5.6 (LokDok-integriert, deu+eng)"
          : "Tesseract OCR noch nicht eingerichtet",
      },
    ],
    ai_queue_tasks: demoAiTasks.map((t) => ({ ...t })),
    recent_logs: [...demoLogs],
  };
}

function formatDemoProtocolText(rep: DiagnoseReport): string {
  const lines: string[] = [
    "=== Gideon's LokDok – Diagnoseprotokoll ===",
    `Zeitstempel: ${rep.timestamp}`,
    `App-Version: v${rep.app_version}`,
    `System:      ${rep.os}`,
    `KI-Modell:   ${rep.ai_model}`,
    "",
    "--- Systemprüfungen ---",
    ...rep.checks.map((c) => `[${c.ok ? "OK" : "FEHLER"}] ${c.name}: ${c.detail}`),
    "",
    "--- KI-Warteschlange (letzte Aufgaben) ---",
    ...(rep.ai_queue_tasks.length
      ? rep.ai_queue_tasks.map(
          (t) =>
            `#${t.id} [${t.status}] ${t.document_name} (${t.task}, Versuche: ${t.retries})${
              t.error ? `\n    Fehler: ${t.error}` : ""
            }`
        )
      : ["(keine Aufgaben)"]),
    "",
    "--- Anwendungsprotokoll (letzte Einträge, bereinigt) ---",
    ...(rep.recent_logs.length ? rep.recent_logs : ["(keine Einträge)"]),
  ];
  return lines.join("\n");
}

export const api = {
  async getAblageDir(): Promise<string> {
    if (isDemoMode()) return demoAblageDir;
    return invoke<string>("get_ablage_dir");
  },

  async setAblageDir(dir: string): Promise<void> {
    if (isDemoMode()) {
      demoAblageDir = dir;
      return;
    }
    await invoke("set_ablage_dir", { dir });
  },

  async chooseAblageDir(): Promise<string | null> {
    if (isDemoMode()) {
      demoAblageDir = "C:\\Users\\Gideon\\Dokumente\\LokDok-Archiv";
      return demoAblageDir;
    }
    const selected = await open({
      directory: true,
      multiple: false,
      title: "Ablageordner für Dokumente wählen",
    });
    return typeof selected === "string" ? selected : null;
  },

  async pickFilesToImport(): Promise<string[]> {
    if (isDemoMode()) {
      return ["C:\\Scans\\Neuer_Beleg_2026.txt"];
    }
    const selected = await open({
      multiple: true,
      title: "Dokumente importieren",
      filters: [
        {
          name: "Unterstützte Dokumente",
          extensions: ["png", "jpg", "jpeg", "tif", "tiff", "bmp", "pdf", "txt", "md"],
        },
      ],
    });
    if (Array.isArray(selected)) return selected;
    if (typeof selected === "string") return [selected];
    return [];
  },

  async importFile(source: string): Promise<DocumentInfo> {
    if (isDemoMode()) {
      const name = source.split(/[\\/]/).pop() || "Import.txt";
      const sampleText = "Neu importiertes Beispieldokument für die Vorschau.";
      demoTextMap.set(name, sampleText);
      const created: DocumentInfo = withTextStats({
        name,
        size: 4_820,
        modified: Math.floor(Date.now() / 1000),
        kind: "text",
        ocr_status: "erledigt",
        tags: "",
        summary: "",
      });
      demoDocs = [created, ...demoDocs.filter((d) => d.name !== name)];
      demoAi = { ...demoAi, pending: demoAi.pending + 2 };
      return created;
    }
    return invoke<DocumentInfo>("import_file", { source });
  },

  async syncAblageDir(): Promise<SyncResult> {
    if (isDemoMode()) {
      return { added: 0, skipped: demoDocs.length, failed: 0 };
    }
    return invoke<SyncResult>("sync_ablage_dir");
  },

  async listDocuments(): Promise<DocumentInfo[]> {
    if (isDemoMode()) return demoAblageDir ? [...demoDocs] : [];
    return invoke<DocumentInfo[]>("list_documents");
  },

  async searchDocuments(query: string): Promise<DocumentInfo[]> {
    if (isDemoMode()) {
      const q = query.trim().toLowerCase();
      if (!q) return [...demoDocs];
      return demoDocs.filter((d) => {
        const text = (demoTextMap.get(d.name) || "").toLowerCase();
        return (
          d.name.toLowerCase().includes(q) ||
          d.tags.toLowerCase().includes(q) ||
          d.summary.toLowerCase().includes(q) ||
          text.includes(q)
        );
      });
    }
    return invoke<DocumentInfo[]>("search_documents", { query });
  },

  async getDocumentText(name: string): Promise<string> {
    if (isDemoMode()) return demoTextMap.get(name) ?? "";
    return invoke<string>("get_document_text", { name });
  },

  async getDocumentPreview(name: string): Promise<DocumentPreview> {
    if (isDemoMode()) {
      const doc = demoDocs.find((d) => d.name === name);
      if (!doc) throw new Error(`Dokument „${name}“ nicht gefunden.`);
      const extracted = demoTextMap.get(name) ?? "";
      const filePath = `${demoAblageDir}\\${name}`;
      if (doc.kind === "text") {
        return {
          name: doc.name,
          kind: "text",
          mime_type: name.endsWith(".md") ? "text/markdown" : "text/plain",
          size: doc.size,
          text_content: extracted,
          data_base64: null,
          too_large: false,
          extracted_text: extracted,
          file_path: filePath,
        };
      }
      if (doc.kind === "pdf") {
        return {
          name: doc.name,
          kind: "pdf",
          mime_type: "application/pdf",
          size: doc.size,
          text_content: null,
          data_base64: createMinimalDemoPdfBase64(),
          too_large: false,
          extracted_text: extracted,
          file_path: filePath,
        };
      }
      if (doc.kind === "bild") {
        const svgBase64 =
          name === "Urlaubsfoto_Ostsee.jpg"
            ? createDemoPhotoSvg()
            : name === "Garantie_Werkzeugkoffer_Bosch.jpg"
            ? createDemoScanSvg(
                "Kassenbon Baumarkt Süd",
                "Beleg-Nr. 2026-1114-0892 · 14.11.2026",
                [
                  "Artikel: Bosch Professional Bohrhammer GBH 2-26",
                  "Menge: 1 Stk.",
                  "Einzelpreis: 189,00 EUR (inkl. 19 % MwSt.)",
                  "Zahlungsart: Girocard kontaktlos",
                  "----------------------------------------------",
                  "Herstellergarantie: 3 Jahre nach Online-Registrierung",
                  "Seriennummer: BSH-88291-DE",
                ],
                "#235c8a"
              )
            : createDemoScanSvg(
                "Stadtwerke Musterstadt GmbH",
                "Jahresabrechnung Strom 2026 · Kundennummer 408219",
                [
                  "Abrechnungszeitraum: 01.01.2026 – 31.12.2026",
                  "Zählernummer: 1EMH001284920",
                  "Stromverbrauch gesamt: 2.840 kWh",
                  "Gesamtbetrag (brutto): 984,20 EUR",
                  "Geleistete Abschläge: 1.026,80 EUR",
                  "----------------------------------------------",
                  "Ihr Guthaben: 42,60 EUR",
                  "Überweisung erfolgt bis zum 15.01.2027 auf Ihr Konto.",
                ],
                "#1b604c"
              );
        return {
          name: doc.name,
          kind: "bild",
          mime_type: "image/svg+xml",
          size: doc.size,
          text_content: null,
          data_base64: svgBase64,
          too_large: false,
          extracted_text: extracted,
          file_path: filePath,
        };
      }
      return {
        name: doc.name,
        kind: doc.kind,
        mime_type: "application/octet-stream",
        size: doc.size,
        text_content: null,
        data_base64: null,
        too_large: false,
        extracted_text: extracted,
        file_path: filePath,
      };
    }
    return invoke<DocumentPreview>("get_document_preview", { name });
  },

  async openDocumentExternal(name: string): Promise<void> {
    if (isDemoMode()) {
      return;
    }
    await invoke("open_document_external", { name });
  },

  async updateDocumentTags(name: string, tags: string): Promise<DocumentInfo> {
    if (isDemoMode()) {
      const cleaned = tags
        .split(",")
        .map((t) => t.trim())
        .filter(Boolean)
        .join(", ");
      const idx = demoDocs.findIndex((d) => d.name === name);
      if (idx === -1) throw new Error("Dokument nicht gefunden.");
      const updated = { ...demoDocs[idx], tags: cleaned };
      demoDocs = demoDocs.map((d, i) => (i === idx ? updated : d));
      return updated;
    }
    return invoke<DocumentInfo>("update_document_tags", { name, tags });
  },

  async removeDocumentFromIndex(name: string): Promise<void> {
    if (isDemoMode()) {
      demoDocs = demoDocs.filter((d) => d.name !== name);
      return;
    }
    await invoke("remove_document_from_index", { name });
  },

  async exportDocumentPdfa(doc: DocumentInfo): Promise<string | null> {
    const base = doc.name.replace(/\.[^.]+$/, "");
    if (isDemoMode()) {
      return `C:\\Users\\Gideon\\Desktop\\${base}-archiv.pdf`;
    }
    const target = await save({
      defaultPath: `${base}-archiv.pdf`,
      title: "PDF/A-Archiv speichern",
      filters: [{ name: "PDF/A Dokument", extensions: ["pdf"] }],
    });
    if (typeof target !== "string") return null;
    await invoke("export_document_pdfa", { name: doc.name, target });
    return target;
  },

  async getAiStatus(): Promise<AiStatus> {
    if (isDemoMode()) return { ...demoAi };
    return invoke<AiStatus>("get_ai_status");
  },

  async getAiQueueTasks(): Promise<AiTaskInfo[]> {
    if (isDemoMode()) return demoAiTasks.map((t) => ({ ...t }));
    return invoke<AiTaskInfo[]>("get_ai_queue_tasks");
  },

  async setMistralApiKey(key: string): Promise<void> {
    if (isDemoMode()) {
      demoAi = { ...demoAi, has_key: key.trim().length > 0 };
      return;
    }
    await invoke("set_mistral_api_key", { key });
  },

  async processAiQueue(): Promise<string> {
    if (isDemoMode()) {
      if (!demoAi.has_key) return "Kein Mistral-API-Schlüssel hinterlegt.";
      const processed = demoAi.pending;
      demoAi = { ...demoAi, pending: 0, done: demoAi.done + processed };
      demoAiTasks = demoAiTasks.map((t) =>
        t.status === "ausstehend" ? { ...t, status: "erledigt", error: null } : t
      );
      return `Queue abgearbeitet: ${processed} erledigt, 0 fehlgeschlagen.`;
    }
    return invoke<string>("process_ai_queue");
  },

  async retryFailedAiTasks(): Promise<number> {
    if (isDemoMode()) {
      const count = demoAi.failed;
      demoAi = { ...demoAi, failed: 0, pending: demoAi.pending + count };
      demoAiTasks = demoAiTasks.map((t) =>
        t.status === "fehlgeschlagen"
          ? { ...t, status: "ausstehend", retries: 0, error: null }
          : t
      );
      return count;
    }
    return invoke<number>("retry_failed_ai_tasks");
  },

  async runDiagnostics(): Promise<DiagnoseReport> {
    if (isDemoMode()) {
      return buildDemoDiagnoseReport();
    }
    return invoke<DiagnoseReport>("run_diagnostics");
  },

  async getDiagnosticsProtocol(): Promise<string> {
    if (isDemoMode()) {
      return formatDemoProtocolText(buildDemoDiagnoseReport());
    }
    return invoke<string>("get_diagnostics_protocol");
  },

  async saveDiagnosticsReport(format: "txt" | "json" = "txt"): Promise<string | null> {
    const isTxt = format === "txt";
    if (isDemoMode()) {
      return isTxt
        ? "C:\\Users\\Gideon\\Desktop\\lokdok-diagnose-protokoll.txt"
        : "C:\\Users\\Gideon\\Desktop\\lokdok-diagnose.json";
    }
    const target = await save({
      defaultPath: isTxt ? "lokdok-diagnose-protokoll.txt" : "lokdok-diagnose.json",
      title: isTxt ? "Diagnoseprotokoll speichern (.txt)" : "Diagnosebericht speichern (.json)",
      filters: isTxt
        ? [
            { name: "Textprotokoll", extensions: ["txt"] },
            { name: "JSON-Bericht", extensions: ["json"] },
          ]
        : [
            { name: "JSON-Bericht", extensions: ["json"] },
            { name: "Textprotokoll", extensions: ["txt"] },
          ],
    });
    if (typeof target !== "string") return null;
    await invoke("save_diagnostics_report", { target });
    return target;
  },

  async getAppVersion(): Promise<string> {
    if (isDemoMode()) return "0.5.0";
    try {
      return await invoke<string>("get_app_version");
    } catch {
      return "0.5.0";
    }
  },

  async getAutoCheckUpdates(): Promise<boolean> {
    if (isDemoMode()) return demoAutoCheckUpdates;
    try {
      return await invoke<boolean>("get_auto_check_updates");
    } catch {
      return true;
    }
  },

  async setAutoCheckUpdates(enabled: boolean): Promise<void> {
    if (isDemoMode()) {
      demoAutoCheckUpdates = enabled;
      return;
    }
    await invoke("set_auto_check_updates", { enabled });
  },

  async getOcrStatus(): Promise<OcrStatus> {
    if (isDemoMode()) {
      return demoOcrAvailable
        ? {
            available: true,
            binary_found: true,
            languages_ready: true,
            version: "tesseract 5.5.6",
            source: "lokdok",
            binary_path: "AppData\\de.gideon.lokdok\\tesseract\\tesseract.exe",
            tessdata_dir: "AppData\\de.gideon.lokdok\\tesseract\\tessdata",
            missing_languages: [],
            auto_install_supported: true,
          }
        : {
            available: false,
            binary_found: false,
            languages_ready: false,
            version: "",
            source: "missing",
            binary_path: "",
            tessdata_dir: "",
            missing_languages: ["deu", "eng"],
            auto_install_supported: true,
          };
    }
    return invoke<OcrStatus>("get_ocr_status");
  },

  async getAutoInstallOcr(): Promise<boolean> {
    if (isDemoMode()) return demoAutoInstallOcr;
    try {
      return await invoke<boolean>("get_auto_install_ocr");
    } catch {
      return true;
    }
  },

  async setAutoInstallOcr(enabled: boolean): Promise<void> {
    if (isDemoMode()) {
      demoAutoInstallOcr = enabled;
      return;
    }
    await invoke("set_auto_install_ocr", { enabled });
  },

  async setupTesseractOcr(
    onDemoProgress?: (p: OcrSetupProgress) => void
  ): Promise<OcrStatus> {
    if (isDemoMode()) {
      const steps: OcrSetupProgress[] = [
        {
          stage: "downloading_tesseract",
          message: "Lade Tesseract OCR für Windows herunter…",
          percent: 32,
        },
        {
          stage: "installing_tesseract",
          message: "Installiere Tesseract OCR lokal in LokDok…",
          percent: 64,
        },
        {
          stage: "downloading_languages",
          message: "Lade Sprachpaket Deutsch (deu) & Englisch (eng) herunter…",
          percent: 88,
        },
        {
          stage: "done",
          message: "Tesseract OCR (Deutsch & Englisch) ist einsatzbereit.",
          percent: 100,
        },
      ];
      for (const step of steps) {
        onDemoProgress?.(step);
        await new Promise((r) => window.setTimeout(r, 140));
      }
      demoOcrAvailable = true;
      return this.getOcrStatus();
    }
    return invoke<OcrStatus>("setup_tesseract_ocr");
  },

  async reprocessFailedOcr(): Promise<number> {
    if (isDemoMode()) return 0;
    return invoke<number>("reprocess_failed_ocr");
  },

  async listenOcrProgress(
    handler: (progress: OcrSetupProgress) => void
  ): Promise<() => void> {
    if (!isTauriRuntime()) {
      return () => {};
    }
    try {
      return await listen<OcrSetupProgress>("ocr-setup-progress", (event) => {
        handler(event.payload);
      });
    } catch {
      return () => {};
    }
  },

  async checkForUpdate(): Promise<UpdateInfo> {
    if (isDemoMode()) {
      const simulateAvailable = demoModeParam() === "update";
      return simulateAvailable
        ? {
            current_version: "0.4.0",
            latest_version: "0.5.0",
            update_available: true,
            release_title: "Gideon's LokDok v0.5.0 – PDF-Textextraktion & Vorschau",
            release_notes:
              "## Neu in v0.5.0\n- Volltextextraktion für digitale PDFs\n- Direkte Bildvorschau im Detail-Inspektor\n- Verbesserte Suchtreffer-Hervorhebung",
            release_url:
              "https://github.com/gschmalzhaf-cell/Gideon-s-LokDok/releases/tag/v0.5.0",
            installer_name: "LokDok_0.5.0_x64-setup.exe",
            installer_url:
              "https://github.com/gschmalzhaf-cell/Gideon-s-LokDok/releases/download/v0.5.0/LokDok_0.5.0_x64-setup.exe",
            installer_size: 5_480_200,
            published_at: "2026-12-28T22:00:00Z",
          }
        : {
            current_version: "0.4.0",
            latest_version: "0.4.0",
            update_available: false,
            release_title: "Gideon's LokDok v0.4.0 – Automatisches Tesseract OCR",
            release_notes: "Du verwendest bereits die neueste Version.",
            release_url:
              "https://github.com/gschmalzhaf-cell/Gideon-s-LokDok/releases/tag/v0.4.0",
            installer_name: "LokDok_0.4.0_x64-setup.exe",
            installer_url:
              "https://github.com/gschmalzhaf-cell/Gideon-s-LokDok/releases/download/v0.4.0/LokDok_0.4.0_x64-setup.exe",
            installer_size: 5_320_000,
            published_at: "2026-12-28T22:00:00Z",
          };
    }
    return invoke<UpdateInfo>("check_for_update");
  },

  async downloadAndInstallUpdate(
    url: string,
    fileName: string,
    onDemoProgress?: (p: UpdateProgress) => void
  ): Promise<string> {
    if (isDemoMode()) {
      const total = 5_480_200;
      for (const pct of [15, 45, 78, 100]) {
        onDemoProgress?.({
          downloaded: Math.round((total * pct) / 100),
          total,
          percent: pct,
        });
        await new Promise((r) => window.setTimeout(r, 120));
      }
      return "Installer wurde gestartet (Demo-Modus).";
    }
    return invoke<string>("download_and_install_update", {
      url,
      fileName,
    });
  },

  async openReleasePage(url: string): Promise<void> {
    if (isDemoMode()) {
      window.open(url, "_blank", "noopener,noreferrer");
      return;
    }
    await invoke("open_release_page", { url });
  },

  async listenUpdateProgress(
    handler: (progress: UpdateProgress) => void
  ): Promise<() => void> {
    if (!isTauriRuntime()) {
      return () => {};
    }
    try {
      return await listen<UpdateProgress>("update-download-progress", (event) => {
        handler(event.payload);
      });
    } catch {
      return () => {};
    }
  },

  async listenDragDrop(handlers: {
    onEnter: () => void;
    onLeave: () => void;
    onDrop: (paths: string[]) => void;
  }): Promise<() => void> {
    if (!isTauriRuntime()) {
      return () => {};
    }
    try {
      const unlisten = await getCurrentWebview().onDragDropEvent((event) => {
        if (event.payload.type === "enter" || event.payload.type === "over") {
          handlers.onEnter();
        } else if (event.payload.type === "drop") {
          handlers.onLeave();
          handlers.onDrop(event.payload.paths);
        } else {
          handlers.onLeave();
        }
      });
      return unlisten;
    } catch {
      return () => {};
    }
  },
};
