use std::io::{Cursor, Write};
use std::path::PathBuf;

use craft_wordmodel::props::{Border, BorderStyle, Borders, CellProps, TableProps};
use craft_wordmodel::{Block, Cell, CharProps, Document as WordDocument, Paragraph, Row, Table};
use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

use crate::paths::plain_path;
use crate::CoreError;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportReport {
    pub format: String,
    pub output_path: String,
    pub size_bytes: usize,
    pub tables_exported: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EpubChapter {
    pub title: String,
    pub text: String,
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

fn parse_markdown_tables(text: &str) -> Vec<Vec<Vec<String>>> {
    let mut tables = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0usize;
    while i < lines.len() {
        let line = lines[i].trim();
        if line.starts_with('|') && line.ends_with('|') && i + 1 < lines.len() {
            let sep = lines[i + 1].trim();
            if sep.starts_with('|') && sep.contains('-') {
                let mut rows = Vec::new();
                rows.push(
                    line.trim_matches('|')
                        .split('|')
                        .map(|c| c.trim().to_string())
                        .collect(),
                );
                i += 2;
                while i < lines.len() {
                    let rl = lines[i].trim();
                    if !(rl.starts_with('|') && rl.ends_with('|')) {
                        break;
                    }
                    rows.push(
                        rl.trim_matches('|')
                            .split('|')
                            .map(|c| c.trim().to_string())
                            .collect(),
                    );
                    i += 1;
                }
                tables.push(rows);
                continue;
            }
        }
        i += 1;
    }
    tables
}

fn write_zip_entry(
    zip: &mut ZipWriter<&mut Cursor<Vec<u8>>>,
    name: &str,
    content: &str,
) -> Result<(), CoreError> {
    let opts = SimpleFileOptions::default();
    zip.start_file(name, opts)
        .map_err(|e| CoreError::Processing(format!("zip start_file '{name}' failed: {e}")))?;
    zip.write_all(content.as_bytes())
        .map_err(|e| CoreError::Processing(format!("zip write '{name}' failed: {e}")))?;
    Ok(())
}

fn check_out_path(raw: &str) -> Result<PathBuf, CoreError> {
    let out = PathBuf::from(plain_path(raw, "output_path")?);
    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| CoreError::Processing(format!("failed creating export dir: {e}")))?;
        }
    }
    Ok(out)
}

fn push_word_table(doc: &mut WordDocument, raw_rows: &[Vec<String>]) {
    let col_count = raw_rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
    let col_w = (468.0_f32 / col_count as f32).max(40.0);
    let grid = vec![col_w; col_count];
    let rule = Some(Border {
        style: BorderStyle::Single,
        width: 0.5,
        color: None,
        space: 0.0,
    });
    let props = TableProps {
        borders: Some(Borders {
            top: rule,
            left: rule,
            bottom: rule,
            right: rule,
            between: rule,
            inside_v: rule,
        }),
        ..TableProps::default()
    };
    let rows: Vec<Row> = raw_rows
        .iter()
        .enumerate()
        .map(|(r_idx, row)| {
            let mut cells = Vec::with_capacity(col_count);
            for c_idx in 0..col_count {
                let cell_text = row.get(c_idx).map_or("", String::as_str);
                let mut p = Paragraph::new();
                let cprops = CharProps {
                    bold: (r_idx == 0).then_some(true),
                    ..CharProps::default()
                };
                p.push_text(cell_text, &cprops);
                cells.push(Cell {
                    props: CellProps {
                        width: Some(col_w),
                        span: 1,
                        ..CellProps::default()
                    },
                    blocks: vec![craft_wordmodel::para_block(p)],
                    ..Default::default()
                });
            }
            Row {
                cells,
                ..Default::default()
            }
        })
        .collect();
    doc.body.push(std::sync::Arc::new(Block::Table(Table {
        props,
        grid,
        rows,
        ..Default::default()
    })));
}

