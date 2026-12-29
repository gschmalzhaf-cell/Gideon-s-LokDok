import { useCallback, useEffect, useMemo, useRef, useState } from "preact/hooks";
import { api, isDemoMode } from "./api";
import {
  aiTaskLabel,
  aiTaskStatusMeta,
  diagnosticHint,
  folderBasename,
  formatBytes,
  formatDateTime,
  formatIsoDate,
  formatReportTimestamp,
  formatShortDate,
  kindLabel,
  logLineLevel,
  ocrStatusMeta,
  parseTags,
} from "./format";
import {
  ActivityIcon,
  AlertCircleIcon,
  ArrowUpCircleIcon,
  CheckCircleIcon,
  CheckIcon,
  ChevronDownIcon,
  ClockIcon,
  CopyIcon,
  DocumentKindIcon,
  DownloadIcon,
  ExternalLinkIcon,
  EyeIcon,
  EyeOffIcon,
  FolderIcon,
  KeyIcon,
  LogoIcon,
  PlusIcon,
  RefreshIcon,
  SearchIcon,
  SettingsIcon,
  ShieldIcon,
  SparklesIcon,
  TagIcon,
  TerminalIcon,
  TrashIcon,
  UploadIcon,
  XIcon,
} from "./icons";
import type {
  AiStatus,
  AiTaskInfo,
  DiagnoseReport,
  DocumentInfo,
  DocumentPreview,
  KindFilter,
  NavTab,
  OcrSetupProgress,
  OcrStatus,
  SortOption,
  ToastItem,
  ToastTone,
  UpdateInfo,
  UpdateProgress,
} from "./types";
import { ViewerModal } from "./ViewerModal";

