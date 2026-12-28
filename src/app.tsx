import { useCallback, useEffect, useState } from "preact/hooks";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";

type DocumentInfo = {
  name: string;
  size: number;
  modified: number;
  kind: string;
  ocr_status: string;
  tags: string;
  summary: string;
};

type AiStatus = {
  has_key: boolean;
  pending: number;
  done: number;
  failed: number;
};

export function App() {
  const [ablageDir, setAblageDir] = useState("");
  const [documents, setDocuments] = useState<DocumentInfo[]>([]);
  const [query, setQuery] = useState("");
  const [showResults, setShowResults] = useState(false);
  const [apiKey, setApiKey] = useState("");
  const [aiStatus, setAiStatus] = useState<AiStatus>({
    has_key: false,
    pending: 0,
    done: 0,
    failed: 0,
  });
  const [aiMessage, setAiMessage] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  const refreshAiStatus = useCallback(async () => {
    try {
      setAiStatus(await invoke<AiStatus>("get_ai_status"));
    } catch {
      // Status ist optional, Fehler werden nicht blockierend angezeigt.
    }
  }, []);

  const refresh = useCallback(async () => {
    try {
      const dir = await invoke<string>("get_ablage_dir");
      setAblageDir(dir);
      const docs = dir ? await invoke<DocumentInfo[]>("list_documents") : [];
      setDocuments(docs);
      setShowResults(false);
      setError("");
    } catch (e) {
      setError(String(e));
    }
    await refreshAiStatus();
  }, [refreshAiStatus]);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  const chooseAblageDir = async () => {
    setBusy(true);
    try {
      const selected = await open({ directory: true, multiple: false });
      if (typeof selected === "string") {
        await invoke("set_ablage_dir", { dir: selected });
      }
      await refresh();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const importDocument = async () => {
    setBusy(true);
    try {
      const selected = await open({
        multiple: false,
        filters: [
          {
            name: "Dokumente",
            extensions: ["png", "jpg", "jpeg", "tiff", "pdf", "txt", "md"],
          },
        ],
      });
      if (typeof selected === "string") {
        await invoke("import_file", { source: selected });
      }
      await refresh();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const doSearch = async (e: Event) => {
    e.preventDefault();
    if (!query.trim()) return;
    setBusy(true);
    try {
      const results = await invoke<DocumentInfo[]>("search_documents", { query });
      setDocuments(results);
      setShowResults(true);
      setError("");
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
    }
  };

  const resetSearch = () => {
    setQuery("");
    void refresh();
  };

  const saveApiKey = async () => {
    setBusy(true);
    try {
      await invoke("set_mistral_api_key", { key: apiKey });
      setApiKey("");
      setAiMessage("API-Schlüssel lokal gespeichert.");
      await refreshAiStatus();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const processQueue = async () => {
    setBusy(true);
    try {
      const message = await invoke<string>("process_ai_queue");
      setAiMessage(message);
      await refresh();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <main class="container">
      <h1>Gideon's LokDok</h1>
      <section>
        <h2>Ablage</h2>
        <p>{ablageDir || "Kein Ablageordner gewählt."}</p>
        <button onClick={chooseAblageDir} disabled={busy}>
          Ablageordner wählen
        </button>{" "}
        <button onClick={importDocument} disabled={busy || !ablageDir}>
          Datei importieren
        </button>
      </section>
      <section>
        <h2>Suche</h2>
        <form onSubmit={doSearch}>
          <input
            type="search"
            value={query}
            onInput={(e) => setQuery(e.currentTarget.value)}
            placeholder="Volltextsuche, z. B. Rechnung"
          />{" "}
          <button type="submit" disabled={busy || !ablageDir}>
            Suchen
          </button>{" "}
          {showResults && (
            <button type="button" onClick={resetSearch}>
              Alle Dokumente
            </button>
          )}
        </form>
      </section>
      <section>
        <h2>Mistral KI</h2>
        <input
          type="password"
          value={apiKey}
          onInput={(e) => setApiKey(e.currentTarget.value)}
          placeholder="Mistral API-Schlüssel"
        />{" "}
        <button onClick={saveApiKey} disabled={busy || !apiKey}>
          Schlüssel speichern
        </button>{" "}
        <button onClick={processQueue} disabled={busy}>
          KI-Queue verarbeiten
        </button>
        <p>
          Queue: {aiStatus.pending} ausstehend, {aiStatus.done} erledigt,{" "}
          {aiStatus.failed} fehlgeschlagen
          {!aiStatus.has_key && " – kein API-Schlüssel hinterlegt"}
        </p>
        {aiMessage && <p>{aiMessage}</p>}
      </section>
      {error && <p class="error">{error}</p>}
      <section>
        <h2>
          {showResults ? "Suchergebnisse" : "Dokumente"} ({documents.length})
        </h2>
        <ul>
          {documents.map((doc) => (
            <li key={doc.name}>
              {doc.name} [{doc.kind}, {doc.ocr_status}] ({doc.size} Bytes)
              {doc.tags && <div>Tags: {doc.tags}</div>}
              {doc.summary && <div>{doc.summary}</div>}
            </li>
          ))}
        </ul>
      </section>
    </main>
  );
}
