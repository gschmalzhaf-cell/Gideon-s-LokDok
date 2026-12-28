import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open, save } from "@tauri-apps/plugin-dialog";
import type {
  AiStatus,
  DiagnoseReport,
  DocumentInfo,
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
  [
    "Steuerbescheid_2025.pdf",
    "",
  ],
  [
    "Notizen_Hausratversicherung.md",
    "# Hausratversicherung – Checkliste 2026\n\n- Versicherungssumme auf 65.000 EUR angepasst\n- Fahrradklausel bis 2.500 EUR eingeschlossen\n- Vertragsnummer: HR-88412-DE\n- Ansprechpartnerin: Frau Bergmann, Tel. 030 / 555-0192",
  ],
]);

let demoAblageDir =
  demoModeParam() === "onboarding" ? "" : "C:\\Users\\Gideon\\Dokumente\\LokDok-Archiv";

let demoDocs: DocumentInfo[] = [
  {
    name: "Stromrechnung_Stadtwerke_2026.png",
    size: 1_482_910,
    modified: 1798405200,
    kind: "bild",
    ocr_status: "erledigt",
    tags: "Rechnung, Energie, Steuer 2026",
    summary:
      "Jahresabrechnung der Stadtwerke Musterstadt über 2.840 kWh Stromverbrauch mit einem Guthaben von 42,60 EUR.",
  },
  {
    name: "Mietvertrag_Hauptstrasse_14.txt",
    size: 18_420,
    modified: 1798124400,
    kind: "text",
    ocr_status: "erledigt",
    tags: "Vertrag, Wohnung, Wichtig",
    summary:
      "Wohnraummietvertrag für Hauptstraße 14 inkl. Kellerabteil und Stellplatz bei 920 EUR Kaltmiete.",
  },
  {
    name: "Garantie_Werkzeugkoffer_Bosch.jpg",
    size: 892_140,
    modified: 1794657600,
    kind: "bild",
    ocr_status: "erledigt",
    tags: "Garantie, Quittung, Werkzeug",
    summary:
      "Kaufbeleg über einen Bosch Professional Bohrhammer (189,00 EUR) mit 3 Jahren Herstellergarantie.",
  },
  {
    name: "Steuerbescheid_2025.pdf",
    size: 412_880,
    modified: 1796901000,
    kind: "pdf",
    ocr_status: "uebersprungen",
    tags: "Finanzamt, Steuer",
    summary: "",
  },
  {
    name: "Notizen_Hausratversicherung.md",
    size: 3_210,
    modified: 1798310000,
    kind: "text",
    ocr_status: "erledigt",
    tags: "Versicherung, Wohnung",
    summary:
      "Aktualisierte Checkliste zur Hausratversicherung (65.000 EUR Summe inkl. Fahrradklausel).",
  },
];

let demoAi: AiStatus = {
  has_key: true,
  pending: 2,
  done: 8,
  failed: 1,
};

let demoAutoCheckUpdates = true;
let demoAutoInstallOcr = demoModeParam() === "ocr-manual" ? false : true;
let demoOcrAvailable =
  demoModeParam() === "ocr" || demoModeParam() === "ocr-manual" ? false : true;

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
      const created: DocumentInfo = {
        name,
        size: 4_820,
        modified: Math.floor(Date.now() / 1000),
        kind: "text",
        ocr_status: "erledigt",
        tags: "",
        summary: "",
      };
      demoDocs = [created, ...demoDocs.filter((d) => d.name !== name)];
      demoTextMap.set(name, "Neu importiertes Beispieldokument für die Vorschau.");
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
      return `Queue abgearbeitet: ${processed} erledigt, 0 fehlgeschlagen.`;
    }
    return invoke<string>("process_ai_queue");
  },

  async retryFailedAiTasks(): Promise<number> {
    if (isDemoMode()) {
      const count = demoAi.failed;
      demoAi = { ...demoAi, failed: 0, pending: demoAi.pending + count };
      return count;
    }
    return invoke<number>("retry_failed_ai_tasks");
  },

  async runDiagnostics(): Promise<DiagnoseReport> {
    if (isDemoMode()) {
      return {
        timestamp: String(Math.floor(Date.now() / 1000)),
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
      };
    }
    return invoke<DiagnoseReport>("run_diagnostics");
  },

  async saveDiagnosticsReport(): Promise<string | null> {
    if (isDemoMode()) {
      return "C:\\Users\\Gideon\\Desktop\\lokdok-diagnose.json";
    }
    const target = await save({
      defaultPath: "lokdok-diagnose.json",
      title: "Diagnosebericht speichern",
      filters: [{ name: "JSON-Bericht", extensions: ["json"] }],
    });
    if (typeof target !== "string") return null;
    await invoke("save_diagnostics_report", { target });
    return target;
  },

  async getAppVersion(): Promise<string> {
    if (isDemoMode()) return "0.4.0";
    try {
      return await invoke<string>("get_app_version");
    } catch {
      return "0.4.0";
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
