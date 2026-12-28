# Gideon's LokDok – Konzept

Stand: 2026-12-28
Status: Planungsphase – Technologie- und Umfangsentscheidungen getroffen

## 1. Übersicht

Gideon's LokDok ist ein lokales Dokumentenmanagement-Programm für den Windows PC.
Das Vorbild sind Funktionen von Paperless (Import, OCR, Verschlagwortung, Suche),
die Ablage und die Datenhaltung liegen jedoch vollständig in Selbstbestimmung des
Benutzers auf dem eigenen Rechner.

## 2. Ziele und Prinzipien

1. **Lokal first**: Dokumente, Suchindex und Metadaten verbleiben auf dem lokalen
   Datenträger. Keine Cloud-Speicherung ohne ausdrücklichen Wunsch.
2. **Selbstbestimmte Ablage**: Der Benutzer wählt Ablageort und Ordnerstruktur.
   Das Programm verwaltet Verweise und Metadaten, nicht die alleinige Wahrheit
   über die Dateien.
3. **Offline-fähig**: Alle Kernfunktionen funktionieren ohne Internet. KI-Aufgaben,
   die Internet benötigen, werden in eine persistente Queue eingesetzt und bei
   wieder verfügbarer Verbindung automatisch abgearbeitet.
4. **Performance**: Schnelle Import-, Indexierungs- und Suchvorgänge; kleiner
   Ressourcenverbrauch.
5. **Diagnose**: Bei Problemen liefert das Programm Hinweise und Protokolle.

## 3. Funktionsumfang

### 3.1 Import

