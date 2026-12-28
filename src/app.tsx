import { useCallback, useEffect, useState } from "preact/hooks";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";

type DocumentInfo = {
  name: string;
  size: number;
  modified: number;
};

export function App() {
  const [ablageDir, setAblageDir] = useState("");
  const [documents, setDocuments] = useState<DocumentInfo[]>([]);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  const refresh = useCallback(async () => {
    try {
      const dir = await invoke<string>("get_ablage_dir");
      setAblageDir(dir);
      const docs = dir ? await invoke<DocumentInfo[]>("list_documents") : [];
      setDocuments(docs);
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
      {error && <p class="error">{error}</p>}
      <section>
        <h2>Dokumente ({documents.length})</h2>
        <ul>
          {documents.map((doc) => (
            <li key={doc.name}>
              {doc.name} ({doc.size} Bytes)
            </li>
          ))}
        </ul>
      </section>
    </main>
  );
}