/// Parse a standalone numeric cell (integer, US decimal, or European decimal) into
/// canonical Excel `<v>` numeric text. Rejects postal codes with leading zeros, dates,
/// and strings containing letters or currency symbols.
fn parse_numeric_cell(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let (sign, body) = if let Some(rest) = s.strip_prefix('-') {
        ("-", rest)
    } else if let Some(rest) = s.strip_prefix('+') {
        ("", rest)
    } else {
        ("", s)
    };
    if body.is_empty()
        || !body
            .chars()
            .all(|c| c.is_ascii_digit() || c == '.' || c == ',')
    {
        return None;
    }
    let dots = body.matches('.').count();
    let commas = body.matches(',').count();
    let normalized = match (dots, commas) {
        (0, 0) => {
            if body.len() > 1 && body.starts_with('0') {
                return None;
            }
            body.to_string()
        }
        (1, 0) => {
            let (int_p, frac_p) = body.split_once('.')?;
            if int_p.is_empty() || frac_p.is_empty() || (int_p.len() > 1 && int_p.starts_with('0'))
            {
                return None;
            }
            format!("{int_p}.{frac_p}")
        }
        (0, 1) => {
            let (int_p, frac_p) = body.split_once(',')?;
            if int_p.is_empty() || frac_p.is_empty() || (int_p.len() > 1 && int_p.starts_with('0'))
            {
                return None;
            }
            format!("{int_p}.{frac_p}")
        }
        _ => {
            let last_dot = body.rfind('.');
            let last_comma = body.rfind(',');
            let (sep, dec) = match (last_dot, last_comma) {
                (Some(d), Some(c)) if c > d => ('.', ','),
                (Some(d), Some(c)) if d > c => (',', '.'),
                _ => return None,
            };
            let (int_part, frac_part) = body.rsplit_once(dec)?;
            if frac_part.is_empty() || frac_part.contains(sep) {
                return None;
            }
            let groups: Vec<&str> = int_part.split(sep).collect();
            if groups.len() < 2
                || groups[0].is_empty()
                || groups[0].len() > 3
                || (groups[0].len() > 1 && groups[0].starts_with('0'))
                || groups[1..].iter().any(|g| g.len() != 3)
            {
                return None;
            }
            format!("{}.{frac_part}", groups.concat())
        }
    };
    let full = format!("{sign}{normalized}");
    full.parse::<f64>().ok().filter(|v| v.is_finite())?;
    Some(full)
}

fn build_word_document(text: &str, title: Option<&str>) -> (WordDocument, usize) {
    let mut doc = WordDocument::default();

    let push_para = |doc: &mut WordDocument, content: &str, size: Option<f32>, bold: bool| {
        let mut p = Paragraph::new();
        let props = CharProps {
            size,
            bold: bold.then_some(true),
            ..CharProps::default()
        };
        p.push_text(content, &props);
        doc.body.push(craft_wordmodel::para_block(p));
    };

    if let Some(t) = title.map(str::trim).filter(|s| !s.is_empty()) {
        doc.core.title = t.to_string();
        push_para(&mut doc, t, Some(16.0), true);
    }

    let mut tables_exported = 0usize;
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0usize;
    while i < lines.len() {
        let s = lines[i].trim();
        if s.is_empty() {
            i += 1;
            continue;
        }
        if s.starts_with('|') && s.ends_with('|') && i + 1 < lines.len() {
            let sep = lines[i + 1].trim();
            if sep.starts_with('|') && sep.contains('-') {
                let mut raw_rows: Vec<Vec<String>> = vec![s
                    .trim_matches('|')
                    .split('|')
                    .map(|c| c.trim().to_string())
                    .collect()];
                i += 2;
                while i < lines.len() {
                    let rl = lines[i].trim();
                    if !(rl.starts_with('|') && rl.ends_with('|')) {
                        break;
                    }
                    raw_rows.push(
                        rl.trim_matches('|')
                            .split('|')
                            .map(|c| c.trim().to_string())
                            .collect(),
                    );
                    i += 1;
                }
                tables_exported += 1;
                push_word_table(&mut doc, &raw_rows);
                continue;
            }
        }
        if lines[i].contains('\t') && i + 1 < lines.len() && lines[i + 1].contains('\t') {
            let mut raw_rows: Vec<Vec<String>> = Vec::new();
            while i < lines.len() && lines[i].contains('\t') {
                raw_rows.push(
                    lines[i]
                        .trim_end()
                        .split('\t')
                        .map(|c| c.trim().to_string())
                        .collect(),
                );
                i += 1;
            }
            tables_exported += 1;
            push_word_table(&mut doc, &raw_rows);
            continue;
        }
        if let Some(h) = s.strip_prefix("### ") {
            push_para(&mut doc, h.trim(), Some(12.0), true);
        } else if let Some(h) = s.strip_prefix("## ") {
            push_para(&mut doc, h.trim(), Some(13.0), true);
        } else if let Some(h) = s.strip_prefix("# ") {
            push_para(&mut doc, h.trim(), Some(14.0), true);
        } else {
            let line = lines[i].trim_end().trim_start_matches(' ');
            push_para(&mut doc, line, Some(11.0), false);
        }
        i += 1;
    }

    (doc, tables_exported)
}

