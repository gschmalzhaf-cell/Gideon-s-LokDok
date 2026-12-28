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

Version `0.4.0`: Automatische Einrichtung von **Tesseract OCR** (inkl. Sprachpakete `deu+eng`,
lokal in LokDok verwaltet ohne System-PATH oder Admin-Rechte – automatischer Download beim
Programmstart wenn fehlend sowie 1-Klick-Steuerung in den Einstellungen & der Diagnose),
integrierte **Update-Funktion** über GitHub Releases und überarbeitete Desktop-Oberfläche.
KI-Modell: `mistral-large-4`.
Der Windows-Installer-Build (NSIS) läuft über den Workflow `windows-installer`
(manuell oder automatisch bei Tags `v*` mit direktem Upload zum GitHub Release).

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
