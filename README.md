# Gideon's LokDok

Lokales Dokumentenmanagement für Windows PC. Inspiriert von Paperless, aber mit
selbstbestimmter Ablage und ohne Cloud-Zwang.

## Kernideen

- **100 % lokal**: Dokumente, Index und Ablage bleiben auf dem eigenen PC.
- **Selbstbestimmte Ablage**: Der Ablageort und die Ordnerstruktur werden vom
  Benutzer bestimmt, nicht vom Programm erzwungen.
- **Mistral KI-Anbindung**: Automatische Verschlagwortung, Klassifikation und
  Zusammenfassungen – auch offline nutzbar über eine persistente Aufgabe-Queue,
  die bei fehlender Internetverbindung später abgearbeitet wird.
- **Import von Bild- und Textdateien**: Scans, Fotos, PDFs und Textdateien.
- **Diagnosefunktion**: Selbsttest und protokollierte Fehleranalyse bei Problemen.
- **Performance**: Schnelle Indexierung und Suche, schlanker Speicherfußabdruck.

## Dokumentation

- [Konzept und Technologieentscheidung](docs/KONZEPT.md)

## Status

Phase 4 (in Arbeit): Mistral-KI-Anbindung mit persistenter Offline-Queue
(Tags und Zusammenfassungen via `mistral-medium-latest`). Ausstehende Aufgaben
werden bei fehlender Internetverbindung gespeichert und über „KI-Queue
verarbeiten" später nachgeholt. Der API-Schlüssel wird lokal in `settings.json`
abgelegt (zusätzliche Härtung, z. B. Windows DPAPI, ist für Phase 5 geplant).

## Entwicklung

Voraussetzungen: Rust ≥ 1.90, Node.js ≥ 22, pnpm.

```bash
pnpm install          # Frontend-Dependencies
pnpm dev              # Frontend-Dev-Server
cargo tauri dev       # Desktop-App starten (im Verzeichnis src-tauri)
pnpm build            # Frontend-Build
cargo check           # Rust-Check (im Verzeichnis src-tauri)
```

Die Windows-Setup.exe wird später mit `tauri build` (NSIS-Bundling) erzeugt.