pub fn export_docx(
    text: &str,
    output_path: &str,
    title: Option<&str>,
) -> Result<ExportReport, CoreError> {
    let out = check_out_path(output_path)?;
    craft_docx::set_application_name("OCRCraft");
    let (doc, tables_exported) = build_word_document(text, title);

    let bytes = craft_docx::write(&doc)
        .map_err(|e| CoreError::Processing(format!("craft-docx write failed: {e:?}")))?;
    std::fs::write(&out, &bytes)
        .map_err(|e| CoreError::Processing(format!("docx write failed: {e}")))?;

    Ok(ExportReport {
        format: "docx".to_string(),
        output_path: out.to_string_lossy().into_owned(),
        size_bytes: bytes.len(),
        tables_exported,
    })
}

pub fn export_rtf(
    text: &str,
    output_path: &str,
    title: Option<&str>,
) -> Result<ExportReport, CoreError> {
    let out = check_out_path(output_path)?;
    let (doc, tables_exported) = build_word_document(text, title);
    let rtf = craft_rtf::doc::export_with_generator(&doc, "OCRCraft");
    let bytes = rtf.as_bytes();
    std::fs::write(&out, bytes)
        .map_err(|e| CoreError::Processing(format!("rtf write failed: {e}")))?;

    Ok(ExportReport {
        format: "rtf".to_string(),
        output_path: out.to_string_lossy().into_owned(),
        size_bytes: bytes.len(),
        tables_exported,
    })
}

fn col_letter(idx: usize) -> String {
    let mut n = idx + 1;
    let mut s = String::new();
    while n > 0 {
        let rem = (n - 1) % 26;
        s.insert(0, (b'A' + rem as u8) as char);
        n = (n - 1) / 26;
    }
    s
}

