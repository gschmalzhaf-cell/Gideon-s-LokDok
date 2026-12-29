export type DocumentInfo = {
  name: string;
  size: number;
  modified: number;
  kind: string;
  ocr_status: string;
  tags: string;
  summary: string;
  text_len: number;
  text_preview: string;
  doc_type: string;
  topic: string;
  sender_company: string;
  recipient: string;
  order_ref: string;
  invoice_ref: string;
  amount_display: string;
  amount_cents: number | null;
  currency: string;
  iban: string;
  doc_date: string;
};

export type DocumentMetadataUpdate = {
  doc_type: string;
  topic: string;
  sender_company: string;
  recipient: string;
  order_ref: string;
  invoice_ref: string;
  amount_display: string;
  amount_cents: number | null;
  currency: string;
  iban: string;
  doc_date: string;
  tags?: string | null;
  summary?: string | null;
};

export type UnsupportedFormatInfo = {
  id: number;
  extension: string;
  sample_file_name: string;
  size: number;
  magic_hex: string;
  guessed_mime: string;
  count: number;
  first_seen_at: number;
  last_seen_at: number;
};

export type StakeholderDocSummary = {
  name: string;
  doc_type: string;
  topic: string;
  doc_date: string;
  amount_display: string;
  order_ref: string;
  invoice_ref: string;
  summary: string;
};

export type StakeholderProfile = {
  id: string;
  name: string;
  roles: string[];
  document_count: number;
  total_amount_cents: number;
  currency: string;
  ibans: string[];
  order_refs: string[];
  invoice_refs: string[];
  doc_types: string[];
  topics: string[];
  summary: string;
  documents: StakeholderDocSummary[];
};

export type DocumentPreview = {
  name: string;
  kind: string;
  mime_type: string;
  size: number;
  text_content: string | null;
  data_base64: string | null;
  too_large: boolean;
  extracted_text: string;
  file_path: string;
};

export type AiStatus = {
  has_key: boolean;
  pending: number;
  done: number;
  failed: number;
};

export type AiTaskInfo = {
  id: number;
  document_name: string;
  task: string;
  status: string;
  retries: number;
  error: string | null;
  updated_at: number;
};

export type CheckEntry = {
  name: string;
  ok: boolean;
  detail: string;
};

export type DiagnoseReport = {
  timestamp: string;
  app_version: string;
  os: string;
  ai_model: string;
  checks: CheckEntry[];
  ai_queue_tasks: AiTaskInfo[];
  recent_logs: string[];
  unsupported_formats: UnsupportedFormatInfo[];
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

export type NavTab =
  | "documents"
  | "stakeholders"
  | "ai"
  | "diagnostics"
  | "settings";
export type KindFilter = "alle" | "bild" | "text" | "pdf" | "sonstiges";
export type SortOption = "name" | "modified_desc" | "size_desc";

export type ToastTone = "success" | "info" | "error";

export type ToastItem = {
  id: number;
  tone: ToastTone;
  message: string;
};
