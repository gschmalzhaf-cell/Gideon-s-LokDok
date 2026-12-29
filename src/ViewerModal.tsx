import { useEffect, useMemo, useState } from "preact/hooks";
import { formatBytes, formatDateTime, kindLabel, ocrStatusMeta } from "./format";
import {
  AlertCircleIcon,
  CheckIcon,
  ChevronLeftIcon,
  ChevronRightIcon,
  ColumnsIcon,
  CopyIcon,
  DocumentKindIcon,
  DownloadIcon,
  ExternalLinkIcon,
  MaximizeIcon,
  XIcon,
  ZoomInIcon,
  ZoomOutIcon,
} from "./icons";
import type { DocumentInfo, DocumentPreview } from "./types";

const ZOOM_STEPS = [0.25, 0.5, 0.75, 1, 1.25, 1.5, 2, 2.5, 3] as const;

type ViewerModalProps = {
  doc: DocumentInfo;
  index: number;
  total: number;
  preview: DocumentPreview | null;
  loading: boolean;
  error: string;
  busyExport: boolean;
  onClose: () => void;
  onPrev: () => void;
  onNext: () => void;
  onOpenExternal: (name: string) => void;
  onExportPdf: (doc: DocumentInfo) => void;
  onCopyText: (text: string, label?: string) => void;
};

function decodeBase64ToBlobUrl(base64: string, mimeType: string): string | null {
  try {
    const clean = base64.replace(/\s+/g, "");
    const binary = atob(clean);
    const bytes = new Uint8Array(binary.length);
    for (let i = 0; i < binary.length; i++) {
      bytes[i] = binary.charCodeAt(i);
    }
    const blob = new Blob([bytes], { type: mimeType || "application/octet-stream" });
    return URL.createObjectURL(blob);
  } catch {
    return null;
  }
}

