# Gideon's LokDok – Konzept

Stand: 2026-12-28
Status: Planungsphase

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
- Option später: locals Modell (z. B. über Ollama/LM Studio), damit auch die KI
  vollständig offline arbeitet. Offene Entscheidung, siehe Abschnitt 6.

### 3.4 Diagnosefunktion

- Selbsttest: Ablagepfade und Berechtigungen, Datenbankzugriff, Indexzustand,
  KI-Verbindung und Queue-Status.
- Protokolldatei (Log) und Export eines Diagnoseberichts zur Fehleranalyse.
### 3.5 Ergänzend empfohlen (fehlte in der Erstfassung)

- Backup- und Exportfunktionen (Dateien + Metadaten).
- PDF/A-Archivierungsoption für langfristige Ablage.
- Windows-Installer und automatisierte Tests.

## 4. Technologieempfehlung

Entscheidungskriterium: Geschwindigkeit und Performance haben hohe Priorität,
Zielplattform ist Windows, alles lokal.

### Empfehlung: Rust + Tauri 2

- **Rust** als Systemsprache: sehr hohe Performance, speichersicher, geringer
  Ressourcenverbrauch.
- **Tauri 2** für die Desktop-App: Rust-Backend, Frontend im System-Webview
  (unter Windows WebView2). Aktuelle stabile Version: **2.13.1** (2026-12-12);
  Version 3 liegt nur als Alpha vor. Mindest-Rust-Version (MSRV): **1.90**.
  Quelle: Context7/Tauri-Dokumentation, abgerufen 2026-12-28.
- **SQLite** als lokale Embedded-Datenbank für Metadaten, Suchindex und KI-Queue.
- Frontend schlank halten (TypeScript mit einem schlanken Framework oder
  schlichtes HTML/JS); Framework-Festlegung folgt in der Implementierungsphase.

### Alternative: C# / .NET

- **.NET 10 (LTS)** ist die aktuelle Langzeit-Support-Version (Support bis
  2028-11-14); .NET 11 ist die aktuelle STS-Version. Quelle: Context7/.NET-
  Dokumentation, abgerufen 2026-12-28.
- Sehr gute Windows-Integration und gute Performance, aber größerer
  Speicherfußabdruck und größeres Deployment-Paket als Rust + Tauri.
- Sinnvoll, wenn schnelle Entwicklung und Windows-Nähe wichtiger sind als der
  letzte Performance-Vorteil.

**Entscheidungsvorschlag:** Rust + Tauri 2 wegen des Performance-Fokus. Die
Alternative .NET 10 bleibt als Fallback dokumentiert.

## 5. Architekturüberblick (Zielbild)

Module des Programms:

| Modul | Aufgabe |
| --- | --- |
| Import | Aufnehmen von Bild-, PDF- und Textdateien (Drag & Drop, Watchfolder) |
| OCR | Texterkennung für Bilder und Scans |
| Index / Suche | Metadaten, Volltextindex, Tags |
| Storage / Ablage | Verwalten der selbstbestimmt gewählten Ablageorte |
| KI-Queue | Persistente Offline-Queue für Mistral-API-Aufgaben mit Retries |
| Diagnose | Selbsttest, Logging, Diagnosebericht-Export |

## 6. Offene Entscheidungen

1. OCR-Engine: z. B. Tesseract (lokal, bewährt) – Empfehlung, noch zu bestätigen.
2. Locales KI-Modell für vollständige Offline-KI: ja/nein (Option über Ollama/LM Studio).
3. Frontend-Framework innerhalb von Tauri.
4. Installer-Format für Windows (z. B. NSIS oder Tauri-eigenes Bundling).
5. Umfang des MVP: Welche der Funktionen aus Abschnitt 3.5 gehören in die erste Version?

## 7. Roadmap

1. **Phase 1 (aktiv)**: Konzept und Dokumentation.
2. **Phase 2**: Projektgerüst, Wahl der offenen Entscheidungen, Basis-Import und Ablage.
3. **Phase 3**: OCR, Index und Volltextsuche.
4. **Phase 4**: Mistral-Anbindung mit Offline-Queue.
5. **Phase 5**: Diagnosefunktion, Tests, Windows-Installer.
