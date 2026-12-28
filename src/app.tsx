import { useCallback, useEffect, useState } from "preact/hooks";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";

type DocumentInfo = {
  name: string;
  size: number;
  modified: number;
  kind: string;
  ocr_status: string;
};

export function App() {
  const [ablageDir, setAblageDir] = useState("");
  const [documents, setDocuments] = useState<DocumentInfo[]>([]);
  const [query, setQuery] = useState("");
  const [showResults, setShowResults] = useState(false);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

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
  }, []);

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
      {error && <p class="error">{error}</p>}
      <section>
        <h2>
          {showResults ? "Suchergebnisse" : "Dokumente"} ({documents.length})
        </h2>
        <ul>
          {documents.map((doc) => (
            <li key={doc.name}>
              {doc.name} [{doc.kind}, {doc.ocr_status}] ({doc.size} Bytes)
            </li>
          ))}
        </ul>
      </section>
    </main>
  );
}