pub fn export_xlsx(text: &str, output_path: &str) -> Result<ExportReport, CoreError> {
    let out = check_out_path(output_path)?;
    let tables = parse_markdown_tables(text);

    let sheet_tables: Vec<(String, Vec<Vec<String>>)> = if !tables.is_empty() {
        tables
            .iter()
            .enumerate()
            .map(|(i, t)| (format!("Table {}", i + 1), t.clone()))
            .collect()
    } else {
        let mut r = vec![vec!["Line".to_string(), "Content".to_string()]];
        for (idx, line) in text.lines().filter(|l| !l.trim().is_empty()).enumerate() {
            // Cells of a table row are separated by tabs; an empty first cell keeps its place.
            let cells = line.trim_end().split('\t').map(|c| c.trim().to_string());
            r.push(
                std::iter::once((idx + 1).to_string())
                    .chain(cells)
                    .collect(),
            );
        }
        vec![("OCR Data".to_string(), r)]
    };

    let mut sheets_xml = String::new();
    let mut wb_rels_entries = String::new();
    let mut ct_overrides = String::new();
    let mut worksheet_files: Vec<(String, String)> = Vec::with_capacity(sheet_tables.len());

    for (idx, (sheet_name, rows)) in sheet_tables.iter().enumerate() {
        let num = idx + 1;
        sheets_xml.push_str(&format!(
            "<sheet name=\"{}\" sheetId=\"{num}\" r:id=\"rId{num}\"/>",
            xml_escape(sheet_name)
        ));
        wb_rels_entries.push_str(&format!(
            "  <Relationship Id=\"rId{num}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet{num}.xml\"/>\n"
        ));
        ct_overrides.push_str(&format!(
            "  <Override PartName=\"/xl/worksheets/sheet{num}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>\n"
        ));

        let mut sheet_rows = String::new();
        for (r_idx, row) in rows.iter().enumerate() {
            let row_num = r_idx + 1;
            sheet_rows.push_str(&format!("<row r=\"{row_num}\">"));
            for (c_idx, cell) in row.iter().enumerate() {
                let cell_ref = format!("{}{row_num}", col_letter(c_idx));
                if let Some(num) = parse_numeric_cell(cell) {
                    sheet_rows.push_str(&format!("<c r=\"{cell_ref}\"><v>{num}</v></c>"));
                } else {
                    sheet_rows.push_str(&format!(
                        "<c r=\"{cell_ref}\" t=\"inlineStr\"><is><t>{}</t></is></c>",
                        xml_escape(cell)
                    ));
                }
            }
            sheet_rows.push_str("</row>");
        }
        let sheet_xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
             <worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetData>{sheet_rows}</sheetData></worksheet>"
        );
        worksheet_files.push((format!("xl/worksheets/sheet{num}.xml"), sheet_xml));
    }

    let workbook_xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">\n\
           <sheets>{sheets_xml}</sheets>\n\
         </workbook>"
    );

    let wb_rels = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\n\
         {wb_rels_entries}</Relationships>"
    );

    let content_types = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\n\
           <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\n\
           <Default Extension=\"xml\" ContentType=\"application/xml\"/>\n\
           <Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>\n\
         {ct_overrides}</Types>"
    );

    let root_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"#;

    let mut buf = Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut buf);
        write_zip_entry(&mut zip, "[Content_Types].xml", &content_types)?;
        write_zip_entry(&mut zip, "_rels/.rels", root_rels)?;
        write_zip_entry(&mut zip, "xl/workbook.xml", &workbook_xml)?;
        write_zip_entry(&mut zip, "xl/_rels/workbook.xml.rels", &wb_rels)?;
        for (path, xml) in &worksheet_files {
            write_zip_entry(&mut zip, path, xml)?;
        }
        zip.finish()
            .map_err(|e| CoreError::Processing(format!("xlsx zip finish failed: {e}")))?;
    }

    let bytes = buf.into_inner();
    std::fs::write(&out, &bytes)
        .map_err(|e| CoreError::Processing(format!("xlsx write failed: {e}")))?;

    Ok(ExportReport {
        format: "xlsx".to_string(),
        output_path: out.to_string_lossy().into_owned(),
        size_bytes: bytes.len(),
        tables_exported: tables.len(),
    })
}

