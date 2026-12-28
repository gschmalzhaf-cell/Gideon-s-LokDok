export type DocumentInfo = {
  name: string;
  size: number;
  modified: number;
  kind: string;
  ocr_status: string;
  tags: string;
  summary: string;
};

export type AiStatus = {
  has_key: boolean;
  pending: number;
  done: number;
  failed: number;
};

export type CheckEntry = {
  name: string;
  ok: boolean;
  detail: string;
};

export type DiagnoseReport = {
  timestamp: string;
  checks: CheckEntry[];
};

export type SyncResult = {
  added: number;
  skipped: number;
  failed: number;
};

export type UpdateInfo = {
  current_version: string;
  latest_version: string;
  update_available: boolean;
  release_title: string;
  release_notes: string;
  release_url: string;
  installer_name: string | null;
  installer_url: string | null;
  installer_size: number | null;
  published_at: string | null;
};

export type UpdateProgress = {
  downloaded: number;
  total: number | null;
  percent: number | null;
};

export type OcrStatus = {
  available: boolean;
  binary_found: boolean;
  languages_ready: boolean;
  version: string;
  source: string;
  binary_path: string;
  tessdata_dir: string;
  missing_languages: string[];
  auto_install_supported: boolean;
};

export type OcrSetupProgress = {
  stage: string;
  message: string;
  percent: number | null;
};

export type NavTab = "documents" | "ai" | "diagnostics" | "settings";
export type KindFilter = "alle" | "bild" | "text" | "pdf";
export type SortOption = "name" | "modified_desc" | "size_desc";

export type ToastTone = "success" | "info" | "error";

export type ToastItem = {
  id: number;
  tone: ToastTone;
  message: string;
};
