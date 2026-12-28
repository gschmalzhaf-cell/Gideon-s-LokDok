use printpdf::*;

const FONT_BYTES: &[u8] = include_bytes!("../assets/DejaVuSans.ttf");

pub fn export_text_pdfa(title: &str, text: &str) -> Result<Vec<u8>, String> {
    let mut doc = PdfDocument::new(title);
    doc.metadata.info.conformance = PdfConformance::A1B_2005_PDF_1_4;

    let mut font_warnings = Vec::new();
    let font = ParsedFont::from_bytes(FONT_BYTES, 0, &mut font_warnings)
        .ok_or_else(|| "Schriftart konnte nicht geladen werden.".to_string())?;
    let font_id = doc.add_font(&font);

    let lines = wrap_text(text, 90);
    let lines_per_page = 40;
    let mut pages = Vec::new();
    for chunk in lines.chunks(lines_per_page) {
        let mut ops = vec![
            Op::StartTextSection,
            Op::SetTextCursor {
                pos: Point {
                    x: Mm(20.0).into(),
                    y: Mm(277.0).into(),
                },
            },
            Op::SetLineHeight { lh: Pt(16.0) },
            Op::SetFont {
                font: PdfFontHandle::External(font_id.clone()),
                size: Pt(11.0),
            },
        ];
        for line in chunk {
            ops.push(Op::ShowText {
                items: vec![TextItem::Text(line.clone())],
            });
            ops.push(Op::AddLineBreak);
        }
        ops.push(Op::EndTextSection);
        pages.push(PdfPage::new(Mm(210.0), Mm(297.0), ops));
    }
    if pages.is_empty() {
        pages.push(PdfPage::new(Mm(210.0), Mm(297.0), vec![]));
    }

    let mut warnings = Vec::new();
    let bytes = doc
        .with_pages(pages)
        .save(&PdfSaveOptions::default(), &mut warnings);
    Ok(bytes)
}

fn wrap_text(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for raw_line in text.lines() {
        let line = raw_line.trim_end();
        if line.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut current = String::new();
        for word in line.split(' ') {
            if current.len() + word.len() + 1 > width && !current.is_empty() {
                lines.push(current);
                current = String::new();
            }
            if !current.is_empty() {
                current.push(' ');
            }
            current.push_str(word);
        }
        if !current.is_empty() {
            lines.push(current);
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pdfa_export_creates_pdf() {
        let bytes = export_text_pdfa(
            "Test",
            "Rechnung über 1200 Euro\nZweiter Satz mit Umlauten: äöüß",
        )
        .unwrap();
        assert!(bytes.starts_with(b"%PDF"));
        assert!(bytes.len() > 1000);
        let mut warnings = Vec::new();
        let doc = PdfDocument::parse(&bytes, &PdfParseOptions::default(), &mut warnings)
            .expect("Exportierte PDF muss lesbar sein");
        assert!(matches!(
            doc.metadata.info.conformance,
            PdfConformance::A1B_2005_PDF_1_4
        ));
    }

    #[test]
    fn wrap_breaks_long_lines() {
        let long = "wort ".repeat(50);
        let lines = wrap_text(&long, 90);
        assert!(lines.len() > 1);
        assert!(lines.iter().all(|l| l.len() <= 90));
    }
}