pub fn export_epub(
    title: &str,
    author: &str,
    chapters: &[EpubChapter],
    output_path: &str,
) -> Result<ExportReport, CoreError> {
    let out = check_out_path(output_path)?;
    if chapters.is_empty() {
        return Err(CoreError::InvalidParameter(
            "at least one chapter is required to build an EPUB".to_string(),
        ));
    }
    let book_title = if title.trim().is_empty() {
        "Untitled Book"
    } else {
        title.trim()
    };
    let book_author = if author.trim().is_empty() {
        "Unknown Author"
    } else {
        author.trim()
    };

    let container_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>"#;

    let mut manifest_items = String::from(
        "    <item id=\"nav\" href=\"nav.xhtml\" media-type=\"application/xhtml+xml\" properties=\"nav\"/>\n",
    );
    let mut spine_items = String::new();
    let mut nav_links = String::new();
    let mut chapter_files: Vec<(String, String)> = Vec::with_capacity(chapters.len());

    for (idx, ch) in chapters.iter().enumerate() {
        let num = idx + 1;
        let href = format!("ch{num:03}.xhtml");
        let ch_title = if ch.title.trim().is_empty() {
            format!("Chapter {num}")
        } else {
            ch.title.trim().to_string()
        };
        manifest_items.push_str(&format!(
            "    <item id=\"ch{num}\" href=\"{href}\" media-type=\"application/xhtml+xml\"/>\n"
        ));
        spine_items.push_str(&format!("    <itemref idref=\"ch{num}\"/>\n"));
        nav_links.push_str(&format!(
            "      <li><a href=\"{href}\">{}</a></li>\n",
            xml_escape(&ch_title)
        ));

        let mut paras = String::new();
        for line in ch.text.lines() {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                paras.push_str(&format!("  <p>{}</p>\n", xml_escape(trimmed)));
            }
        }
        let xhtml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE html>\n<html xmlns=\"http://www.w3.org/1999/xhtml\">\n<head><title>{t}</title></head>\n<body>\n  <h1>{t}</h1>\n{paras}</body>\n</html>",
            t = xml_escape(&ch_title)
        );
        chapter_files.push((format!("OEBPS/{href}"), xhtml));
    }

    let now = chrono::Utc::now();
    let book_uid = format!(
        "urn:ocrcraft:book:{}-{}",
        now.timestamp_nanos_opt().unwrap_or(0),
        std::process::id()
    );
    let modified = now.format("%Y-%m-%dT%H:%M:%SZ");
    let content_opf = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\" unique-identifier=\"bookid\">\n  <metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n    <dc:identifier id=\"bookid\">{book_uid}</dc:identifier>\n    <dc:title>{}</dc:title>\n    <dc:creator>{}</dc:creator>\n    <dc:language>en</dc:language>\n    <meta property=\"dcterms:modified\">{modified}</meta>\n  </metadata>\n  <manifest>\n{manifest_items}  </manifest>\n  <spine>\n{spine_items}  </spine>\n</package>",
        xml_escape(book_title),
        xml_escape(book_author)
    );

    let nav_xhtml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE html>\n<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\">\n<head><title>{}</title></head>\n<body>\n  <nav epub:type=\"toc\"><h1>Table of Contents</h1><ol>\n{nav_links}  </ol></nav>\n</body>\n</html>",
        xml_escape(book_title)
    );

    let mut buf = Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut buf);
        // EPUB spec: mimetype must be first entry, stored uncompressed
        let stored =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        zip.start_file("mimetype", stored)
            .map_err(|e| CoreError::Processing(format!("epub mimetype start failed: {e}")))?;
        zip.write_all(b"application/epub+zip")
            .map_err(|e| CoreError::Processing(format!("epub mimetype write failed: {e}")))?;

        write_zip_entry(&mut zip, "META-INF/container.xml", container_xml)?;
        write_zip_entry(&mut zip, "OEBPS/content.opf", &content_opf)?;
        write_zip_entry(&mut zip, "OEBPS/nav.xhtml", &nav_xhtml)?;
        for (path, body) in &chapter_files {
            write_zip_entry(&mut zip, path, body)?;
        }
        zip.finish()
            .map_err(|e| CoreError::Processing(format!("epub zip finish failed: {e}")))?;
    }

    let bytes = buf.into_inner();
    std::fs::write(&out, &bytes)
        .map_err(|e| CoreError::Processing(format!("epub write failed: {e}")))?;

    Ok(ExportReport {
        format: "epub".to_string(),
        output_path: out.to_string_lossy().into_owned(),
        size_bytes: bytes.len(),
        tables_exported: chapters.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn docx_and_xlsx_exports_create_valid_openxml_archives() -> Result<(), CoreError> {
        let dir = std::env::temp_dir().join(format!("ocrcraft_exp_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let md = "# Invoice\n\n## Items\n\n| Item | Price |\n|---|---|\n| Scanner | 89.00 |\n\n### Summary\n\n| Total | Currency |\n|---|---|\n| 89.00 | EUR |\n";

        let docx_p = dir.join("out.docx");
        let dx = export_docx(md, &docx_p.to_string_lossy(), Some("Invoice"))?;
        assert!(dx.size_bytes > 200);
        assert_eq!(dx.tables_exported, 2);
        let docx_bytes =
            std::fs::read(&docx_p).map_err(|e| CoreError::Processing(e.to_string()))?;
        let parsed = craft_docx::read(&docx_bytes)
            .map_err(|e| CoreError::Processing(format!("craft-docx read failed: {e:?}")))?;
        let parsed_tables = parsed
            .body
            .iter()
            .filter(|b| matches!(b.as_ref(), Block::Table(_)))
            .count();
        assert_eq!(parsed_tables, 2);

        let rtf_p = dir.join("out.rtf");
        let rt = export_rtf(md, &rtf_p.to_string_lossy(), Some("Invoice"))?;
        assert!(rt.size_bytes > 100);
        assert_eq!(rt.tables_exported, 2);
        let rtf_bytes = std::fs::read(&rtf_p).map_err(|e| CoreError::Processing(e.to_string()))?;
        let rtf_parsed = craft_rtf::doc::import(&rtf_bytes)
            .map_err(|e| CoreError::Processing(format!("craft-rtf import failed: {e:?}")))?;
        assert_eq!(rtf_parsed.core.title, "Invoice");

        let xlsx_p = dir.join("out.xlsx");
        let xl = export_xlsx(md, &xlsx_p.to_string_lossy())?;
        assert!(xl.size_bytes > 200);
        assert_eq!(xl.tables_exported, 2);
        let xlsx_bytes =
            std::fs::read(&xlsx_p).map_err(|e| CoreError::Processing(e.to_string()))?;
        let mut archive = zip::ZipArchive::new(Cursor::new(xlsx_bytes))
            .map_err(|e| CoreError::Processing(e.to_string()))?;
        assert!(archive.by_name("xl/worksheets/sheet2.xml").is_ok());

        let rows_p = dir.join("rows.xlsx").to_string_lossy().into_owned();
        export_xlsx("Chair\t3\t105,00\n\tTotal\t105,00", &rows_p)?;
        let rows = std::fs::File::open(&rows_p)
            .map_err(zip::result::ZipError::Io)
            .and_then(zip::ZipArchive::new)
            .and_then(|mut z| {
                Ok(std::io::read_to_string(
                    z.by_name("xl/worksheets/sheet1.xml")?,
                )?)
            })
            .map_err(|e| CoreError::Processing(e.to_string()))?;
        for cell in ["B2|Chair", "C3|Total"] {
            let (place, text) = cell.split_once('|').unwrap_or_default();
            let want = format!("<c r=\"{place}\" t=\"inlineStr\"><is><t>{text}</t>");
            assert!(rows.contains(&want), "{want} in {rows}");
        }
        for (place, num) in [("C2", "3"), ("D2", "105.00"), ("D3", "105.00")] {
            let want = format!("<c r=\"{place}\"><v>{num}</v></c>");
            assert!(rows.contains(&want), "{want} in {rows}");
        }

        // Tab-separated OCR rows export as real tables in Word and RTF.
        let tab_docx = dir.join("tab.docx");
        let tab_dx = export_docx(
            "Item\tQty\tPrice\nChair\t3\t105,00\n",
            &tab_docx.to_string_lossy(),
            None,
        )?;
        assert_eq!(tab_dx.tables_exported, 1);
        let tab_rtf = dir.join("tab.rtf");
        let tab_rt = export_rtf(
            "Item\tQty\tPrice\nChair\t3\t105,00\n",
            &tab_rtf.to_string_lossy(),
            None,
        )?;
        assert_eq!(tab_rt.tables_exported, 1);

        // Numeric parser preserves postal codes and dates as text.
        assert_eq!(parse_numeric_cell("1.234,56").as_deref(), Some("1234.56"));
        assert_eq!(parse_numeric_cell("1,234.56").as_deref(), Some("1234.56"));
        assert_eq!(parse_numeric_cell("01010"), None);
        assert_eq!(parse_numeric_cell("26.12.2026"), None);

        let epub_p = dir.join("book.epub");
        let ep = export_epub(
            "Test Book",
            "Sandra",
            &[EpubChapter {
                title: "Chapter 1".to_string(),
                text: "First paragraph.\nSecond paragraph.".to_string(),
            }],
            &epub_p.to_string_lossy(),
        )?;
        assert!(ep.size_bytes > 300);
        assert_eq!(ep.tables_exported, 1);

        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}
