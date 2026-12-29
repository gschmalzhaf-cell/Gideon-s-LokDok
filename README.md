# Gideon's LokDok

Lokales Dokumentenmanagement für Windows PC. Inspiriert von Paperless, aber mit
selbstbestimmter Ablage und ohne Cloud-Zwang.

## Kernideen

- **100 % lokal**: Dokumente, Index und Ablage bleiben auf dem eigenen PC.
- **Selbstbestimmte Ablage**: Der Ablageort und die Ordnerstruktur werden vom
  Benutzer bestimmt, nicht vom Programm erzwungen.
- **Mistral KI-Anbindung (inkl. Vision)**: Automatische Extraktion strukturierter
  Dokumentdaten (Art, Thema, Firma / Absender, Adressat, Auftrags- & Rechnungsreferenz,
  Betrag, IBAN), Bildbeschreibung für Fotos ohne Text sowie Zusammenfassungen – auch
  offline nutzbar über eine persistente Aufgabe-Queue.
- **Stakeholder-Profile**: Automatisch gebündelte Übersicht je Firma oder Adressat mit
  Gesamtbetrag, Kontonummern (IBAN mit 1-Klick-Kopie), Aufträgen, Rechnungen und
  zugehörigen Dokumenten.
- **Import aller Dateiformate & Vollständiges PDF-OCR**: Scans, Fotos, digitale &
  gescannte PDFs (eingebetteter Text, lokale Extraktion eingebetteter Scan-Bilder +
  Windows-PDF-Seiten-Rendering mit Tesseract OCR `deu+eng` sowie automatischer
  `mistral-ocr-latest` Fallback), Textdateien sowie beliebige weitere Formate –
  unbekannte Formate werden sofort getaggt und im Diagnose-**Format-Protokoll** erfasst.
- **Diagnosefunktion**: Selbsttest, Format-Protokoll und protokollierte Fehleranalyse.
- **Performance**: Schnelle FTS5-Indexierung und Facetten-Filterung, schlanker Speicherfußabdruck.

## Dokumentation

- [Konzept und Technologieentscheidung](docs/KONZEPT.md)

## Status

Version `0.7.0`: **Vollständiges PDF-OCR** (4-stufige Pipeline aus eingebetteter
PDF-Textextraktion, direkter Extraktion eingebetteter Scan-Bilder + Tesseract OCR,
Windows-nativer PDF-Seiten-Rendering-Fallback via WinRT `PdfDocument` sowie automatischem
**Mistral OCR** `mistral-ocr-latest` Sicherheitsnetz in der KI-Queue) inkl. 1-Klick-Nachverarbeitung
bereits importierter PDFs im Detail-Inspektor und in den Einstellungen. Weiterhin enthalten:
**Import aller Dateiformate** mit Basis-Tagging & **Format-Protokoll**, **Mistral KI Vision**
für Fotos/Bilder ohne Text, strukturierte Dokumentdaten (Art, Thema, Firma, Adressat,
Auftrags-/Rechnungsreferenz, Betrag, IBAN, Datum) inkl. **Facetten-Filterung**, die Ansicht
**„Stakeholder“**, eingebauter **Dokumenten-Betrachter**, 1-Klick-**Diagnoseprotokoll**,
automatische **Tesseract-OCR-Einrichtung** (`deu+eng`) und integrierte **Update-Funktion**
über GitHub Releases.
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