export function App() {
  const [appVersion, setAppVersion] = useState("0.5.0");
  const [activeTab, setActiveTab] = useState<NavTab>("documents");
  const [ablageDir, setAblageDir] = useState("");
  const [documents, setDocuments] = useState<DocumentInfo[]>([]);
  const [searchResults, setSearchResults] = useState<DocumentInfo[] | null>(null);
  const [query, setQuery] = useState("");
  const [kindFilter, setKindFilter] = useState<KindFilter>("alle");
  const [tagFilter, setTagFilter] = useState<string | null>(null);
  const [sortBy, setSortBy] = useState<SortOption>("name");

  const [selectedName, setSelectedName] = useState<string | null>(null);
  const [docText, setDocText] = useState<string>("");
  const [docTextError, setDocTextError] = useState<string>("");
  const [loadingText, setLoadingText] = useState(false);
  const [newTagInput, setNewTagInput] = useState("");
  const [confirmRemove, setConfirmRemove] = useState(false);

  const [viewerDocName, setViewerDocName] = useState<string | null>(null);
  const [viewerPreview, setViewerPreview] = useState<DocumentPreview | null>(null);
  const [viewerLoading, setViewerLoading] = useState(false);
  const [viewerError, setViewerError] = useState("");

  const [apiKey, setApiKey] = useState("");
  const [showApiKey, setShowApiKey] = useState(false);
  const [aiStatus, setAiStatus] = useState<AiStatus>({
    has_key: false,
    pending: 0,
    done: 0,
    failed: 0,
  });
  const [aiTasks, setAiTasks] = useState<AiTaskInfo[]>([]);
  const [aiTasksError, setAiTasksError] = useState("");
  const [aiMessage, setAiMessage] = useState("");

  const [report, setReport] = useState<DiagnoseReport | null>(null);
  const [protocolCopied, setProtocolCopied] = useState(false);
  const [logsExpanded, setLogsExpanded] = useState(true);
  const [autoCheckUpdates, setAutoCheckUpdates] = useState(true);
  const [updateInfo, setUpdateInfo] = useState<UpdateInfo | null>(null);
  const [updateError, setUpdateError] = useState("");
  const [updateCheckedAt, setUpdateCheckedAt] = useState<number | null>(null);
  const [updateProgress, setUpdateProgress] = useState<UpdateProgress | null>(null);
  const [updateBannerDismissed, setUpdateBannerDismissed] = useState(false);

  const [ocrStatus, setOcrStatus] = useState<OcrStatus | null>(null);
  const [autoInstallOcr, setAutoInstallOcr] = useState(true);
  const [ocrInstalling, setOcrInstalling] = useState(false);
  const [ocrProgress, setOcrProgress] = useState<OcrSetupProgress | null>(null);
  const [ocrError, setOcrError] = useState("");

  const [busyAction, setBusyAction] = useState<string | null>(null);
  const [isDragging, setIsDragging] = useState(false);
  const [toasts, setToasts] = useState<ToastItem[]>([]);

  const searchInputRef = useRef<HTMLInputElement>(null);
  const toastIdRef = useRef(1);
  const ocrSetupRunningRef = useRef(false);

  const pushToast = useCallback((tone: ToastTone, message: string) => {
    const id = toastIdRef.current++;
    setToasts((prev) => [...prev.slice(-3), { id, tone, message }]);
    window.setTimeout(() => {
      setToasts((prev) => prev.filter((t) => t.id !== id));
    }, tone === "error" ? 6500 : 4000);
  }, []);

  const dismissToast = useCallback((id: number) => {
    setToasts((prev) => prev.filter((t) => t.id !== id));
  }, []);

  const refreshAiTasks = useCallback(async () => {
    try {
      const tasks = await api.getAiQueueTasks();
      setAiTasks(tasks);
      setAiTasksError("");
    } catch (e) {
      setAiTasksError(String(e));
    }
  }, []);

  const refreshAiStatus = useCallback(async () => {
    try {
      setAiStatus(await api.getAiStatus());
    } catch {
      // Optional status polling does not block the workspace.
    }
    await refreshAiTasks();
  }, [refreshAiTasks]);

  const refreshAll = useCallback(async () => {
    try {
      const dir = await api.getAblageDir();
      setAblageDir(dir);
      const docs = dir ? await api.listDocuments() : [];
      setDocuments(docs);
      setSearchResults(null);
    } catch (e) {
      pushToast("error", `Daten konnten nicht geladen werden: ${String(e)}`);
    }
    await refreshAiStatus();
  }, [pushToast, refreshAiStatus]);

  useEffect(() => {
    void refreshAll();
  }, [refreshAll]);

  const refreshOcrStatus = useCallback(async () => {
    try {
      const status = await api.getOcrStatus();
      setOcrStatus(status);
      return status;
    } catch {
      return null;
    }
  }, []);

  const setupOcr = useCallback(
    async (silentOnFailure = false) => {
      if (ocrSetupRunningRef.current) return;
      ocrSetupRunningRef.current = true;
      setOcrInstalling(true);
      setOcrError("");
      setOcrProgress({
        stage: "checking",
        message: "Bereite Tesseract OCR (Deutsch & Englisch) vor…",
        percent: 5,
      });
      try {
        const status = await api.setupTesseractOcr((p) => setOcrProgress(p));
        setOcrStatus(status);
        setOcrError("");
        let reprocessed = 0;
        try {
          reprocessed = await api.reprocessFailedOcr();
        } catch {
          // Optional post-install reprocess
        }
        await refreshAll();
        try {
          setReport(await api.runDiagnostics());
        } catch {
          // Optional diagnostics refresh
        }
        pushToast(
          "success",
          reprocessed > 0
            ? `Tesseract OCR (deu + eng) eingerichtet und ${reprocessed} Bild(er) nachträglich ausgelesen.`
            : "Tesseract OCR (Deutsch & Englisch) ist jetzt einsatzbereit."
        );
      } catch (e) {
        const msg = String(e);
        setOcrError(msg);
        if (!silentOnFailure) {
          pushToast("error", msg);
        }
      } finally {
        ocrSetupRunningRef.current = false;
        setOcrInstalling(false);
        setOcrProgress(null);
      }
    },
    [pushToast, refreshAll]
  );

  const checkForUpdates = useCallback(
    async (silent = false) => {
      if (!silent) {
        setBusyAction("update-check");
      }
      try {
        const info = await api.checkForUpdate();
        setUpdateInfo(info);
        setUpdateError("");
        setUpdateCheckedAt(Math.floor(Date.now() / 1000));
        if (!silent) {
          if (info.update_available) {
            pushToast("info", `Neue Version v${info.latest_version} verfügbar.`);
          } else {
            pushToast("success", `Gideon's LokDok v${info.current_version} ist aktuell.`);
          }
        }
      } catch (e) {
        const message = String(e);
        if (!silent) {
          setUpdateError(message);
          pushToast("error", message);
        }
      } finally {
        if (!silent) {
          setBusyAction(null);
        }
      }
    },
    [pushToast]
  );

  // Load app version, preferences, check OCR (auto-install if missing & enabled), and check updates
  useEffect(() => {
    let active = true;
    void (async () => {
      const [ver, autoUpdate, autoOcr, ocr] = await Promise.all([
        api.getAppVersion(),
        api.getAutoCheckUpdates(),
        api.getAutoInstallOcr(),
        api.getOcrStatus().catch(() => null),
      ]);
      if (!active) return;
      setAppVersion(ver);
      setAutoCheckUpdates(autoUpdate);
      setAutoInstallOcr(autoOcr);
      if (ocr) {
        setOcrStatus(ocr);
        if (!ocr.available && autoOcr && ocr.auto_install_supported) {
          void setupOcr(true);
        }
      }
      if (autoUpdate) {
        void checkForUpdates(true);
      }
    })();
    return () => {
      active = false;
    };
  }, [checkForUpdates, setupOcr]);

  // Listen for streaming update installer download progress
  useEffect(() => {
    let cleanup: (() => void) | null = null;
    void api
      .listenUpdateProgress((progress) => {
        setUpdateProgress(progress);
      })
      .then((unlisten) => {
        cleanup = unlisten;
      });
    return () => {
      cleanup?.();
    };
  }, []);

  // Listen for OCR auto-setup progress events
  useEffect(() => {
    let cleanup: (() => void) | null = null;
    void api
      .listenOcrProgress((progress) => {
        setOcrProgress(progress);
      })
      .then((unlisten) => {
        cleanup = unlisten;
      });
    return () => {
      cleanup?.();
    };
  }, []);

  // Live debounced full-text search
  useEffect(() => {
    const trimmed = query.trim();
    if (!trimmed || !ablageDir) {
      setSearchResults(null);
      return;
    }
    const timer = window.setTimeout(() => {
      void (async () => {
        try {
          const found = await api.searchDocuments(trimmed);
          setSearchResults(found);
        } catch (e) {
          pushToast("error", `Suche fehlgeschlagen: ${String(e)}`);
        }
      })();
    }, 220);
    return () => window.clearTimeout(timer);
  }, [query, ablageDir, pushToast]);

  // Global keyboard shortcuts: Ctrl+K / Cmd+K focuses search, Escape closes inspector
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setViewerDocName(null);
        setActiveTab("documents");
        window.setTimeout(() => searchInputRef.current?.focus(), 0);
      } else if (e.key === "Escape") {
        if (viewerDocName) {
          return;
        }
        if (confirmRemove) {
          setConfirmRemove(false);
        } else if (selectedName) {
          setSelectedName(null);
        }
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [confirmRemove, selectedName, viewerDocName]);

  // Auto-run diagnostics when entering the Diagnose tab the first time
  const runDiagnostics = useCallback(async () => {
    setBusyAction("diagnostics");
    try {
      const res = await api.runDiagnostics();
      setReport(res);
    } catch (e) {
      pushToast("error", `Diagnose fehlgeschlagen: ${String(e)}`);
    } finally {
      setBusyAction(null);
    }
  }, [pushToast]);

  useEffect(() => {
    if (activeTab === "diagnostics" && !report) {
      void runDiagnostics();
    }
  }, [activeTab, report, runDiagnostics]);

  useEffect(() => {
    if (activeTab === "ai") {
      void refreshAiStatus();
    }
  }, [activeTab, refreshAiStatus]);

  // Import helper supporting multiple paths (picker or drag & drop)
  const importPaths = useCallback(
    async (paths: string[]) => {
      if (!paths.length) return;
      if (!ablageDir) {
        pushToast("info", "Bitte wähle zuerst einen Ablageordner aus.");
        return;
      }
      setBusyAction("import");
      let imported = 0;
      const errors: string[] = [];
      let lastImported: string | null = null;
      try {
        for (const source of paths) {
          try {
            const info = await api.importFile(source);
            imported++;
            lastImported = info.name;
          } catch (e) {
            errors.push(String(e));
          }
        }
        await refreshAll();
        if (lastImported) {
          setSelectedName(lastImported);
          setActiveTab("documents");
        }
        if (imported > 0 && errors.length === 0) {
          pushToast(
            "success",
            imported === 1
              ? `Dokument „${lastImported}“ importiert und indexiert.`
              : `${imported} Dokumente importiert und indexiert.`
          );
        } else if (imported > 0 && errors.length > 0) {
          pushToast(
            "info",
            `${imported} importiert, ${errors.length} übersprungen: ${errors[0]}`
          );
        } else if (errors.length > 0) {
          pushToast("error", errors[0]);
        }
      } finally {
        setBusyAction(null);
      }
    },
    [ablageDir, pushToast, refreshAll]
  );

  // Tauri native window Drag & Drop listener
  useEffect(() => {
    let cleanup: (() => void) | null = null;
    void api
      .listenDragDrop({
        onEnter: () => setIsDragging(true),
        onLeave: () => setIsDragging(false),
        onDrop: (paths) => {
          setIsDragging(false);
          void importPaths(paths);
        },
      })
      .then((unlisten) => {
        cleanup = unlisten;
      });
    return () => {
      cleanup?.();
    };
  }, [importPaths]);

  const activeList = searchResults ?? documents;

  const selectedDoc = useMemo(
    () =>
      activeList.find((d) => d.name === selectedName) ??
      documents.find((d) => d.name === selectedName) ??
      null,
    [activeList, documents, selectedName]
  );

  const loadDocumentText = useCallback(async (name: string) => {
    setLoadingText(true);
    setDocTextError("");
    try {
      const text = await api.getDocumentText(name);
      setDocText(text);
    } catch (e) {
      setDocText("");
      setDocTextError(String(e));
    } finally {
      setLoadingText(false);
    }
  }, []);

  // Load extracted OCR text whenever selection changes (never silently swallow errors)
  useEffect(() => {
    setConfirmRemove(false);
    setNewTagInput("");
    if (!selectedDoc) {
      setDocText("");
      setDocTextError("");
      return;
    }
    let cancelled = false;
    setLoadingText(true);
    setDocTextError("");
    void api
      .getDocumentText(selectedDoc.name)
      .then((text) => {
        if (!cancelled) {
          setDocText(text);
          setDocTextError("");
        }
      })
      .catch((e) => {
        if (!cancelled) {
          setDocText("");
          setDocTextError(String(e));
        }
      })
      .finally(() => {
        if (!cancelled) setLoadingText(false);
      });
    return () => {
      cancelled = true;
    };
  }, [selectedDoc?.name]);

  // Load full document preview whenever ViewerModal opens or navigates
  useEffect(() => {
    if (!viewerDocName) {
      setViewerPreview(null);
      setViewerError("");
      setViewerLoading(false);
      return;
    }
    let cancelled = false;
    setViewerPreview(null);
    setViewerLoading(true);
    setViewerError("");
    void api
      .getDocumentPreview(viewerDocName)
      .then((preview) => {
        if (!cancelled) {
          setViewerPreview(preview);
          setViewerError("");
        }
      })
      .catch((e) => {
        if (!cancelled) {
          setViewerPreview(null);
          setViewerError(String(e));
        }
      })
      .finally(() => {
        if (!cancelled) setViewerLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [viewerDocName]);

  // All tags with counts across library (for sidebar tag navigation)
  const tagStats = useMemo(() => {
    const counts = new Map<string, { label: string; count: number }>();
    for (const doc of documents) {
      for (const tag of parseTags(doc.tags)) {
        const key = tag.toLowerCase();
        const prev = counts.get(key);
        if (prev) {
          prev.count += 1;
        } else {
          counts.set(key, { label: tag, count: 1 });
        }
      }
    }
    return [...counts.values()].sort((a, b) =>
      b.count !== a.count ? b.count - a.count : a.label.localeCompare(b.label, "de")
    );
  }, [documents]);

  // Kind counts for filter tabs
  const kindCounts = useMemo(() => {
    const counts = { alle: activeList.length, bild: 0, text: 0, pdf: 0 };
    for (const doc of activeList) {
      if (doc.kind === "bild") counts.bild++;
      else if (doc.kind === "text") counts.text++;
      else if (doc.kind === "pdf") counts.pdf++;
    }
    return counts;
  }, [activeList]);

  // Filtered and sorted documents
  const visibleDocuments = useMemo(() => {
    let list = activeList;
    if (kindFilter !== "alle") {
      list = list.filter((d) => d.kind === kindFilter);
    }
    if (tagFilter) {
      const target = tagFilter.toLowerCase();
      list = list.filter((d) =>
        parseTags(d.tags).some((t) => t.toLowerCase() === target)
      );
    }
    const sorted = [...list];
    if (sortBy === "modified_desc") {
      sorted.sort((a, b) => b.modified - a.modified);
    } else if (sortBy === "size_desc") {
      sorted.sort((a, b) => b.size - a.size);
    } else {
      sorted.sort((a, b) => a.name.localeCompare(b.name, "de", { numeric: true }));
    }
    return sorted;
  }, [activeList, kindFilter, tagFilter, sortBy]);

  // Actions
  const handleChooseAblage = async () => {
    setBusyAction("folder");
    try {
      const selected = await api.chooseAblageDir();
      if (selected) {
        await api.setAblageDir(selected);
        const sync = await api.syncAblageDir();
        await refreshAll();
        if (sync.added > 0) {
          pushToast(
            "success",
            `Ablageordner gesetzt – ${sync.added} vorhandene Datei(en) eingelesen.`
          );
        } else {
          pushToast("success", `Ablageordner gespeichert: ${folderBasename(selected)}`);
        }
      }
    } catch (e) {
      pushToast("error", String(e));
    } finally {
      setBusyAction(null);
    }
  };

  const handleSyncFolder = async () => {
    if (!ablageDir) return;
    setBusyAction("sync");
    try {
      const res = await api.syncAblageDir();
      await refreshAll();
      if (res.added > 0) {
        pushToast(
          "success",
          `${res.added} neue Datei(en) im Ablageordner gefunden und indexiert.`
        );
      } else {
        pushToast("info", "Ablageordner ist auf dem neuesten Stand.");
      }
    } catch (e) {
      pushToast("error", `Synchronisierung fehlgeschlagen: ${String(e)}`);
    } finally {
      setBusyAction(null);
    }
  };

  const handlePickImport = async () => {
    if (!ablageDir) {
      pushToast("info", "Bitte wähle zuerst einen Ablageordner aus.");
      return;
    }
    try {
      const paths = await api.pickFilesToImport();
      await importPaths(paths);
    } catch (e) {
      pushToast("error", String(e));
    }
  };

  const handleSearchSubmit = async (e: Event) => {
    e.preventDefault();
    const trimmed = query.trim();
    if (!trimmed || !ablageDir) {
      setSearchResults(null);
      return;
    }
    setBusyAction("search");
    try {
      setSearchResults(await api.searchDocuments(trimmed));
    } catch (err) {
      pushToast("error", String(err));
    } finally {
      setBusyAction(null);
    }
  };

  const handleResetFilters = () => {
    setQuery("");
    setSearchResults(null);
    setKindFilter("alle");
    setTagFilter(null);
  };

  const handleExportPdf = async (doc: DocumentInfo) => {
    setBusyAction(`pdf:${doc.name}`);
    try {
      const target = await api.exportDocumentPdfa(doc);
      if (target) {
        pushToast("success", `PDF/A-Archiv gespeichert: ${folderBasename(target)}`);
      }
    } catch (e) {
      pushToast("error", String(e));
    } finally {
      setBusyAction(null);
    }
  };

  const copyToClipboard = useCallback(async (text: string): Promise<boolean> => {
    try {
      if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
        await navigator.clipboard.writeText(text);
        return true;
      }
    } catch {
      // Fallback below
    }
    try {
      const ta = document.createElement("textarea");
      ta.value = text;
      ta.setAttribute("readonly", "");
      ta.style.position = "fixed";
      ta.style.opacity = "0";
      document.body.appendChild(ta);
      ta.select();
      const ok = document.execCommand("copy");
      document.body.removeChild(ta);
      return ok;
    } catch {
      return false;
    }
  }, []);

  const handleCopyPlainText = useCallback(
    async (text: string, successLabel = "Text in die Zwischenablage kopiert.") => {
      if (!text.trim()) return;
      const ok = await copyToClipboard(text);
      if (ok) {
        pushToast("success", successLabel);
      } else {
        pushToast("error", "Text konnte nicht in die Zwischenablage kopiert werden.");
      }
    },
    [copyToClipboard, pushToast]
  );

  const handleCopyText = () => {
    void handleCopyPlainText(
      docText,
      "Erkannter Volltext in die Zwischenablage kopiert."
    );
  };

  const handleOpenViewer = (name: string) => {
    setSelectedName(name);
    setViewerDocName(name);
  };

  const handleOpenExternal = async (name: string) => {
    if (isDemoMode()) {
      pushToast(
        "info",
        `Im Demo-Modus wird „${name}“ nur simuliert – in der Desktop-App öffnet das Standardprogramm.`
      );
      return;
    }
    try {
      await api.openDocumentExternal(name);
    } catch (e) {
      pushToast("error", `Datei konnte nicht geöffnet werden: ${String(e)}`);
    }
  };

  const viewerDoc = useMemo(
    () =>
      viewerDocName
        ? visibleDocuments.find((d) => d.name === viewerDocName) ??
          documents.find((d) => d.name === viewerDocName) ??
          null
        : null,
    [visibleDocuments, documents, viewerDocName]
  );

  const viewerIndex = useMemo(() => {
    if (!viewerDocName) return -1;
    return visibleDocuments.findIndex((d) => d.name === viewerDocName);
  }, [visibleDocuments, viewerDocName]);

  const handleViewerPrev = useCallback(() => {
    if (visibleDocuments.length <= 1) return;
    const curr = viewerIndex >= 0 ? viewerIndex : 0;
    const nextIdx = (curr - 1 + visibleDocuments.length) % visibleDocuments.length;
    const nextDoc = visibleDocuments[nextIdx];
    if (nextDoc) {
      setViewerDocName(nextDoc.name);
      setSelectedName(nextDoc.name);
    }
  }, [visibleDocuments, viewerIndex]);

  const handleViewerNext = useCallback(() => {
    if (visibleDocuments.length <= 1) return;
    const curr = viewerIndex >= 0 ? viewerIndex : 0;
    const nextIdx = (curr + 1) % visibleDocuments.length;
    const nextDoc = visibleDocuments[nextIdx];
    if (nextDoc) {
      setViewerDocName(nextDoc.name);
      setSelectedName(nextDoc.name);
    }
  }, [visibleDocuments, viewerIndex]);

  const handleSaveTags = async (doc: DocumentInfo, nextTags: string[]) => {
    setBusyAction("tags");
    try {
      const updated = await api.updateDocumentTags(doc.name, nextTags.join(", "));
      setDocuments((prev) => prev.map((d) => (d.name === updated.name ? updated : d)));
      setSearchResults((prev) =>
        prev ? prev.map((d) => (d.name === updated.name ? updated : d)) : null
      );
      pushToast("success", "Tags gespeichert.");
    } catch (e) {
      pushToast("error", `Tags konnten nicht gespeichert werden: ${String(e)}`);
    } finally {
      setBusyAction(null);
    }
  };

  const handleAddTag = async (e: Event) => {
    e.preventDefault();
    if (!selectedDoc) return;
    const candidate = newTagInput.trim();
    if (!candidate) return;
    const current = parseTags(selectedDoc.tags);
    if (current.some((t) => t.toLowerCase() === candidate.toLowerCase())) {
      setNewTagInput("");
      return;
    }
    setNewTagInput("");
    await handleSaveTags(selectedDoc, [...current, candidate]);
  };

  const handleRemoveTag = async (tagToRemove: string) => {
    if (!selectedDoc) return;
    const next = parseTags(selectedDoc.tags).filter(
      (t) => t.toLowerCase() !== tagToRemove.toLowerCase()
    );
    await handleSaveTags(selectedDoc, next);
  };

  const handleRemoveFromIndex = async () => {
    if (!selectedDoc) return;
    setBusyAction("remove");
    try {
      const removedName = selectedDoc.name;
      await api.removeDocumentFromIndex(removedName);
      if (viewerDocName === removedName) {
        setViewerDocName(null);
      }
      setSelectedName(null);
      setConfirmRemove(false);
      await refreshAll();
      pushToast(
        "info",
        `„${removedName}“ aus dem Index entfernt (Originaldatei bleibt erhalten).`
      );
    } catch (e) {
      pushToast("error", String(e));
    } finally {
      setBusyAction(null);
    }
  };

  const handleSaveApiKey = async (e: Event) => {
    e.preventDefault();
    if (!apiKey.trim()) return;
    setBusyAction("apikey");
    try {
      await api.setMistralApiKey(apiKey);
      setApiKey("");
      setShowApiKey(false);
      setAiMessage("Mistral API-Schlüssel wurde lokal gespeichert.");
      pushToast("success", "Mistral API-Schlüssel lokal gespeichert.");
      await refreshAiStatus();
    } catch (e) {
      pushToast("error", String(e));
    } finally {
      setBusyAction(null);
    }
  };

  const handleClearApiKey = async () => {
    setBusyAction("apikey");
    try {
      await api.setMistralApiKey("");
      setAiMessage("API-Schlüssel entfernt.");
      pushToast("info", "Mistral API-Schlüssel wurde entfernt.");
      await refreshAiStatus();
    } catch (e) {
      pushToast("error", String(e));
    } finally {
      setBusyAction(null);
    }
  };

  const handleProcessQueue = async () => {
    setBusyAction("queue");
    try {
      const message = await api.processAiQueue();
      setAiMessage(message);
      await refreshAll();
      const hasFail = /fehlgeschlagen/i.test(message) && !/0 fehlgeschlagen/i.test(message);
      pushToast(hasFail ? "error" : "success", message);
    } catch (e) {
      pushToast("error", String(e));
    } finally {
      setBusyAction(null);
    }
  };

  const handleRetryFailed = async () => {
    setBusyAction("retry");
    try {
      const count = await api.retryFailedAiTasks();
      await refreshAiStatus();
      setAiMessage(
        count > 0
          ? `${count} fehlgeschlagene Aufgabe(n) wieder in die Warteschlange eingereiht.`
          : "Keine fehlgeschlagenen Aufgaben vorhanden."
      );
      pushToast("info", `${count} Aufgabe(n) erneut eingereiht.`);
    } catch (e) {
      pushToast("error", String(e));
    } finally {
      setBusyAction(null);
    }
  };

  const handleCopyProtocol = async () => {
    setBusyAction("copy-protocol");
    try {
      const text = await api.getDiagnosticsProtocol();
      const ok = await copyToClipboard(text);
      if (ok) {
        setProtocolCopied(true);
        window.setTimeout(() => setProtocolCopied(false), 2200);
        pushToast(
          "success",
          "Diagnoseprotokoll (ohne API-Schlüssel) in die Zwischenablage kopiert."
        );
      } else {
        pushToast("error", "Protokoll konnte nicht in die Zwischenablage kopiert werden.");
      }
    } catch (e) {
      pushToast("error", `Protokoll konnte nicht erstellt werden: ${String(e)}`);
    } finally {
      setBusyAction(null);
    }
  };

  const handleSaveReport = async (format: "txt" | "json") => {
    setBusyAction(`save-report-${format}`);
    try {
      const saved = await api.saveDiagnosticsReport(format);
      if (saved) {
        pushToast(
          "success",
          `Diagnoseprotokoll gespeichert: ${folderBasename(saved)}`
        );
      }
    } catch (e) {
      pushToast("error", String(e));
    } finally {
      setBusyAction(null);
    }
  };

  const handleToggleAutoCheck = async () => {
    const next = !autoCheckUpdates;
    setAutoCheckUpdates(next);
    try {
      await api.setAutoCheckUpdates(next);
      pushToast(
        "info",
        next
          ? "Automatische Update-Prüfung beim Start aktiviert."
          : "Automatische Update-Prüfung beim Start deaktiviert."
      );
    } catch (e) {
      setAutoCheckUpdates(!next);
      pushToast("error", String(e));
    }
  };

  const handleDownloadAndInstall = async () => {
    if (!updateInfo?.installer_url || !updateInfo?.installer_name) {
      pushToast("error", "Für dieses Release wurde kein Windows-Installer gefunden.");
      return;
    }
    setBusyAction("update-install");
    setUpdateProgress({
      downloaded: 0,
      total: updateInfo.installer_size,
      percent: 0,
    });
    try {
      const msg = await api.downloadAndInstallUpdate(
        updateInfo.installer_url,
        updateInfo.installer_name,
        (p) => setUpdateProgress(p)
      );
      pushToast("success", msg);
    } catch (e) {
      pushToast("error", String(e));
      setUpdateProgress(null);
    } finally {
      setBusyAction(null);
    }
  };

  const handleOpenReleasePage = async (url: string) => {
    try {
      await api.openReleasePage(url);
    } catch (e) {
      pushToast("error", String(e));
    }
  };

  const handleToggleAutoInstallOcr = async () => {
    const next = !autoInstallOcr;
    setAutoInstallOcr(next);
    try {
      await api.setAutoInstallOcr(next);
      pushToast(
        "info",
        next
          ? "Automatischer Tesseract-OCR-Download beim Start aktiviert."
          : "Automatischer Tesseract-OCR-Download beim Start deaktiviert."
      );
      if (next && ocrStatus && !ocrStatus.available && ocrStatus.auto_install_supported) {
        void setupOcr(false);
      }
    } catch (e) {
      setAutoInstallOcr(!next);
      pushToast("error", String(e));
    }
  };

  const handleReprocessFailedOcr = async () => {
    setBusyAction("reprocess-ocr");
    try {
      const count = await api.reprocessFailedOcr();
      await refreshAll();
      pushToast(
        "success",
        count > 0
          ? `${count} gescannte(s) Bild(er) erfolgreich mit OCR nachbearbeitet.`
          : "Keine fehlgeschlagenen Bild-OCR-Einträge vorhanden."
      );
    } catch (e) {
      pushToast("error", String(e));
    } finally {
      setBusyAction(null);
    }
  };

  const isBusy = busyAction !== null;
  const diagFailedCount = report ? report.checks.filter((c) => !c.ok).length : 0;
  const failedImageOcrCount = useMemo(
    () =>
      documents.filter(
        (d) => d.kind === "bild" && d.ocr_status.startsWith("fehler:")
      ).length,
    [documents]
  );

  return (
    <div class="app-shell">
      {/* Left Navigation Sidebar */}
      <aside class="sidebar" aria-label="Hauptnavigation">
        <div class="brand">
          <div class="brand-mark">
            <LogoIcon size={30} />
          </div>
          <div>
            <div class="brand-title">Gideon's LokDok</div>
            <div class="brand-sub">
              <span>Lokal &amp; privat</span>
              <span class="version-pill">v{appVersion}</span>
            </div>
          </div>
        </div>

        <button
          id="btn-sidebar-import"
          type="button"
          class="btn btn-primary sidebar-cta"
          onClick={handlePickImport}
          disabled={isBusy || !ablageDir}
          title={
            ablageDir
              ? "Ein oder mehrere Dokumente importieren"
              : "Wähle zuerst unten einen Ablageordner"
          }
        >
          {busyAction === "import" ? <span class="spinner" /> : <UploadIcon size={16} />}
          <span>Dokumente importieren</span>
        </button>

        <nav class="nav-list">
          <button
            id="nav-documents"
            type="button"
            class={`nav-item ${activeTab === "documents" ? "active" : ""}`}
            onClick={() => setActiveTab("documents")}
          >
            <FolderIcon size={17} />
            <span class="nav-item-label">Dokumente</span>
            <span class="nav-badge">{documents.length}</span>
          </button>

          <button
            id="nav-ai"
            type="button"
            class={`nav-item ${activeTab === "ai" ? "active" : ""}`}
            onClick={() => setActiveTab("ai")}
          >
            <SparklesIcon size={17} />
            <span class="nav-item-label">Mistral KI</span>
            {aiStatus.failed > 0 ? (
              <span class="nav-badge danger" title={`${aiStatus.failed} fehlgeschlagen`}>
                {aiStatus.failed}!
              </span>
            ) : aiStatus.pending > 0 ? (
              <span class="nav-badge warn" title={`${aiStatus.pending} ausstehend`}>
                {aiStatus.pending}
              </span>
            ) : (
              <span class="nav-badge ok">OK</span>
            )}
          </button>

          <button
            id="nav-diagnostics"
            type="button"
            class={`nav-item ${activeTab === "diagnostics" ? "active" : ""}`}
            onClick={() => setActiveTab("diagnostics")}
          >
            <ActivityIcon size={17} />
            <span class="nav-item-label">Diagnose</span>
            {report && (
              <span class={`nav-badge ${diagFailedCount === 0 ? "ok" : "warn"}`}>
                {diagFailedCount === 0 ? "OK" : diagFailedCount}
              </span>
            )}
          </button>

          <button
            id="nav-settings"
            type="button"
            class={`nav-item ${activeTab === "settings" ? "active" : ""}`}
            onClick={() => {
              setActiveTab("settings");
              void refreshOcrStatus();
              if (!updateInfo && !updateError && busyAction !== "update-check") {
                void checkForUpdates(false);
              }
            }}
          >
            <SettingsIcon size={17} />
            <span class="nav-item-label">Einstellungen</span>
            {updateInfo?.update_available ? (
              <span
                class="nav-badge ok"
                title={`Version v${updateInfo.latest_version} verfügbar`}
              >
                Neu
              </span>
            ) : ocrInstalling ? (
              <span class="spinner" aria-label="OCR wird eingerichtet" />
            ) : ocrStatus && !ocrStatus.available ? (
              <span class="nav-badge warn" title="Tesseract OCR noch nicht eingerichtet">
                OCR
              </span>
            ) : null}
          </button>
        </nav>

        {tagStats.length > 0 && (
          <div class="sidebar-tags">
            <div class="sidebar-section-head">
              <span>Tags</span>
              {tagFilter && (
                <button
                  type="button"
                  class="icon-btn"
                  style={{ width: "20px", height: "20px" }}
                  onClick={() => setTagFilter(null)}
                  title="Tag-Filter zurücksetzen"
                >
                  <XIcon size={13} />
                </button>
              )}
            </div>
            <div class="tag-cloud">
              {tagStats.map((t) => {
                const active = tagFilter?.toLowerCase() === t.label.toLowerCase();
                return (
                  <button
                    key={t.label}
                    type="button"
                    class={`sidebar-tag ${active ? "active" : ""}`}
                    onClick={() => {
                      setActiveTab("documents");
                      setTagFilter(active ? null : t.label);
                    }}
                  >
                    <span>{t.label}</span>
                    <span class="sidebar-tag-count">{t.count}</span>
                  </button>
                );
              })}
            </div>
          </div>
        )}

        <div class={`storage-card ${ablageDir ? "" : "unset"}`}>
          <div class="storage-card-label">
            <FolderIcon size={13} />
            <span>Ablageordner</span>
          </div>
          {ablageDir ? (
            <>
              <div class="storage-card-name" title={ablageDir}>
                {folderBasename(ablageDir)}
              </div>
              <div class="storage-card-path" title={ablageDir}>
                {ablageDir}
              </div>
              <div class="storage-card-actions">
                <button
                  id="btn-sync-folder"
                  type="button"
                  class="btn"
                  onClick={handleSyncFolder}
                  disabled={isBusy}
                  title="Ablageordner nach neuen Dateien durchsuchen"
                >
                  {busyAction === "sync" ? (
                    <span class="spinner" />
                  ) : (
                    <RefreshIcon size={13} />
                  )}
                  <span>Einlesen</span>
                </button>
                <button
                  id="btn-change-folder"
                  type="button"
                  class="btn"
                  onClick={handleChooseAblage}
                  disabled={isBusy}
                  title="Anderen Ablageordner wählen"
                >
                  <span>Ändern</span>
                </button>
              </div>
            </>
          ) : (
            <>
              <div class="storage-card-name">Noch nicht gewählt</div>
              <div class="storage-card-actions">
                <button
                  type="button"
                  class="btn btn-primary"
                  onClick={handleChooseAblage}
                  disabled={isBusy}
                >
                  <span>Ordner wählen</span>
                </button>
              </div>
            </>
          )}
        </div>
      </aside>

      {/* Main Content */}
      <main class="main-area">
        {ocrInstalling && ocrProgress && (
          <div class="ocr-setup-banner" role="status" aria-live="polite">
            <div class="ocr-setup-banner-row">
              <div class="ocr-setup-banner-main">
                <span class="spinner" />
                <span>{ocrProgress.message}</span>
              </div>
              {ocrProgress.percent !== null && (
                <span>
                  <strong>{ocrProgress.percent} %</strong>
                </span>
              )}
            </div>
            <div class="progress-track">
              <div
                class="progress-fill"
                style={{ width: `${ocrProgress.percent ?? 15}%` }}
              />
            </div>
          </div>
        )}

        {updateInfo?.update_available &&
          !updateBannerDismissed &&
          activeTab !== "settings" && (
            <div class="update-top-banner" role="status">
              <div class="update-top-banner-main">
                <ArrowUpCircleIcon size={16} />
                <span>
                  <strong>Update verfügbar:</strong> Gideon's LokDok v
                  {updateInfo.latest_version} steht zum Download bereit.
                </span>
              </div>
              <div class="update-top-banner-actions">
                <button
                  id="btn-banner-open-updates"
                  type="button"
                  class="btn btn-primary btn-sm"
                  onClick={() => setActiveTab("settings")}
                >
                  Details &amp; Installieren
                </button>
                <button
                  type="button"
                  class="icon-btn"
                  onClick={() => setUpdateBannerDismissed(true)}
                  title="Hinweis ausblenden"
                  aria-label="Update-Hinweis ausblenden"
                >
                  <XIcon size={14} />
                </button>
              </div>
            </div>
          )}

        {activeTab === "documents" && (
          <>
            {!ablageDir ? (
              /* Guided First-Run Onboarding */
              <div class="center-state">
                <section class="onboarding-card">
                  <div class="onboarding-badge">
                    <ShieldIcon size={14} />
                    <span>100 % lokal auf deinem PC</span>
                  </div>
                  <h1>Willkommen bei Gideon's LokDok</h1>
                  <p class="onboarding-lead">
                    Organisiere Scans, Rechnungen, PDFs und Notizen komplett lokal – ohne
                    Cloud-Zwang. Du bestimmst selbst, in welchem Ordner deine Dateien liegen.
                  </p>

                  <div class="steps-grid">
                    <div class="step-tile">
                      <div class="step-num">1</div>
                      <div class="step-title">Ordner wählen</div>
                      <div class="step-desc">
                        Wähle deinen gewünschten Ablageordner. Vorhandene Dateien werden
                        automatisch eingelesen.
                      </div>
                    </div>
                    <div class="step-tile">
                      <div class="step-num">2</div>
                      <div class="step-title">Ablegen &amp; OCR</div>
                      <div class="step-desc">
                        Ziehe Bilder, PDFs oder Textdateien einfach per Drag &amp; Drop ins
                        Fenster.
                      </div>
                    </div>
                    <div class="step-tile">
                      <div class="step-num">3</div>
                      <div class="step-title">Suchen &amp; Archivieren</div>
                      <div class="step-desc">
                        Finde Inhalte sofort per Volltextsuche, sortiere mit Tags und
                        exportiere als PDF/A.
                      </div>
                    </div>
                  </div>

                  <button
                    id="btn-onboarding-choose-folder"
                    type="button"
                    class="btn btn-primary"
                    onClick={handleChooseAblage}
                    disabled={isBusy}
                  >
                    <FolderIcon size={17} />
                    <span>Ablageordner auswählen</span>
                  </button>
                </section>
              </div>
            ) : (
              <div class="workspace-split">
                <section class="documents-pane" aria-label="Dokumentenliste">
                  {/* Search & Filter Toolbar */}
                  <div class="toolbar">
                    <div class="toolbar-row">
                      <form class="search-box" onSubmit={handleSearchSubmit}>
                        <span class="search-icon">
                          <SearchIcon size={16} />
                        </span>
                        <input
                          ref={searchInputRef}
                          id="input-search"
                          type="text"
                          class="search-input"
                          value={query}
                          onInput={(e) => setQuery(e.currentTarget.value)}
                          placeholder="Volltext & Dateinamen durchsuchen…"
                          aria-label="Dokumente durchsuchen"
                        />
                        {query ? (
                          <button
                            type="button"
                            class="search-clear"
                            onClick={() => {
                              setQuery("");
                              setSearchResults(null);
                              searchInputRef.current?.focus();
                            }}
                            title="Suche leeren"
                            aria-label="Suche leeren"
                          >
                            <XIcon size={13} />
                          </button>
                        ) : (
                          <span class="search-shortcut" aria-hidden="true">
                            Strg+K
                          </span>
                        )}
                      </form>
                    </div>

                    <div class="filters-row">
                      <div class="segmented" role="tablist" aria-label="Dateityp filtern">
                        {(
                          [
                            ["alle", "Alle", kindCounts.alle],
                            ["bild", "Bilder", kindCounts.bild],
                            ["text", "Text", kindCounts.text],
                            ["pdf", "PDF", kindCounts.pdf],
                          ] as const
                        ).map(([value, label, count]) => (
                          <button
                            key={value}
                            type="button"
                            role="tab"
                            aria-selected={kindFilter === value}
                            class={`segmented-btn ${kindFilter === value ? "active" : ""}`}
                            onClick={() => setKindFilter(value)}
                          >
                            <span>{label}</span>
                            <span class="segmented-count">{count}</span>
                          </button>
                        ))}
                      </div>

                      <div class="filters-right">
                        {tagFilter && (
                          <span class="active-filter-chip">
                            <TagIcon size={12} />
                            <span>{tagFilter}</span>
                            <button
                              type="button"
                              onClick={() => setTagFilter(null)}
                              aria-label={`Tag-Filter ${tagFilter} entfernen`}
                            >
                              <XIcon size={12} />
                            </button>
                          </span>
                        )}

                        <select
                          id="select-sort"
                          class="sort-select"
                          aria-label="Sortierung"
                          value={sortBy}
                          onChange={(e) =>
                            setSortBy(e.currentTarget.value as SortOption)
                          }
                        >
                          <option value="name">Sortierung: Name (A–Z)</option>
                          <option value="modified_desc">Sortierung: Neueste zuerst</option>
                          <option value="size_desc">Sortierung: Größe</option>
                        </select>
                      </div>
                    </div>
                  </div>

                  {searchResults !== null && (
                    <div class="search-banner">
                      <span>
                        <strong>{visibleDocuments.length}</strong> Treffer für „{query.trim()}“
                      </span>
                      <button
                        type="button"
                        class="btn btn-sm"
                        onClick={() => {
                          setQuery("");
                          setSearchResults(null);
                        }}
                      >
                        Alle Dokumente anzeigen
                      </button>
                    </div>
                  )}

                  {/* Document List or Empty State */}
                  {documents.length === 0 ? (
                    <div class="center-state">
                      <div class="dropzone-empty">
                        <div class="dropzone-icon">
                          <UploadIcon size={24} />
                        </div>
                        <h2>Noch keine Dokumente im Index</h2>
                        <p>
                          Ziehe Dateien einfach per Drag &amp; Drop in dieses Fenster oder
                          wähle sie über den Dateidialog aus.
                        </p>
                        <div class="format-pills">
                          {["PNG", "JPG", "TIFF", "PDF", "TXT", "MD"].map((ext) => (
                            <span key={ext} class="format-pill">
                              {ext}
                            </span>
                          ))}
                        </div>
                        <div class="empty-actions">
                          <button
                            type="button"
                            class="btn btn-primary"
                            onClick={handlePickImport}
                            disabled={isBusy}
                          >
                            <UploadIcon size={16} />
                            <span>Dateien auswählen</span>
                          </button>
                          <button
                            type="button"
                            class="btn"
                            onClick={handleSyncFolder}
                            disabled={isBusy}
                          >
                            <RefreshIcon size={15} />
                            <span>Ordner neu einlesen</span>
                          </button>
                        </div>
                      </div>
                    </div>
                  ) : visibleDocuments.length === 0 ? (
                    <div class="center-state">
                      <div class="dropzone-empty">
                        <div class="dropzone-icon">
                          <SearchIcon size={22} />
                        </div>
                        <h2>Keine passenden Dokumente gefunden</h2>
                        <p>
                          Passe deine Suchbegriffe oder aktiven Filter an, um wieder alle
                          Dokumente zu sehen.
                        </p>
                        <div class="empty-actions">
                          <button type="button" class="btn" onClick={handleResetFilters}>
                            Filter &amp; Suche zurücksetzen
                          </button>
                        </div>
                      </div>
                    </div>
                  ) : (
                    <div class="doc-scroll">
                      <ul class="doc-list">
                        {visibleDocuments.map((doc) => {
                          const selected = selectedDoc?.name === doc.name;
                          const ocr = ocrStatusMeta(doc.ocr_status, doc.text_len);
                          const tags = parseTags(doc.tags);
                          const canExportPdf = doc.ocr_status === "erledigt";
                          const showOcrSnippet =
                            Boolean(doc.text_preview?.trim()) &&
                            (doc.kind === "bild" || doc.kind === "text");
                          return (
                            <li
                              key={doc.name}
                              class={`doc-card ${selected ? "selected" : ""}`}
                              onClick={() => setSelectedName(doc.name)}
                              onDblClick={() => handleOpenViewer(doc.name)}
                            >
                              <div class={`doc-icon-badge kind-${doc.kind}`}>
                                <DocumentKindIcon kind={doc.kind} size={20} />
                              </div>

                              <div class="doc-main">
                                <div class="doc-title-row">
                                  <span class="doc-name" title={doc.name}>
                                    {doc.name}
                                  </span>
                                </div>

                                <div class="doc-meta-line">
                                  <span>{kindLabel(doc.kind)}</span>
                                  <span class="meta-dot" />
                                  <span>{formatBytes(doc.size)}</span>
                                  <span class="meta-dot" />
                                  <span>{formatShortDate(doc.modified)}</span>
                                  <span class="meta-dot" />
                                  <span
                                    class={`status-pill ${ocr.tone}`}
                                    title={ocr.detail || ocr.label}
                                  >
                                    {ocr.label}
                                  </span>
                                </div>

                                {doc.summary && <p class="doc-summary">{doc.summary}</p>}

                                {showOcrSnippet && (
                                  <div
                                    class="doc-ocr-snippet"
                                    title="Erkannter Text (Vorschau)"
                                  >
                                    <div class="doc-ocr-snippet-inner">
                                      <span class="doc-ocr-snippet-label">
                                        {doc.kind === "bild" ? "OCR" : "Text"}
                                      </span>
                                      <span>{doc.text_preview}</span>
                                    </div>
                                  </div>
                                )}

                                {tags.length > 0 && (
                                  <div class="tag-row">
                                    {tags.map((tag) => (
                                      <button
                                        key={tag}
                                        type="button"
                                        class="tag-chip"
                                        onClick={(e) => {
                                          e.stopPropagation();
                                          setTagFilter(
                                            tagFilter?.toLowerCase() === tag.toLowerCase()
                                              ? null
                                              : tag
                                          );
                                        }}
                                      >
                                        {tag}
                                      </button>
                                    ))}
                                  </div>
                                )}
                              </div>

                              <div
                                class="doc-card-actions"
                                onClick={(e) => e.stopPropagation()}
                              >
                                <button
                                  type="button"
                                  class="btn btn-sm btn-soft"
                                  onClick={() => handleOpenViewer(doc.name)}
                                  title="Dokument im eingebauten Betrachter ansehen (oder Doppelklick)"
                                >
                                  <EyeIcon size={14} />
                                  <span>Ansehen</span>
                                </button>
                                <button
                                  type="button"
                                  class="btn btn-sm"
                                  onClick={() => void handleExportPdf(doc)}
                                  disabled={isBusy || !canExportPdf}
                                  title={
                                    canExportPdf
                                      ? "Als PDF/A-1b archivieren"
                                      : "PDF/A-Export benötigt erkannten Text (OCR)"
                                  }
                                >
                                  {busyAction === `pdf:${doc.name}` ? (
                                    <span class="spinner" />
                                  ) : (
                                    <DownloadIcon size={14} />
                                  )}
                                  <span>PDF/A</span>
                                </button>
                              </div>
                            </li>
                          );
                        })}
                      </ul>
                    </div>
                  )}
                </section>

                {/* Right Document Inspector Panel */}
                {selectedDoc && (() => {
                  const effectiveTextLen =
                    docText.trim().length > 0
                      ? docText.trim().length
                      : selectedDoc.text_len;
                  const selectedOcrMeta = ocrStatusMeta(
                    selectedDoc.ocr_status,
                    effectiveTextLen
                  );
                  return (
                    <aside class="inspector" aria-label="Dokumentdetails">
                      <div class="inspector-head">
                        <div class={`doc-icon-badge kind-${selectedDoc.kind}`}>
                          <DocumentKindIcon kind={selectedDoc.kind} size={20} />
                        </div>
                        <div class="inspector-title-wrap">
                          <h2 class="inspector-title">{selectedDoc.name}</h2>
                          <div class="inspector-sub">
                            {kindLabel(selectedDoc.kind)} · {formatBytes(selectedDoc.size)}
                          </div>
                        </div>
                        <button
                          type="button"
                          class="icon-btn"
                          onClick={() => setSelectedName(null)}
                          title="Detailansicht schließen (Esc)"
                          aria-label="Detailansicht schließen"
                        >
                          <XIcon size={16} />
                        </button>
                      </div>

                      <div class="inspector-body">
                        {/* Primary Actions */}
                        <div class="inspector-actions-primary">
                          <button
                            id="btn-inspector-open-viewer"
                            type="button"
                            class="btn btn-primary"
                            onClick={() => handleOpenViewer(selectedDoc.name)}
                            title="Dokument und OCR-Text im eingebauten Betrachter öffnen"
                          >
                            <EyeIcon size={15} />
                            <span>Betrachter öffnen</span>
                          </button>
                        </div>
                        <div class="inspector-actions-secondary">
                          <button
                            type="button"
                            class="btn btn-sm"
                            onClick={() => void handleExportPdf(selectedDoc)}
                            disabled={isBusy || selectedDoc.ocr_status !== "erledigt"}
                            title={
                              selectedDoc.ocr_status === "erledigt"
                                ? "Langzeit-Archiv im PDF/A-1b Format erstellen"
                                : "Kein erkannter Text für den PDF/A-Export vorhanden"
                            }
                          >
                            {busyAction === `pdf:${selectedDoc.name}` ? (
                              <span class="spinner" />
                            ) : (
                              <DownloadIcon size={14} />
                            )}
                            <span>PDF/A</span>
                          </button>
                          <button
                            type="button"
                            class="btn btn-sm"
                            onClick={() => void handleOpenExternal(selectedDoc.name)}
                            title="Datei im Standardprogramm öffnen"
                          >
                            <ExternalLinkIcon size={14} />
                            <span>Extern</span>
                          </button>
                          <button
                            type="button"
                            class="btn btn-sm"
                            onClick={handleCopyText}
                            disabled={!docText.trim()}
                            title="Erkannten Volltext kopieren"
                          >
                            <CopyIcon size={14} />
                            <span>Text kopieren</span>
                          </button>
                        </div>

                        {/* Metadata */}
                        <div class="inspector-section">
                          <div class="inspector-section-title">Details</div>
                          <div class="meta-grid">
                            <div class="meta-cell">
                              <div class="meta-cell-label">Geändert am</div>
                              <div class="meta-cell-value">
                                {formatDateTime(selectedDoc.modified)}
                              </div>
                            </div>
                            <div class="meta-cell">
                              <div class="meta-cell-label">Texterkennung</div>
                              <div class="meta-cell-value">
                                <span class={`status-pill ${selectedOcrMeta.tone}`}>
                                  {selectedOcrMeta.label}
                                </span>
                              </div>
                            </div>
                          </div>
                          {selectedOcrMeta.detail && (
                            <p class="muted-hint">{selectedOcrMeta.detail}</p>
                          )}
                        </div>

                        {/* AI Summary */}
                        <div class="inspector-section">
                          <div class="inspector-section-title">Zusammenfassung</div>
                          {selectedDoc.summary ? (
                            <div class="summary-box">{selectedDoc.summary}</div>
                          ) : (
                            <p class="muted-hint">
                              Noch keine KI-Zusammenfassung vorhanden.{" "}
                              {aiStatus.pending > 0
                                ? "Wartet in der Mistral KI-Warteschlange."
                                : "Optional unter „Mistral KI“ aktivierbar."}
                            </p>
                          )}
                        </div>

                        {/* Editable Tags */}
                        <div class="inspector-section">
                          <div class="inspector-section-title">Tags</div>
                          {parseTags(selectedDoc.tags).length > 0 ? (
                            <div class="editable-tags">
                              {parseTags(selectedDoc.tags).map((tag) => (
                                <span key={tag} class="tag-chip-removable">
                                  <span>{tag}</span>
                                  <button
                                    type="button"
                                    onClick={() => void handleRemoveTag(tag)}
                                    disabled={isBusy}
                                    title={`Tag „${tag}“ entfernen`}
                                    aria-label={`Tag ${tag} entfernen`}
                                  >
                                    <XIcon size={12} />
                                  </button>
                                </span>
                              ))}
                            </div>
                          ) : (
                            <p class="muted-hint">Noch keine Tags vergeben.</p>
                          )}
                          <form class="tag-add-form" onSubmit={handleAddTag}>
                            <input
                              type="text"
                              class="text-input"
                              value={newTagInput}
                              onInput={(e) => setNewTagInput(e.currentTarget.value)}
                              placeholder="Neues Tag hinzufügen…"
                              aria-label="Neues Tag hinzufügen"
                            />
                            <button
                              type="submit"
                              class="btn btn-soft"
                              disabled={isBusy || !newTagInput.trim()}
                            >
                              <PlusIcon size={15} />
                              <span>Hinzufügen</span>
                            </button>
                          </form>
                        </div>

                        {/* Extracted OCR / Full Text */}
                        <div class="inspector-section">
                          <div class="inspector-section-title">
                            <span>Erkannter Volltext (OCR)</span>
                            {docText.trim() && (
                              <span>
                                {docText.trim().length.toLocaleString("de-DE")} Zeichen
                              </span>
                            )}
                          </div>
                          {loadingText ? (
                            <p class="muted-hint">Text wird geladen…</p>
                          ) : docTextError ? (
                            <div class="ocr-error-box">
                              <AlertCircleIcon size={16} />
                              <div style={{ flex: 1 }}>
                                <strong>Volltext konnte nicht geladen werden:</strong>{" "}
                                {docTextError}
                                <div style={{ marginTop: "6px" }}>
                                  <button
                                    type="button"
                                    class="btn btn-sm"
                                    onClick={() => void loadDocumentText(selectedDoc.name)}
                                  >
                                    <RefreshIcon size={13} />
                                    <span>Erneut laden</span>
                                  </button>
                                </div>
                              </div>
                            </div>
                          ) : docText.trim() ? (
                            <div class="ocr-preview-box">{docText}</div>
                          ) : selectedDoc.ocr_status === "kein_text" ? (
                            <div class="ocr-empty-box">
                              <strong>Kein Text im Bild erkannt</strong>
                              Tesseract hat das Bild analysiert, aber keinen lesbaren Text
                              gefunden (z. B. reines Foto oder Grafik).
                            </div>
                          ) : selectedDoc.ocr_status.startsWith("fehler:") ? (
                            <div class="ocr-error-box">
                              <AlertCircleIcon size={16} />
                              <div>
                                <strong>OCR-Fehler:</strong> {selectedOcrMeta.detail}
                              </div>
                            </div>
                          ) : selectedDoc.ocr_status === "uebersprungen" ? (
                            <div class="ocr-empty-box">
                              <strong>Kein automatisches OCR</strong>
                              Für dieses Dateiformat wird aktuell keine automatische
                              Texterkennung durchgeführt.
                            </div>
                          ) : (
                            <div class="ocr-empty-box">
                              <strong>Kein extrahierter Volltext</strong>
                              Für dieses Dokument liegt derzeit kein erkannter Volltext vor.
                            </div>
                          )}
                        </div>

                        {/* Safe index removal */}
                        <div class="danger-zone">
                          {!confirmRemove ? (
                            <button
                              type="button"
                              class="btn btn-danger-ghost btn-sm"
                              onClick={() => setConfirmRemove(true)}
                              disabled={isBusy}
                            >
                              <TrashIcon size={14} />
                              <span>Aus Index entfernen</span>
                            </button>
                          ) : (
                            <div class="confirm-box">
                              <div>
                                <strong>Aus dem Suchindex entfernen?</strong>
                                <br />
                                Deine Originaldatei im Ablageordner wird{" "}
                                <strong>nicht</strong> gelöscht.
                              </div>
                              <div class="confirm-box-actions">
                                <button
                                  type="button"
                                  class="btn btn-danger btn-sm"
                                  onClick={handleRemoveFromIndex}
                                  disabled={isBusy}
                                >
                                  Entfernen
                                </button>
                                <button
                                  type="button"
                                  class="btn btn-sm"
                                  onClick={() => setConfirmRemove(false)}
                                >
                                  Abbrechen
                                </button>
                              </div>
                            </div>
                          )}
                        </div>
                      </div>
                    </aside>
                  );
                })()}
              </div>
            )}
          </>
        )}

        {/* Mistral KI View */}
        {activeTab === "ai" && (
          <div class="page-scroll">
            <div class="page-inner">
              <header class="page-header">
                <div>
                  <h1>Mistral KI &amp; Warteschlange</h1>
                  <p>
                    Automatische Verschlagwortung und Zusammenfassungen über{" "}
                    <code>{report?.ai_model || "mistral-small-latest"}</code> – mit
                    persistenter Offline-Warteschlange.
                  </p>
                </div>
                <div class="page-header-actions">
                  {aiStatus.failed > 0 && (
                    <button
                      id="btn-retry-ai"
                      type="button"
                      class="btn"
                      onClick={handleRetryFailed}
                      disabled={isBusy}
                    >
                      <RefreshIcon size={15} />
                      <span>Fehlgeschlagene erneut einreihen</span>
                    </button>
                  )}
                  <button
                    id="btn-process-queue"
                    type="button"
                    class="btn btn-primary"
                    onClick={handleProcessQueue}
                    disabled={isBusy || !aiStatus.has_key || aiStatus.pending === 0}
                    title={
                      !aiStatus.has_key
                        ? "Bitte hinterlege zuerst deinen Mistral API-Schlüssel"
                        : aiStatus.pending === 0
                        ? "Aktuell keine ausstehenden Aufgaben"
                        : "Alle ausstehenden Aufgaben jetzt verarbeiten"
                    }
                  >
                    {busyAction === "queue" ? (
                      <span class="spinner" />
                    ) : (
                      <SparklesIcon size={16} />
                    )}
                    <span>Warteschlange verarbeiten</span>
                  </button>
                </div>
              </header>

              <div class="kpi-grid">
                <div class="kpi-card">
                  <div class="kpi-label">
                    <ClockIcon size={14} />
                    <span>Ausstehend</span>
                  </div>
                  <div class={`kpi-value ${aiStatus.pending > 0 ? "warn" : ""}`}>
                    {aiStatus.pending}
                  </div>
                  <div class="kpi-sub">Warten auf Verarbeitung</div>
                </div>
                <div class="kpi-card">
                  <div class="kpi-label">
                    <CheckCircleIcon size={14} />
                    <span>Erledigt</span>
                  </div>
                  <div class="kpi-value ok">{aiStatus.done}</div>
                  <div class="kpi-sub">Tags &amp; Zusammenfassungen erzeugt</div>
                </div>
                <div class="kpi-card">
                  <div class="kpi-label">
                    <AlertCircleIcon size={14} />
                    <span>Fehlgeschlagen</span>
                  </div>
                  <div class={`kpi-value ${aiStatus.failed > 0 ? "danger" : ""}`}>
                    {aiStatus.failed}
                  </div>
                  <div class="kpi-sub">Nach max. 3 Versuchen pausiert</div>
                </div>
              </div>

              {aiMessage && <div class="info-banner">{aiMessage}</div>}

              {/* Recent AI Queue Tasks & Error Details */}
              <section class="panel-card">
                <div class="panel-card-head">
                  <h2>Letzte Warteschlangen-Aufgaben &amp; Fehler</h2>
                  <div class="page-header-actions">
                    <button
                      type="button"
                      class="btn btn-sm"
                      onClick={() => void refreshAiStatus()}
                      disabled={isBusy}
                    >
                      <RefreshIcon size={13} />
                      <span>Aktualisieren</span>
                    </button>
                    {aiStatus.failed > 0 && (
                      <button
                        type="button"
                        class="btn btn-sm btn-soft"
                        onClick={() => setActiveTab("diagnostics")}
                      >
                        <ActivityIcon size={13} />
                        <span>Diagnose &amp; Protokoll</span>
                      </button>
                    )}
                  </div>
                </div>

                {aiTasksError ? (
                  <div class="ocr-error-box">
                    <AlertCircleIcon size={16} />
                    <div>
                      <strong>Warteschlange konnte nicht geladen werden:</strong>{" "}
                      {aiTasksError}
                    </div>
                  </div>
                ) : aiTasks.length === 0 ? (
                  <p class="panel-desc">
                    Noch keine KI-Aufgaben in der Warteschlange protokolliert. Sobald
                    Dokumente mit erkanntem Text importiert werden, erscheinen sie hier.
                  </p>
                ) : (
                  <div class="ai-task-list">
                    {aiTasks.map((task) => {
                      const statusMeta = aiTaskStatusMeta(task.status);
                      const isFailed =
                        task.status === "fehlgeschlagen" || Boolean(task.error);
                      return (
                        <div
                          key={task.id}
                          class={`ai-task-item ${isFailed ? "failed" : ""}`}
                        >
                          <div class="ai-task-head">
                            <div class="ai-task-title">
                              <span class="ai-task-doc" title={task.document_name}>
                                {task.document_name}
                              </span>
                              <span class="status-pill muted">
                                {aiTaskLabel(task.task)}
                              </span>
                            </div>
                            <span class={`status-pill ${statusMeta.tone}`}>
                              {statusMeta.label}
                            </span>
                          </div>
                          <div class="ai-task-meta">
                            <span>Aufgabe #{task.id}</span>
                            <span class="meta-dot" />
                            <span>Versuche: {task.retries}</span>
                            <span class="meta-dot" />
                            <span>{formatDateTime(task.updated_at)}</span>
                          </div>
                          {task.error && (
                            <div class="ai-task-error">{task.error}</div>
                          )}
                        </div>
                      );
                    })}
                  </div>
                )}
              </section>

              <section class="panel-card">
                <div class="panel-card-head">
                  <h2>Mistral API-Schlüssel</h2>
                  <span class={`status-pill ${aiStatus.has_key ? "ok" : "warn"}`}>
                    {aiStatus.has_key ? "Schlüssel hinterlegt" : "Nicht konfiguriert"}
                  </span>
                </div>
                <p class="panel-desc">
                  Der API-Schlüssel wird ausschließlich lokal in deinen Anwendungseinstellungen
                  gespeichert. Ohne Internetverbindung bleiben neue Aufgaben automatisch in
                  der Warteschlange erhalten.
                </p>

                <form class="key-form" onSubmit={handleSaveApiKey}>
                  <div class="password-wrap">
                    {showApiKey ? (
                      <input
                        id="input-api-key"
                        type="text"
                        class="text-input"
                        value={apiKey}
                        onInput={(e) => setApiKey(e.currentTarget.value)}
                        placeholder={
                          aiStatus.has_key
                            ? "Neuen API-Schlüssel eingeben, um ihn zu ersetzen…"
                            : "Mistral API-Schlüssel einfügen…"
                        }
                        aria-label="Mistral API-Schlüssel"
                      />
                    ) : (
                      <input
                        id="input-api-key"
                        type="password"
                        class="text-input"
                        value={apiKey}
                        onInput={(e) => setApiKey(e.currentTarget.value)}
                        placeholder={
                          aiStatus.has_key
                            ? "Neuen API-Schlüssel eingeben, um ihn zu ersetzen…"
                            : "Mistral API-Schlüssel einfügen…"
                        }
                        aria-label="Mistral API-Schlüssel"
                      />
                    )}
                    <button
                      type="button"
                      class="password-toggle"
                      onClick={() => setShowApiKey((v) => !v)}
                      title={showApiKey ? "Verbergen" : "Anzeigen"}
                      aria-label={showApiKey ? "Schlüssel verbergen" : "Schlüssel anzeigen"}
                    >
                      {showApiKey ? <EyeOffIcon size={16} /> : <EyeIcon size={16} />}
                    </button>
                  </div>

                  <button
                    id="btn-save-key"
                    type="submit"
                    class="btn btn-primary"
                    disabled={isBusy || !apiKey.trim()}
                  >
                    <KeyIcon size={15} />
                    <span>Speichern</span>
                  </button>

                  {aiStatus.has_key && (
                    <button
                      type="button"
                      class="btn btn-danger-ghost"
                      onClick={handleClearApiKey}
                      disabled={isBusy}
                    >
                      Entfernen
                    </button>
                  )}
                </form>
              </section>
            </div>
          </div>
        )}

        {/* System & Diagnose View */}
        {activeTab === "diagnostics" && (
          <div class="page-scroll">
            <div class="page-inner">
              <header class="page-header">
                <div>
                  <h1>System &amp; Diagnose</h1>
                  <p>
                    Selbsttest, KI-Fehlerdetails und Anwendungsprotokoll – mit einem Klick
                    ohne API-Schlüssel als Support-Protokoll kopierbar.
                  </p>
                </div>
                <div class="page-header-actions">
                  <button
                    id="btn-copy-protocol"
                    type="button"
                    class="btn btn-primary"
                    onClick={handleCopyProtocol}
                    disabled={isBusy}
                    title="Vollständiges bereinigtes Diagnoseprotokoll für den Support in die Zwischenablage kopieren"
                  >
                    {busyAction === "copy-protocol" ? (
                      <span class="spinner" />
                    ) : protocolCopied ? (
                      <CheckIcon size={15} />
                    ) : (
                      <CopyIcon size={15} />
                    )}
                    <span>
                      {protocolCopied ? "Protokoll kopiert!" : "Protokoll kopieren"}
                    </span>
                  </button>
                  <button
                    id="btn-run-diag"
                    type="button"
                    class="btn btn-soft"
                    onClick={runDiagnostics}
                    disabled={isBusy}
                  >
                    {busyAction === "diagnostics" ? (
                      <span class="spinner" />
                    ) : (
                      <RefreshIcon size={15} />
                    )}
                    <span>Prüfung starten</span>
                  </button>
                  <button
                    id="btn-save-diag-txt"
                    type="button"
                    class="btn"
                    onClick={() => void handleSaveReport("txt")}
                    disabled={isBusy || !report}
                    title="Diagnoseprotokoll als lesbare Textdatei speichern"
                  >
                    <DownloadIcon size={15} />
                    <span>Speichern (.txt)</span>
                  </button>
                  <button
                    id="btn-save-diag-json"
                    type="button"
                    class="btn"
                    onClick={() => void handleSaveReport("json")}
                    disabled={isBusy || !report}
                    title="Diagnosebericht als strukturierte JSON-Datei speichern"
                  >
                    <DownloadIcon size={15} />
                    <span>Speichern (.json)</span>
                  </button>
                </div>
              </header>

              {report ? (
                <>
                  <div class={`health-banner ${diagFailedCount === 0 ? "ok" : "warn"}`}>
                    <div class="health-banner-main">
                      {diagFailedCount === 0 ? (
                        <CheckCircleIcon size={24} />
                      ) : (
                        <AlertCircleIcon size={24} />
                      )}
                      <div>
                        <div class="health-banner-title">
                          {diagFailedCount === 0
                            ? `Alles bereit (${report.checks.length}/${report.checks.length} Prüfungen bestanden)`
                            : `${diagFailedCount} Hinweis(e) bei ${report.checks.length} Prüfungen`}
                        </div>
                        <div class="health-banner-sub">
                          Zuletzt geprüft: {formatReportTimestamp(report.timestamp)}
                        </div>
                      </div>
                    </div>
                  </div>

                  {/* System Info Strip */}
                  <div class="diag-sys-grid">
                    <div class="diag-sys-cell">
                      <div class="diag-sys-label">App-Version</div>
                      <div class="diag-sys-value">v{report.app_version || appVersion}</div>
                    </div>
                    <div class="diag-sys-cell">
                      <div class="diag-sys-label">Betriebssystem</div>
                      <div class="diag-sys-value">{report.os || "Unbekannt"}</div>
                    </div>
                    <div class="diag-sys-cell">
                      <div class="diag-sys-label">KI-Modell</div>
                      <div class="diag-sys-value">
                        {report.ai_model || "mistral-small-latest"}
                      </div>
                    </div>
                  </div>

                  <div class="check-list">
                    {report.checks.map((check) => {
                      const hint = diagnosticHint(check);
                      return (
                        <div key={check.name} class="check-card">
                          <div class={`check-icon ${check.ok ? "ok" : "error"}`}>
                            {check.ok ? (
                              <CheckCircleIcon size={19} />
                            ) : (
                              <AlertCircleIcon size={19} />
                            )}
                          </div>
                          <div class="check-body">
                            <div class="check-name">{check.name}</div>
                            <div class="check-detail">{check.detail}</div>
                            {hint && (
                              <div class="check-hint">
                                <span>{hint.text}</span>
                                {hint.action === "choose-folder" && (
                                  <button
                                    type="button"
                                    class="btn btn-sm btn-soft"
                                    onClick={handleChooseAblage}
                                  >
                                    {hint.actionLabel}
                                  </button>
                                )}
                                {hint.action === "open-ai" && (
                                  <button
                                    type="button"
                                    class="btn btn-sm btn-soft"
                                    onClick={() => setActiveTab("ai")}
                                  >
                                    {hint.actionLabel}
                                  </button>
                                )}
                                {hint.action === "setup-ocr" && (
                                  <button
                                    id="btn-diag-setup-ocr"
                                    type="button"
                                    class="btn btn-sm btn-primary"
                                    onClick={() => void setupOcr(false)}
                                    disabled={ocrInstalling}
                                  >
                                    {ocrInstalling ? (
                                      <span class="spinner" />
                                    ) : (
                                      <DownloadIcon size={14} />
                                    )}
                                    <span>
                                      {ocrInstalling
                                        ? "Wird eingerichtet…"
                                        : hint.actionLabel}
                                    </span>
                                  </button>
                                )}
                              </div>
                            )}
                          </div>
                        </div>
                      );
                    })}
                  </div>

                  {/* KI-Warteschlangen-Fehler */}
                  {(() => {
                    const failedTasks = (report.ai_queue_tasks ?? []).filter(
                      (t) => t.status === "fehlgeschlagen" || Boolean(t.error)
                    );
                    return (
                      <section class="panel-card" id="diag-ai-errors">
                        <div class="panel-card-head">
                          <h2>KI-Warteschlangen-Fehler</h2>
                          <div class="page-header-actions">
                            <span
                              class={`status-pill ${
                                failedTasks.length === 0 ? "ok" : "error"
                              }`}
                            >
                              {failedTasks.length === 0
                                ? "Keine Fehler"
                                : `${failedTasks.length} fehlgeschlagen`}
                            </span>
                            {failedTasks.length > 0 && (
                              <button
                                type="button"
                                class="btn btn-sm btn-soft"
                                onClick={() => setActiveTab("ai")}
                              >
                                <SparklesIcon size={13} />
                                <span>In Mistral KI verwalten</span>
                              </button>
                            )}
                          </div>
                        </div>
                        {failedTasks.length === 0 ? (
                          <p class="panel-desc">
                            Aktuell sind keine fehlgeschlagenen KI-Warteschlangen-Aufgaben
                            vorhanden.
                          </p>
                        ) : (
                          <div class="ai-task-list">
                            {failedTasks.map((task) => {
                              const statusMeta = aiTaskStatusMeta(task.status);
                              return (
                                <div key={task.id} class="ai-task-item failed">
                                  <div class="ai-task-head">
                                    <div class="ai-task-title">
                                      <span
                                        class="ai-task-doc"
                                        title={task.document_name}
                                      >
                                        {task.document_name}
                                      </span>
                                      <span class="status-pill muted">
                                        {aiTaskLabel(task.task)}
                                      </span>
                                    </div>
                                    <span class={`status-pill ${statusMeta.tone}`}>
                                      {statusMeta.label}
                                    </span>
                                  </div>
                                  <div class="ai-task-meta">
                                    <span>Aufgabe #{task.id}</span>
                                    <span class="meta-dot" />
                                    <span>Versuche: {task.retries}</span>
                                    <span class="meta-dot" />
                                    <span>{formatDateTime(task.updated_at)}</span>
                                  </div>
                                  {task.error && (
                                    <div class="ai-task-error">{task.error}</div>
                                  )}
                                </div>
                              );
                            })}
                          </div>
                        )}
                      </section>
                    );
                  })()}

                  {/* Collapsible Anwendungsprotokoll (Logs) */}
                  <section class="panel-card" id="diag-logs-panel">
                    <div class="panel-card-head">
                      <button
                        type="button"
                        class="log-collapse-btn"
                        onClick={() => setLogsExpanded((v) => !v)}
                        aria-expanded={logsExpanded}
                      >
                        <TerminalIcon size={16} />
                        <h2>Anwendungsprotokoll (Logs)</h2>
                        <span class="status-pill muted">
                          {(report.recent_logs ?? []).length} Einträge
                        </span>
                        <span
                          class={`log-collapse-chevron ${logsExpanded ? "open" : ""}`}
                        >
                          <ChevronDownIcon size={16} />
                        </span>
                      </button>
                      {(report.recent_logs ?? []).length > 0 && (
                        <button
                          type="button"
                          class="btn btn-sm"
                          onClick={() =>
                            void handleCopyPlainText(
                              report.recent_logs.join("\n"),
                              "Anwendungsprotokoll (Logs) in die Zwischenablage kopiert."
                            )
                          }
                        >
                          <CopyIcon size={13} />
                          <span>Nur Logs kopieren</span>
                        </button>
                      )}
                    </div>

                    {logsExpanded &&
                      ((report.recent_logs ?? []).length === 0 ? (
                        <p class="panel-desc">
                          Noch keine Protokolleinträge in <code>lokdok.log</code> vorhanden.
                        </p>
                      ) : (
                        <div class="log-viewer" role="log" aria-label="Anwendungsprotokoll">
                          {report.recent_logs.map((line, i) => {
                            const level = logLineLevel(line);
                            return (
                              <div key={`${i}-${line.slice(0, 24)}`} class={`log-line ${level}`}>
                                {line}
                              </div>
                            );
                          })}
                        </div>
                      ))}
                  </section>
                </>
              ) : (
                <div class="panel-card">
                  <p class="panel-desc">Systemprüfung wird ausgeführt…</p>
                </div>
              )}
            </div>
          </div>
        )}

        {/* Settings View: OCR (Tesseract) + Programm-Updates */}
        {activeTab === "settings" && (
          <div class="page-scroll">
            <div class="page-inner">
              <header class="page-header">
                <div>
                  <h1>Einstellungen</h1>
                  <p>
                    Lokale OCR-Texterkennung (Tesseract) und automatische Programm-Updates
                    verwalten. Installierte Version: <strong>v{appVersion}</strong>.
                  </p>
                </div>
              </header>

              {/* Section 1: Tesseract OCR */}
              <div class="settings-section-title">Texterkennung (OCR)</div>

              <section class="panel-card">
                <div class="panel-card-head">
                  <h2>Tesseract OCR (Deutsch &amp; Englisch)</h2>
                  {ocrInstalling ? (
                    <span class="status-pill warn">Wird eingerichtet…</span>
                  ) : ocrStatus?.available ? (
                    <span class="status-pill ok">Bereit (deu + eng)</span>
                  ) : (
                    <span class="status-pill warn">Noch nicht eingerichtet</span>
                  )}
                </div>

                <p class="panel-desc">
                  LokDok lädt bei Bedarf das offizielle Tesseract-OCR-Paket inklusive der
                  Sprachpakete <code>deu</code> und <code>eng</code> lokal in dein
                  App-Verzeichnis herunter – ohne Admin-Rechte und ohne System-PATH.
                </p>

                {ocrStatus?.available && (
                  <div class="update-meta-row">
                    <span>
                      <strong>{ocrStatus.version}</strong>
                    </span>
                    <span class="meta-dot" />
                    <span>
                      {ocrStatus.source === "lokdok"
                        ? "Direkt in LokDok verwaltet"
                        : "System-Installation erkannt"}
                    </span>
                  </div>
                )}

                {ocrStatus && !ocrStatus.available && ocrStatus.binary_found && (
                  <div class="info-banner">
                    Tesseract ({ocrStatus.version}) wurde gefunden, es fehlen nur noch die
                    Sprachpakete: <strong>{ocrStatus.missing_languages.join(", ")}</strong>.
                  </div>
                )}

                {ocrError && (
                  <div class="health-banner warn">
                    <div class="health-banner-main">
                      <AlertCircleIcon size={20} />
                      <div>
                        <div class="health-banner-title">
                          OCR-Einrichtung fehlgeschlagen
                        </div>
                        <div class="health-banner-sub">{ocrError}</div>
                      </div>
                    </div>
                  </div>
                )}

                {ocrInstalling && ocrProgress && (
                  <div
                    class="update-progress-wrap"
                    role="progressbar"
                    aria-valuenow={ocrProgress.percent ?? undefined}
                    aria-valuemin={0}
                    aria-valuemax={100}
                  >
                    <div class="update-progress-meta">
                      <span>{ocrProgress.message}</span>
                      {ocrProgress.percent !== null && (
                        <span>{ocrProgress.percent} %</span>
                      )}
                    </div>
                    <div class="progress-track">
                      <div
                        class="progress-fill"
                        style={{ width: `${ocrProgress.percent ?? 15}%` }}
                      />
                    </div>
                  </div>
                )}

                <div class="update-actions-row">
                  {!ocrStatus?.available ? (
                    <button
                      id="btn-setup-ocr"
                      type="button"
                      class="btn btn-primary"
                      onClick={() => void setupOcr(false)}
                      disabled={ocrInstalling}
                    >
                      {ocrInstalling ? (
                        <span class="spinner" />
                      ) : (
                        <DownloadIcon size={16} />
                      )}
                      <span>
                        {ocrInstalling
                          ? "Wird heruntergeladen…"
                          : "Tesseract OCR herunterladen & einrichten"}
                      </span>
                    </button>
                  ) : (
                    <button
                      id="btn-refresh-ocr"
                      type="button"
                      class="btn"
                      onClick={() => void refreshOcrStatus()}
                      disabled={isBusy || ocrInstalling}
                    >
                      <RefreshIcon size={15} />
                      <span>Status erneut prüfen</span>
                    </button>
                  )}

                  {ocrStatus?.available && failedImageOcrCount > 0 && (
                    <button
                      id="btn-reprocess-ocr"
                      type="button"
                      class="btn btn-soft"
                      onClick={handleReprocessFailedOcr}
                      disabled={isBusy || ocrInstalling}
                    >
                      {busyAction === "reprocess-ocr" ? (
                        <span class="spinner" />
                      ) : (
                        <RefreshIcon size={15} />
                      )}
                      <span>
                        {failedImageOcrCount} fehlgeschlagene Bild(er) jetzt auslesen
                      </span>
                    </button>
                  )}
                </div>

                <div class="toggle-row" style={{ paddingTop: "8px", borderTop: "1px solid var(--border)" }}>
                  <div class="toggle-text">
                    <div class="toggle-title">
                      Fehlendes Tesseract OCR beim Programmstart automatisch herunterladen
                    </div>
                    <p class="panel-desc">
                      Richtet Tesseract und die Sprachpakete Deutsch &amp; Englisch beim
                      Start automatisch im Hintergrund ein, falls noch nicht vorhanden.
                    </p>
                  </div>
                  <button
                    id="toggle-auto-ocr"
                    type="button"
                    role="switch"
                    aria-checked={autoInstallOcr}
                    aria-label="Automatischer Tesseract-OCR-Download beim Programmstart"
                    class={`toggle-switch ${autoInstallOcr ? "on" : ""}`}
                    onClick={handleToggleAutoInstallOcr}
                  >
                    <span class="toggle-thumb" />
                  </button>
                </div>
              </section>

              {/* Section 2: Programm-Updates */}
              <div class="settings-section-title">Programm-Updates</div>

              <section class="panel-card">
                <div class="panel-card-head">
                  <h2>Gideon's LokDok aktualisieren</h2>
                  <button
                    id="btn-check-updates"
                    type="button"
                    class="btn btn-primary btn-sm"
                    onClick={() => void checkForUpdates(false)}
                    disabled={isBusy}
                  >
                    {busyAction === "update-check" ? (
                      <span class="spinner" />
                    ) : (
                      <RefreshIcon size={14} />
                    )}
                    <span>Nach Updates suchen</span>
                  </button>
                </div>

                {updateError && (
                  <div class="health-banner warn">
                    <div class="health-banner-main">
                      <AlertCircleIcon size={20} />
                      <div>
                        <div class="health-banner-title">
                          Update-Prüfung derzeit nicht möglich
                        </div>
                        <div class="health-banner-sub">{updateError}</div>
                      </div>
                    </div>
                  </div>
                )}

                {updateInfo?.update_available ? (
                  <div class="update-release-card">
                    <div class="panel-card-head">
                      <div class="update-version-row">
                        <span class="status-pill ok">Neu verfügbar</span>
                        <h2>{updateInfo.release_title}</h2>
                      </div>
                      <span class="version-pill">
                        v{updateInfo.current_version} → v{updateInfo.latest_version}
                      </span>
                    </div>

                    <div class="update-meta-row">
                      {updateInfo.published_at && (
                        <span>Veröffentlicht: {formatIsoDate(updateInfo.published_at)}</span>
                      )}
                      {updateInfo.installer_name && (
                        <>
                          <span class="meta-dot" />
                          <span>{updateInfo.installer_name}</span>
                        </>
                      )}
                      {updateInfo.installer_size && (
                        <>
                          <span class="meta-dot" />
                          <span>{formatBytes(updateInfo.installer_size)}</span>
                        </>
                      )}
                    </div>

                    {updateInfo.release_notes && (
                      <div class="release-notes-box">{updateInfo.release_notes}</div>
                    )}

                    {updateProgress && (
                      <div
                        class="update-progress-wrap"
                        role="progressbar"
                        aria-valuenow={updateProgress.percent ?? undefined}
                        aria-valuemin={0}
                        aria-valuemax={100}
                      >
                        <div class="update-progress-meta">
                          <span>
                            {updateProgress.percent === 100
                              ? "Download abgeschlossen – Installer wird gestartet…"
                              : "Installer wird heruntergeladen…"}
                          </span>
                          <span>
                            {updateProgress.percent !== null
                              ? `${updateProgress.percent} % · `
                              : ""}
                            {formatBytes(updateProgress.downloaded)}
                            {updateProgress.total
                              ? ` / ${formatBytes(updateProgress.total)}`
                              : ""}
                          </span>
                        </div>
                        <div class="progress-track">
                          <div
                            class="progress-fill"
                            style={{ width: `${updateProgress.percent ?? 15}%` }}
                          />
                        </div>
                      </div>
                    )}

                    <div class="update-actions-row">
                      {updateInfo.installer_url && updateInfo.installer_name ? (
                        <button
                          id="btn-install-update"
                          type="button"
                          class="btn btn-primary"
                          onClick={handleDownloadAndInstall}
                          disabled={isBusy}
                        >
                          {busyAction === "update-install" ? (
                            <span class="spinner" />
                          ) : (
                            <DownloadIcon size={16} />
                          )}
                          <span>Herunterladen &amp; installieren</span>
                        </button>
                      ) : (
                        <span class="muted-hint">
                          Für dieses Release wird der Windows-Installer ggf. noch erstellt.
                        </span>
                      )}

                      <button
                        id="btn-open-release-github"
                        type="button"
                        class="btn"
                        onClick={() => void handleOpenReleasePage(updateInfo.release_url)}
                        disabled={isBusy}
                      >
                        <ExternalLinkIcon size={15} />
                        <span>Release auf GitHub öffnen</span>
                      </button>
                    </div>
                  </div>
                ) : updateInfo ? (
                  <div class="health-banner ok">
                    <div class="health-banner-main">
                      <CheckCircleIcon size={22} />
                      <div>
                        <div class="health-banner-title">
                          Gideon's LokDok ist auf dem neuesten Stand (v
                          {updateInfo.current_version})
                        </div>
                        <div class="health-banner-sub">
                          {updateCheckedAt
                            ? `Zuletzt geprüft: ${formatDateTime(updateCheckedAt)}`
                            : "Aktuellste Version installiert"}
                        </div>
                      </div>
                    </div>
                    <button
                      type="button"
                      class="btn btn-sm"
                      onClick={() => void handleOpenReleasePage(updateInfo.release_url)}
                    >
                      <ExternalLinkIcon size={14} />
                      <span>GitHub Releases</span>
                    </button>
                  </div>
                ) : !updateError ? (
                  <p class="panel-desc">
                    {busyAction === "update-check"
                      ? "Suche nach neuen Versionen auf GitHub…"
                      : "Klicke auf „Nach Updates suchen“, um zu prüfen, ob eine neuere Version verfügbar ist."}
                  </p>
                ) : null}

                <div class="toggle-row" style={{ paddingTop: "8px", borderTop: "1px solid var(--border)" }}>
                  <div class="toggle-text">
                    <div class="toggle-title">
                      Beim Programmstart automatisch nach Updates suchen
                    </div>
                    <p class="panel-desc">
                      Prüft einmalig im Hintergrund nur die öffentliche
                      GitHub-Release-Version. Offline entsteht kein Fehler.
                    </p>
                  </div>
                  <button
                    id="toggle-auto-updates"
                    type="button"
                    role="switch"
                    aria-checked={autoCheckUpdates}
                    aria-label="Automatische Update-Prüfung beim Programmstart"
                    class={`toggle-switch ${autoCheckUpdates ? "on" : ""}`}
                    onClick={handleToggleAutoCheck}
                  >
                    <span class="toggle-thumb" />
                  </button>
                </div>
              </section>
            </div>
          </div>
        )}
      </main>

      {/* Built-in Document Viewer Modal */}
      {viewerDoc && (
        <ViewerModal
          doc={viewerDoc}
          index={viewerIndex >= 0 ? viewerIndex : 0}
          total={visibleDocuments.length}
          preview={viewerPreview}
          loading={viewerLoading}
          error={viewerError}
          busyExport={busyAction === `pdf:${viewerDoc.name}`}
          onClose={() => setViewerDocName(null)}
          onPrev={handleViewerPrev}
          onNext={handleViewerNext}
          onOpenExternal={(name) => void handleOpenExternal(name)}
          onExportPdf={(doc) => void handleExportPdf(doc)}
          onCopyText={(text, label) => void handleCopyPlainText(text, label)}
        />
      )}

      {/* Global Drag & Drop Overlay */}
      {isDragging && (
        <div class="drag-overlay" role="dialog" aria-label="Dateien ablegen">
          <div class="drag-overlay-box">
            <div class="dropzone-icon" style={{ margin: "0 auto" }}>
              <UploadIcon size={26} />
            </div>
            <h2>Dateien zum Importieren ablegen</h2>
            <p>
              {ablageDir
                ? `Werden in „${folderBasename(ablageDir)}“ kopiert und direkt indexiert.`
                : "Bitte wähle zuerst einen Ablageordner aus."}
            </p>
          </div>
        </div>
      )}

      {/* Toast Notifications */}
      {toasts.length > 0 && (
        <div class="toast-stack" role="status" aria-live="polite">
          {toasts.map((toast) => (
            <div key={toast.id} class={`toast ${toast.tone}`}>
              <span class="toast-msg">{toast.message}</span>
              <button
                type="button"
                class="toast-close"
                onClick={() => dismissToast(toast.id)}
                aria-label="Meldung schließen"
              >
                <XIcon size={14} />
              </button>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