- Import von Bilddateien (PNG, JPG, TIFF u. a.), PDF- und Textdateien (TXT, MD u. a.).
- Drag & Drop sowie wahlweise Watchfolder („Inbox"), wie bei Paperless.
- OCR (Texterkennung) für Bilder und Scans, damit Inhalte volltextdurchsuchbar werden.
- **OCR-Engine: Tesseract (lokal)** – Entscheidung vom 2026-12-28.

### 3.2 Verwaltung und Suche

- Volltextsuche über importierte Inhalte.
- Tags, Metadaten und Ablageverweise.
- Der Ablageort bleibt frei wählbar; das Programm erzwingt keine fremde Struktur.

### 3.3 Mistral KI-Anbindung

- Automatische Verschlagwortung, Klassifikation und Zusammenfassung von Dokumenten
  über die Mistral API.
- **Offline-Queue**: KI-Aufgaben werden persistent lokal gespeichert (Status:
  ausstehend, läuft, erledigt, fehlgeschlagen). Bei fehlender Internetverbindung
  werden sie später mit Wiederholungsversuchen (Retries) abgearbeitet.
- API-Schlüssel lokal und geschützt speichern.
- **Kein lokales KI-Modell** (Entscheidung vom 2026-12-28): Offline-Verfügbarkeit
  erfolgt ausschließlich über die Queue – die KI-Verarbeitung selbst benötigt
  Internet.

### 3.4 Diagnosefunktion

- Selbsttest: Ablagepfade und Berechtigungen, Datenbankzugriff, Indexzustand,
  KI-Verbindung und Queue-Status.
- Protokolldatei (Log) und Export eines Diagnoseberichts zur Fehleranalyse.

### 3.5 Beschlossene Erweiterungen (Entscheidung vom 2026-12-28)

- **PDF/A-Archivierungsoption** für langfristige Ablage.
- **Windows-Installer** und **automatisierte Tests** sind fester Bestandteil des Projekts.

## 4. Technologieempfehlung

Entscheidungskriterium: Geschwindigkeit und Performance haben hohe Priorität,
Zielplattform ist Windows, alles lokal.

### Stack: Rust + Tauri 2 + Preact

- **Rust** als Systemsprache: sehr hohe Performance, speichersicher, geringer
  Ressourcenverbrauch.
- **Tauri 2** für die Desktop-App: Rust-Backend, Frontend im System-Webview
  (unter Windows WebView2). Aktuelle stabile Version: **2.13.1** (2026-12-12);
  Version 3 liegt nur als Alpha vor. Mindest-Rust-Version (MSRV): **1.90**.
  Quelle: Context7/Tauri-Dokumentation, abgerufen 2026-12-28.
- **Frontend: Preact mit TypeScript** – Entscheidung vom 2026-12-28. Schlankes
  Framework (~3 kB) mit React-artiger API; von Tauri über `create-tauri-app`
  unterstützt.
- **SQLite** als lokale Embedded-Datenbank für Metadaten, Suchindex und KI-Queue.
- **Installer: Tauri-eigenes Bundling mit NSIS** – Entscheidung vom 2026-12-28.
  `tauri build` erzeugt direkt eine Windows-Setup.exe, ohne zusätzliche Tools.
  WiX/MSI wurde nicht gewählt.

### Alternative: C# / .NET

- **.NET 10 (LTS)** ist die aktuelle Langzeit-Support-Version (Support bis
  2028-11-14); .NET 11 ist die aktuelle STS-Version. Quelle: Context7/.NET-
  Dokumentation, abgerufen 2026-12-28.
- Sehr gute Windows-Integration und gute Performance, aber größerer
  Speicherfußabdruck und größeres Deployment-Paket als Rust + Tauri.
- Sinnvoll, wenn schnelle Entwicklung und Windows-Nähe wichtiger sind als der
  letzte Performance-Vorteil.

**Entscheidung:** Rust + Tauri 2 + Preact wegen des Performance-Fokus.

## 5. Architekturüberblick (Zielbild)

Module des Programms:

| Modul | Aufgabe |
| --- | --- |
| Import | Aufnehmen von Bild-, PDF- und Textdateien (Drag & Drop, Watchfolder) |
| OCR (Tesseract) | Texterkennung für Bilder und Scans |
| Index / Suche | Metadaten, Volltextindex, Tags |
| Storage / Ablage | Verwalten der selbstbestimmt gewählten Ablageorte |
| KI-Queue | Persistente Offline-Queue für Mistral-API-Aufgaben mit Retries |
| Diagnose | Selbsttest, Logging, Diagnosebericht-Export |
| Archivierung | PDF/A-Export für langfristige Ablage |

## 6. Getroffene Entscheidungen

Stand: 2026-12-28

| Thema | Entscheidung |
| --- | --- |
| Programmiersprache / Framework | Rust + Tauri 2 |
| Frontend | Preact + TypeScript |
| OCR-Engine | Tesseract (lokal) |
| Lokales KI-Modell | Nein – Offline nur über Mistral-Queue |
| Installer-Format | Tauri-Bundling mit NSIS (setup.exe) |
| PDF/A-Archivierung | Ja |
| Windows-Installer und Tests | Ja, fester Bestandteil |

Keine offenen Richtungsentscheidungen mehr. Nächster Schritt: Implementierungs-
Phase 2 (Projektgerüst, Basis-Import und Ablage).

## 7. Roadmap

1. **Phase 1 (erledigt)**: Konzept und Dokumentation, Technologieentscheidungen.
2. **Phase 2 (in Arbeit)**: Projektgerüst (Rust + Tauri + Preact), Basis-Import und Ablage.
3. **Phase 3 (in Arbeit)**: OCR (Tesseract, Bilder), SQLite-Index (FTS5) und Volltextsuche.
   Offen: Textextraktion aus PDFs.
4. **Phase 4 (in Arbeit)**: Mistral-Anbindung mit persistenter Offline-Queue
   (Tags, Zusammenfassungen; Retries max. 3, danach „fehlgeschlagen").
5. **Phase 5 (in Arbeit)**: Diagnosefunktion (Selbsttest, Logging, Bericht-Export),
   PDF/A-Archiv-Export (PDF/A-1b via printpdf), automatisierte Tests mit CI und
   Windows-Installer (NSIS-Build via GitHub Actions).
