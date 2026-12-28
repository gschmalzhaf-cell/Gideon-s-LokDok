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

export type NavTab = "documents" | "ai" | "diagnostics";
export type KindFilter = "alle" | "bild" | "text" | "pdf";
export type SortOption = "name" | "modified_desc" | "size_desc";

export type ToastTone = "success" | "info" | "error";

export type ToastItem = {
  id: number;
  tone: ToastTone;
  message: string;
};