export function ViewerModal({
  doc,
  index,
  total,
  preview,
  loading,
  error,
  busyExport,
  onClose,
  onPrev,
  onNext,
  onOpenExternal,
  onExportPdf,
  onCopyText,
}: ViewerModalProps) {
  const [zoom, setZoom] = useState<number | "fit">("fit");
  const [naturalWidth, setNaturalWidth] = useState<number>(0);
  const [imgFailed, setImgFailed] = useState(false);
  const [showOcrPane, setShowOcrPane] = useState<boolean>(doc.kind === "bild");
  const [mobilePane, setMobilePane] = useState<"doc" | "ocr">("doc");
  const [copiedKey, setCopiedKey] = useState<string | null>(null);
  const [blobUrl, setBlobUrl] = useState<string | null>(null);

  const effectiveKind = preview?.kind || doc.kind;
  const isImage = effectiveKind === "bild";
  const isPdf = effectiveKind === "pdf";
  const isText = effectiveKind === "text";
  const canShowOcrToggle = !isText;

  // Reset per-document viewer state when switching documents
  useEffect(() => {
    setZoom("fit");
    setNaturalWidth(0);
    setImgFailed(false);
    setMobilePane("doc");
    setCopiedKey(null);
    setShowOcrPane(doc.kind === "bild");
  }, [doc.name, doc.kind]);

  // Create and cleanly revoke Blob URLs for binary image / PDF previews
  useEffect(() => {
    if (!preview?.data_base64 || preview.too_large) {
      setBlobUrl(null);
      return;
    }
    if (preview.kind !== "bild" && preview.kind !== "pdf") {
      setBlobUrl(null);
      return;
    }
    const url = decodeBase64ToBlobUrl(
      preview.data_base64,
      preview.mime_type || (preview.kind === "pdf" ? "application/pdf" : "image/png")
    );
    setBlobUrl(url);
    return () => {
      if (url) {
        URL.revokeObjectURL(url);
      }
    };
  }, [preview?.data_base64, preview?.mime_type, preview?.kind, preview?.too_large]);

  const handleZoomIn = () => {
    setZoom((prev) => {
      if (prev === "fit") return 1.25;
      const next = ZOOM_STEPS.find((step) => step > prev + 0.01);
      return next ?? ZOOM_STEPS[ZOOM_STEPS.length - 1];
    });
  };

  const handleZoomOut = () => {
    setZoom((prev) => {
      if (prev === "fit") return 0.75;
      for (let i = ZOOM_STEPS.length - 1; i >= 0; i--) {
        if (ZOOM_STEPS[i] < prev - 0.01) {
          return ZOOM_STEPS[i];
        }
      }
      return ZOOM_STEPS[0];
    });
  };

  const handleToggleFit = () => {
    setZoom((prev) => (prev === "fit" ? 1 : "fit"));
  };

  // Keyboard shortcuts inside the viewer
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        onClose();
        return;
      }
      const target = e.target as HTMLElement | null;
      if (
        target &&
        (target.tagName === "INPUT" ||
          target.tagName === "TEXTAREA" ||
          target.isContentEditable)
      ) {
        return;
      }
      if (e.key === "ArrowLeft" && total > 1) {
        e.preventDefault();
        onPrev();
      } else if (e.key === "ArrowRight" && total > 1) {
        e.preventDefault();
        onNext();
      } else if (isImage && (e.key === "+" || e.key === "=")) {
        e.preventDefault();
        handleZoomIn();
      } else if (isImage && e.key === "-") {
        e.preventDefault();
        handleZoomOut();
      } else if (isImage && e.key === "0") {
        e.preventDefault();
        setZoom("fit");
      }
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [onClose, onPrev, onNext, total, isImage]);

  const extractedText = preview?.extracted_text ?? "";
  const textContent = preview?.text_content ?? (isText ? extractedText : "");
  const effectiveTextLen = useMemo(() => {
    const len = extractedText.trim().length;
    if (len > 0) return len;
    return typeof doc.text_len === "number" ? doc.text_len : undefined;
  }, [extractedText, doc.text_len]);

  const ocrMeta = ocrStatusMeta(doc.ocr_status, effectiveTextLen);
  const canExportPdf = doc.ocr_status === "erledigt";

  const triggerCopy = (key: string, text: string, label: string) => {
    if (!text.trim()) return;
    onCopyText(text, label);
    setCopiedKey(key);
    window.setTimeout(() => {
      setCopiedKey((curr) => (curr === key ? null : curr));
    }, 1800);
  };

  const imgStyle = useMemo(() => {
    if (zoom === "fit") return undefined;
    if (naturalWidth > 0) {
      return {
        width: `${Math.round(naturalWidth * zoom)}px`,
        maxWidth: "none",
        height: "auto",
      };
    }
    return {
      width: `${Math.round(zoom * 100)}%`,
      maxWidth: "none",
      height: "auto",
    };
  }, [zoom, naturalWidth]);

  const showSplitOcr = canShowOcrToggle && showOcrPane;

  return (
    <div
      id="viewer-backdrop"
      class="viewer-backdrop"
      role="dialog"
      aria-modal="true"
      aria-label={`Dokumenten-Betrachter: ${doc.name}`}
      onClick={(e) => {
        if (e.target === e.currentTarget) {
          onClose();
        }
      }}
    >
      <div class="viewer-modal">
        {/* Header Toolbar */}
        <header class="viewer-header">
          <div class="viewer-header-left">
            <div class={`doc-icon-badge kind-${doc.kind}`}>
              <DocumentKindIcon kind={doc.kind} size={20} />
            </div>
            <div class="viewer-title-group">
              <h2 class="viewer-title" title={doc.name}>
                {doc.name}
              </h2>
              <div class="viewer-meta">
                <span>{kindLabel(doc.kind)}</span>
                <span class="meta-dot" />
                <span>{formatBytes(preview?.size ?? doc.size)}</span>
                <span class="meta-dot" />
                <span>{formatDateTime(doc.modified)}</span>
                <span class="meta-dot" />
                <span class={`status-pill ${ocrMeta.tone}`} title={ocrMeta.detail || ocrMeta.label}>
                  {ocrMeta.label}
                </span>
              </div>
            </div>
          </div>

          <div class="viewer-controls">
            {/* Prev / Next Navigation */}
            {total > 1 && (
              <div class="viewer-control-group" role="group" aria-label="Dokument wechseln">
                <button
                  id="btn-viewer-prev"
                  type="button"
                  class="icon-btn"
                  onClick={onPrev}
                  title="Vorheriges Dokument (Pfeil links)"
                  aria-label="Vorheriges Dokument"
                >
                  <ChevronLeftIcon size={16} />
                </button>
                <span class="viewer-nav-count">
                  {index + 1} / {total}
                </span>
                <button
                  id="btn-viewer-next"
                  type="button"
                  class="icon-btn"
                  onClick={onNext}
                  title="Nächstes Dokument (Pfeil rechts)"
                  aria-label="Nächstes Dokument"
                >
                  <ChevronRightIcon size={16} />
                </button>
              </div>
            )}

            {/* Image Zoom Controls */}
            {isImage && !imgFailed && !preview?.too_large && blobUrl && (
              <div class="viewer-control-group" role="group" aria-label="Zoom">
                <button
                  id="btn-viewer-zoom-out"
                  type="button"
                  class="icon-btn"
                  onClick={handleZoomOut}
                  disabled={zoom !== "fit" && zoom <= ZOOM_STEPS[0]}
                  title="Verkleinern (-)"
                  aria-label="Verkleinern"
                >
                  <ZoomOutIcon size={15} />
                </button>
                <button
                  id="btn-viewer-zoom-fit"
                  type="button"
                  class="viewer-zoom-label"
                  onClick={handleToggleFit}
                  title={zoom === "fit" ? "Originalgröße (100 %)" : "An Fenster anpassen (0)"}
                >
                  {zoom === "fit" ? "Passend" : `${Math.round(zoom * 100)} %`}
                </button>
                <button
                  id="btn-viewer-zoom-in"
                  type="button"
                  class="icon-btn"
                  onClick={handleZoomIn}
                  disabled={zoom !== "fit" && zoom >= ZOOM_STEPS[ZOOM_STEPS.length - 1]}
                  title="Vergrößern (+)"
                  aria-label="Vergrößern"
                >
                  <ZoomInIcon size={15} />
                </button>
                {zoom !== "fit" && (
                  <button
                    type="button"
                    class="icon-btn"
                    onClick={() => setZoom("fit")}
                    title="An Fenster anpassen (0)"
                    aria-label="An Fenster anpassen"
                  >
                    <MaximizeIcon size={14} />
                  </button>
                )}
              </div>
            )}

            {/* OCR Side-by-Side Toggle */}
            {canShowOcrToggle && (
              <button
                id="btn-viewer-toggle-ocr"
                type="button"
                class={`btn btn-sm ${showOcrPane ? "btn-soft" : ""}`}
                onClick={() => setShowOcrPane((v) => !v)}
                aria-pressed={showOcrPane}
                title="Erkannten OCR-Text neben dem Dokument ein- oder ausblenden"
              >
                <ColumnsIcon size={14} />
                <span>OCR-Text</span>
              </button>
            )}

            {/* PDF/A Export */}
            <button
              id="btn-viewer-pdfa"
              type="button"
              class="btn btn-sm"
              onClick={() => onExportPdf(doc)}
              disabled={busyExport || !canExportPdf}
              title={
                canExportPdf
                  ? "Als PDF/A-1b archivieren"
                  : "PDF/A-Export benötigt erkannten Text (OCR)"
              }
            >
              {busyExport ? <span class="spinner" /> : <DownloadIcon size={14} />}
              <span>PDF/A</span>
            </button>

            {/* Open in OS Default App */}
            <button
              id="btn-viewer-external"
              type="button"
              class="btn btn-sm"
              onClick={() => onOpenExternal(doc.name)}
              title="Datei im Standardprogramm des Systems öffnen"
            >
              <ExternalLinkIcon size={14} />
              <span>Standardprogramm</span>
            </button>

            {/* Close */}
            <button
              id="btn-viewer-close"
              type="button"
              class="icon-btn"
              onClick={onClose}
              title="Schließen (Esc)"
              aria-label="Betrachter schließen"
            >
              <XIcon size={18} />
            </button>
          </div>
        </header>

        {/* Narrow-viewport tab bar when OCR pane is enabled */}
        {showSplitOcr && (
          <div class="viewer-mobile-tabs" role="tablist" aria-label="Betrachter-Ansicht">
            <button
              type="button"
              role="tab"
              aria-selected={mobilePane === "doc"}
              class={`btn btn-sm ${mobilePane === "doc" ? "btn-soft" : ""}`}
              onClick={() => setMobilePane("doc")}
            >
              Dokument
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={mobilePane === "ocr"}
              class={`btn btn-sm ${mobilePane === "ocr" ? "btn-soft" : ""}`}
              onClick={() => setMobilePane("ocr")}
            >
              Erkannter Text (OCR)
            </button>
          </div>
        )}

        {/* Main Content Body */}
        <div class="viewer-body">
          {/* Document Stage */}
          <div
            class={`viewer-stage ${showSplitOcr && mobilePane === "ocr" ? "mobile-hidden" : ""}`}
          >
            {loading ? (
              <div class="viewer-fallback">
                <span class="spinner" />
                <h3>Dokument wird geladen…</h3>
                <p>Lese lokale Datei und erkannten Volltext aus dem Ablageordner.</p>
              </div>
            ) : error ? (
              <div class="viewer-fallback">
                <div class="check-icon error">
                  <AlertCircleIcon size={28} />
                </div>
                <h3>Vorschau konnte nicht geladen werden</h3>
                <p>{error}</p>
                <button
                  type="button"
                  class="btn btn-primary"
                  onClick={() => onOpenExternal(doc.name)}
                >
                  <ExternalLinkIcon size={15} />
                  <span>Im Standardprogramm öffnen</span>
                </button>
              </div>
            ) : !preview ? (
              <div class="viewer-fallback">
                <h3>Keine Vorschau verfügbar</h3>
                <p>Öffne das Dokument direkt in deinem Standardprogramm.</p>
                <button
                  type="button"
                  class="btn btn-primary"
                  onClick={() => onOpenExternal(doc.name)}
                >
                  <ExternalLinkIcon size={15} />
                  <span>Im Standardprogramm öffnen</span>
                </button>
              </div>
            ) : preview.too_large ? (
              <div class="viewer-fallback">
                <div class={`doc-icon-badge kind-${doc.kind}`}>
                  <DocumentKindIcon kind={doc.kind} size={22} />
                </div>
                <h3>Datei ist für die Schnellvorschau zu groß</h3>
                <p>
                  Diese Datei ist {formatBytes(preview.size)} groß. Öffne sie direkt in deinem
                  Standardprogramm – der erkannte OCR-Text bleibt rechts weiterhin lesbar.
                </p>
                <button
                  type="button"
                  class="btn btn-primary"
                  onClick={() => onOpenExternal(doc.name)}
                >
                  <ExternalLinkIcon size={15} />
                  <span>Im Standardprogramm öffnen</span>
                </button>
              </div>
            ) : isImage ? (
              !blobUrl || imgFailed ? (
                <div class="viewer-fallback">
                  <div class={`doc-icon-badge kind-${doc.kind}`}>
                    <DocumentKindIcon kind={doc.kind} size={22} />
                  </div>
                  <h3>Bildformat im integrierten Betrachter nicht darstellbar</h3>
                  <p>
                    Dateien vom Typ <code>{preview.mime_type}</code> (z. B. TIFF) werden vom
                    Browser-Renderer nicht direkt angezeigt. Du kannst die Datei im
                    Standardprogramm öffnen und den erkannten OCR-Text direkt daneben lesen.
                  </p>
                  <button
                    type="button"
                    class="btn btn-primary"
                    onClick={() => onOpenExternal(doc.name)}
                  >
                    <ExternalLinkIcon size={15} />
                    <span>Im Standardprogramm öffnen</span>
                  </button>
                </div>
              ) : (
                <div class="viewer-image-canvas">
                  <img
                    src={blobUrl}
                    alt={doc.name}
                    class={`viewer-img ${zoom === "fit" ? "fit" : ""}`}
                    style={imgStyle}
                    onLoad={(e) => {
                      const target = e.currentTarget;
                      if (target.naturalWidth > 0) {
                        setNaturalWidth(target.naturalWidth);
                      }
                    }}
                    onError={() => setImgFailed(true)}
                  />
                </div>
              )
            ) : isPdf ? (
              blobUrl ? (
                <div class="viewer-pdf-wrap">
                  <div class="viewer-pdf-bar">
                    <span>
                      Eingebettete PDF-Vorschau · {formatBytes(preview.size)}
                    </span>
                    <button
                      type="button"
                      class="btn btn-sm"
                      onClick={() => onOpenExternal(doc.name)}
                    >
                      <ExternalLinkIcon size={13} />
                      <span>In PDF-App öffnen</span>
                    </button>
                  </div>
                  <iframe
                    src={blobUrl}
                    title={`PDF-Vorschau: ${doc.name}`}
                    class="viewer-pdf-frame"
                  />
                </div>
              ) : (
                <div class="viewer-fallback">
                  <div class="doc-icon-badge kind-pdf">
                    <DocumentKindIcon kind="pdf" size={22} />
                  </div>
                  <h3>PDF-Vorschau nicht verfügbar</h3>
                  <p>
                    Die PDF-Datei konnte nicht eingebettet werden. Öffne sie direkt im
                    Standardprogramm.
                  </p>
                  <button
                    type="button"
                    class="btn btn-primary"
                    onClick={() => onOpenExternal(doc.name)}
                  >
                    <ExternalLinkIcon size={15} />
                    <span>Im Standardprogramm öffnen</span>
                  </button>
                </div>
              )
            ) : isText ? (
              <div class="viewer-text-wrap">
                <div class="viewer-text-sheet">
                  <div class="viewer-text-sheet-head">
                    <span>
                      {preview.mime_type} ·{" "}
                      {textContent.length.toLocaleString("de-DE")} Zeichen
                    </span>
                    <button
                      type="button"
                      class="btn btn-sm"
                      onClick={() =>
                        triggerCopy("doc-text", textContent, "Dokumenttext kopiert.")
                      }
                      disabled={!textContent.trim()}
                    >
                      {copiedKey === "doc-text" ? (
                        <CheckIcon size={13} />
                      ) : (
                        <CopyIcon size={13} />
                      )}
                      <span>
                        {copiedKey === "doc-text" ? "Kopiert" : "Text kopieren"}
                      </span>
                    </button>
                  </div>
                  <pre class="viewer-text-content">
                    {textContent || "(Datei ist leer)"}
                  </pre>
                </div>
              </div>
            ) : (
              <div class="viewer-fallback">
                <div class={`doc-icon-badge kind-${doc.kind}`}>
                  <DocumentKindIcon kind={doc.kind} size={22} />
                </div>
                <h3>Keine integrierte Vorschau für diesen Dateityp</h3>
                <p>
                  Dateityp <code>{preview.mime_type}</code> wurde im Index gespeichert,
                  getaggt und im Format-Protokoll (Diagnose) erfasst. Du kannst die Datei
                  jederzeit im Standardprogramm deines Systems öffnen.
                </p>
                <button
                  type="button"
                  class="btn btn-primary"
                  onClick={() => onOpenExternal(doc.name)}
                >
                  <ExternalLinkIcon size={15} />
                  <span>Im Standardprogramm öffnen</span>
                </button>
              </div>
            )}
          </div>

          {/* Side-by-Side OCR Text Pane */}
          {showSplitOcr && (
            <aside
              id="viewer-ocr-pane"
              class={`viewer-ocr-pane ${mobilePane === "doc" ? "mobile-hidden" : ""}`}
              aria-label="Erkannter Text (OCR)"
            >
              <div class="viewer-ocr-head">
                <div class="viewer-ocr-head-left">
                  <span class="viewer-ocr-title">Erkannter Text (OCR)</span>
                  {extractedText.trim() && (
                    <span class="status-pill ok">
                      {extractedText.trim().length.toLocaleString("de-DE")} Zeichen
                    </span>
                  )}
                </div>
                <button
                  id="btn-viewer-copy-ocr"
                  type="button"
                  class="btn btn-sm"
                  onClick={() =>
                    triggerCopy(
                      "ocr-text",
                      extractedText,
                      "Erkannter OCR-Text in die Zwischenablage kopiert."
                    )
                  }
                  disabled={!extractedText.trim()}
                >
                  {copiedKey === "ocr-text" ? (
                    <CheckIcon size={13} />
                  ) : (
                    <CopyIcon size={13} />
                  )}
                  <span>{copiedKey === "ocr-text" ? "Kopiert" : "Kopieren"}</span>
                </button>
              </div>

              <div class="viewer-ocr-body">
                {loading ? (
                  <p class="muted-hint">Erkannter Text wird geladen…</p>
                ) : extractedText.trim() ? (
                  <pre class="viewer-ocr-text">{extractedText}</pre>
                ) : doc.ocr_status === "kein_text" ? (
                  <>
                    {doc.summary && (
                      <div class="summary-box">
                        <div class="inspector-section-title" style={{ marginBottom: "5px" }}>
                          KI-Bildbeschreibung (Vision)
                        </div>
                        {doc.summary}
                      </div>
                    )}
                    <div class="ocr-empty-box">
                      <strong>Kein Text im Dokument erkannt</strong>
                      {doc.kind === "bild"
                        ? "Tesseract OCR hat das Bild analysiert, aber keinen lesbaren Text gefunden (z. B. reines Foto oder Grafik)."
                        : "In diesem Dokument wurde kein direkt eingebetteter Text gefunden."}
                    </div>
                  </>
                ) : doc.ocr_status.startsWith("fehler:") ? (
                  <div class="ocr-error-box">
                    <AlertCircleIcon size={16} />
                    <div>
                      <strong>OCR-Fehler:</strong> {ocrMeta.detail}
                    </div>
                  </div>
                ) : doc.ocr_status === "uebersprungen" ? (
                  <div class="ocr-empty-box">
                    <strong>Kein automatisches OCR</strong>
                    Für dieses Dateiformat wird aktuell keine automatische Texterkennung
                    durchgeführt.
                  </div>
                ) : (
                  <div class="ocr-empty-box">
                    <strong>Kein extrahierter Volltext vorhanden</strong>
                    Für dieses Dokument ist derzeit kein Volltext in der lokalen Datenbank
                    gespeichert.
                  </div>
                )}
              </div>
            </aside>
          )}
        </div>
      </div>
    </div>
  );
}
