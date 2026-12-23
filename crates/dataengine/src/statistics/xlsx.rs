//! Cells of an `.xlsx` file: a ZIP with XML inside (ECMA-376). Only what a
//! table has: texts and numbers. Formulas give the value stored with them;
//! styles, merged cells, macros and links to other files are not looked at.

use crate::formats::FormatError;
use geosource::shapefile::{ShapeError, unzip_up_to};
use quick_xml::XmlVersion;
use quick_xml::escape::resolve_xml_entity;
use quick_xml::events::{BytesStart, Event};
use std::sync::Arc;

/// Of one part after decompression.
const PART: usize = 64 << 20;
const CELLS: usize = 2_000_000;
/// Of all texts together: every one is kept once.
const TEXT: usize = 64 << 20;
const COLUMNS: u32 = 16_384;

/// Cells of a row that have something in them, by column from 0, ascending.
#[derive(Debug, Default, PartialEq)]
pub struct Row {
    /// As the program that shows the file counts them, from 1.
    pub number: u32,
    pub cells: Vec<(u32, Arc<str>)>,
}

impl Row {
    pub fn get(&self, column: u32) -> Option<&str> {
        let at = self.cells.binary_search_by_key(&column, |c| c.0).ok()?;
        Some(&self.cells[at].1)
    }

    /// The text at a column or before it: of merged cells only the first
    /// one has it.
    pub fn over(&self, column: u32) -> Option<&str> {
        let n = self.cells.partition_point(|c| c.0 <= column);
        self.cells[..n].last().map(|c| &*c.1)
    }
}

fn bad(what: &'static str) -> FormatError {
    FormatError::Syntax {
        format: what,
        at: 0,
    }
}

fn part(file: &[u8], name: &str) -> Result<Option<String>, FormatError> {
    match unzip_up_to(file, name, PART) {
        Ok(b) => String::from_utf8(b).map(Some).map_err(|_| bad("XLSX")),
        Err(ShapeError::Missing(_)) => Ok(None),
        Err(ShapeError::TooLarge) => Err(FormatError::TooLarge),
        Err(_) => Err(bad("XLSX")),
    }
}

/// Names of elements may have a prefix, which means nothing here.
fn local(e: &str) -> &str {
    e.rsplit(':').next().unwrap_or(e)
}

fn attribute(e: &BytesStart, name: &str) -> Option<String> {
    let mut all = e.attributes();
    let mut all = all.with_checks(false).flatten();
    let a = all.find(|a| a.key.as_ref() == name)?;
    a.normalized_value(XmlVersion::Implicit1_0)
        .ok()
        .map(|v| v.into_owned())
}

/// What the readers below get: an element begins or ends, a text.
enum Step<'a> {
    Open(&'a BytesStart<'a>, &'a str),
    Close(&'a str),
    Text(&'a str),
}

fn walk(
    xml: &str,
    each: &mut dyn FnMut(Step) -> Result<(), FormatError>,
) -> Result<(), FormatError> {
    let mut r = quick_xml::Reader::from_str(xml);
    loop {
        match r.read_event().map_err(|_| bad("XLSX"))? {
            Event::Start(e) => each(Step::Open(&e, local(e.name().as_ref())))?,
            Event::Empty(e) => {
                each(Step::Open(&e, local(e.name().as_ref())))?;
                each(Step::Close(local(e.name().as_ref())))?;
            }
            Event::End(e) => each(Step::Close(local(e.name().as_ref())))?,
            Event::Text(t) => each(Step::Text(&t.xml_content(XmlVersion::Implicit1_0)))?,
            Event::CData(t) => each(Step::Text(&t))?,
            Event::GeneralRef(e) => {
                let c = e.resolve_char_ref().map_err(|_| bad("XLSX"))?;
                match (c, resolve_xml_entity(&e)) {
                    (Some(c), _) => each(Step::Text(c.encode_utf8(&mut [0; 4])))?,
                    (_, Some(s)) => each(Step::Text(s))?,
                    _ => return Err(bad("XLSX")),
                }
            }
            // Office writes none.
            Event::DocType(_) => return Err(bad("XLSX")),
            Event::Eof => return Ok(()),
            _ => {}
        }
    }
}

/// Texts the cells point to. Pronunciation hints (`rPh`) are left out.
fn shared(xml: &str) -> Result<Vec<Arc<str>>, FormatError> {
    let (mut out, mut text) = (Vec::new(), String::new());
    let (mut inside, mut hint) = (false, false);
    walk(xml, &mut |s| {
        match s {
            Step::Open(_, "si") => text.clear(),
            Step::Open(_, "t") => inside = true,
            Step::Close("t") => inside = false,
            Step::Open(_, "rPh") => hint = true,
            Step::Close("rPh") => hint = false,
            Step::Close("si") if out.len() == CELLS => return Err(FormatError::TooLarge),
            Step::Close("si") => out.push(Arc::from(text.as_str())),
            Step::Text(t) if inside && !hint => text.push_str(t),
            _ => {}
        }
        Ok(())
    })?;
    Ok(out)
}

/// `AB12` → column 27.
fn column(reference: &str) -> Option<u32> {
    let letters = reference.bytes().take_while(u8::is_ascii_uppercase);
    let mut n = 0u32;
    for b in letters.take(4) {
        n = n * 26 + u32::from(b - b'A') + 1;
    }
    (1..=COLUMNS).contains(&n).then(|| n - 1)
}

/// The part of a sheet, by its name. Spaces around it do not matter: people
/// type them by accident.
fn sheet_part(file: &[u8], name: &str) -> Result<String, FormatError> {
    let book = part(file, "xl/workbook.xml")?.ok_or(bad("XLSX"))?;
    let mut id = None;
    walk(&book, &mut |s| {
        if let Step::Open(e, "sheet") = s
            && id.is_none()
            && attribute(e, "name").is_some_and(|n| n.trim() == name.trim())
        {
            let mut all = e.attributes();
            let mut all = all.with_checks(false).flatten();
            // `r:id`, whatever the prefix is.
            id = all
                .find(|a| a.key.as_ref().ends_with(":id"))
                .map(|a| a.value.to_string());
        }
        Ok(())
    })?;
    let id = id.ok_or_else(|| FormatError::Mapping(format!("no sheet {name:?}")))?;
    let links = part(file, "xl/_rels/workbook.xml.rels")?.ok_or(bad("XLSX"))?;
    let mut target = None;
    walk(&links, &mut |s| {
        if let Step::Open(e, "Relationship") = s
            && attribute(e, "Id").as_deref() == Some(&*id)
        {
            target = attribute(e, "Target");
        }
        Ok(())
    })?;
    let target = target.ok_or(bad("XLSX"))?;
    let target = target.trim_start_matches('/');
    let path = match target.strip_prefix("xl/") {
        Some(_) => target.to_owned(),
        None => format!("xl/{target}"),
    };
    part(file, &path)?.ok_or(bad("XLSX"))
}

pub fn sheet(file: &[u8], name: &str) -> Result<Vec<Row>, FormatError> {
    if !file.starts_with(b"PK\x03\x04") {
        return Err(bad("XLSX"));
    }
    let xml = sheet_part(file, name)?;
    let shared = match part(file, "xl/sharedStrings.xml")? {
        Some(s) => shared(&s)?,
        None => Vec::new(),
    };
    let mut rows: Vec<Row> = Vec::new();
    let (mut cells, mut weight) = (0usize, 0usize);
    let (mut at, mut kind, mut text) = (0u32, String::new(), String::new());
    let (mut inside, mut next_column) = (false, 0u32);
    walk(&xml, &mut |s| {
        match s {
            Step::Open(e, "row") => {
                let next = rows.last().map_or(1, |r| r.number.saturating_add(1));
                let number = attribute(e, "r").map_or(Some(next), |n| n.parse().ok());
                let number = number.filter(|n| *n >= next).ok_or(bad("XLSX"))?;
                if rows.len() == CELLS {
                    return Err(FormatError::TooLarge);
                }
                rows.push(Row {
                    number,
                    cells: Vec::new(),
                });
                next_column = 0;
            }
            Step::Open(e, "c") => {
                at = match attribute(e, "r") {
                    Some(r) => column(&r).ok_or(bad("XLSX"))?,
                    None => next_column,
                };
                if at < next_column || at >= COLUMNS {
                    return Err(bad("XLSX"));
                }
                next_column = at + 1;
                kind = attribute(e, "t").unwrap_or_default();
                text.clear();
            }
            // `v` is the value, `t` a text written into the cell itself; `f`
            // is the formula.
            Step::Open(_, "v" | "t") => inside = true,
            Step::Close("v" | "t") => inside = false,
            Step::Text(t) if inside => text.push_str(t),
            Step::Close("c") => {
                let value = if kind == "s" {
                    let n: usize = text.trim().parse().map_err(|_| bad("XLSX"))?;
                    shared.get(n).cloned().ok_or(bad("XLSX"))?
                } else {
                    weight += text.len();
                    Arc::from(text.as_str())
                };
                text.clear();
                if kind == "e" || value.trim().is_empty() {
                    return Ok(());
                }
                cells += 1;
                if cells > CELLS || weight > TEXT {
                    return Err(FormatError::TooLarge);
                }
                let row = rows.last_mut().ok_or(bad("XLSX"))?;
                row.cells.push((at, value));
            }
            _ => {}
        }
        Ok(())
    })?;
    rows.retain(|r| !r.cells.is_empty());
    Ok(rows)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::io::Write;

    /// A stored or packed ZIP.
    pub fn zip(files: &[(&str, &[u8])], pack: bool) -> Vec<u8> {
        let (mut out, mut dir) = (Vec::new(), Vec::new());
        for (name, data) in files {
            let mut crc = flate2::Crc::new();
            crc.update(data);
            let body = if pack {
                let mut e = flate2::write::DeflateEncoder::new(Vec::new(), Default::default());
                e.write_all(data).unwrap();
                e.finish().unwrap()
            } else {
                data.to_vec()
            };
            let at = out.len() as u32;
            let mut common = Vec::new();
            common.extend(20u16.to_le_bytes());
            common.extend(0u16.to_le_bytes());
            common.extend((if pack { 8u16 } else { 0 }).to_le_bytes());
            common.extend([0; 4]);
            common.extend(crc.sum().to_le_bytes());
            common.extend((body.len() as u32).to_le_bytes());
            common.extend((data.len() as u32).to_le_bytes());
            common.extend((name.len() as u16).to_le_bytes());
            common.extend(0u16.to_le_bytes());
            out.extend(b"PK\x03\x04");
            out.extend(&common);
            out.extend(name.as_bytes());
            out.extend(body);
            dir.extend(b"PK\x01\x02");
            dir.extend(20u16.to_le_bytes());
            dir.extend(&common);
            dir.extend([0; 10]);
            dir.extend(at.to_le_bytes());
            dir.extend(name.as_bytes());
        }
        let (n, at, size) = (files.len() as u16, out.len() as u32, dir.len() as u32);
        out.extend(dir);
        out.extend(b"PK\x05\x06\0\0\0\0");
        out.extend(n.to_le_bytes());
        out.extend(n.to_le_bytes());
        out.extend(size.to_le_bytes());
        out.extend(at.to_le_bytes());
        out.extend([0; 2]);
        out
    }

    const BOOK: &str = r#"<?xml version="1.0"?><workbook xmlns:r="x"><sheets><sheet name="Метаданные" sheetId="1" r:id="rId1"/><sheet name="Показатель " sheetId="2" r:id="rId7"/></sheets></workbook>"#;
    const LINKS: &str = r#"<Relationships><Relationship Id="rId1" Target="worksheets/sheet1.xml"/><Relationship Id="rId7" Target="/xl/worksheets/sheet2.xml"/></Relationships>"#;

    /// A book with one sheet that matters, `Показатель`.
    pub fn book(sheet: &str, shared: &str) -> Vec<u8> {
        zip(
            &[
                ("xl/workbook.xml", BOOK.as_bytes()),
                ("xl/_rels/workbook.xml.rels", LINKS.as_bytes()),
                ("xl/sharedStrings.xml", shared.as_bytes()),
                ("xl/worksheets/sheet1.xml", b"<worksheet/>"),
                ("xl/worksheets/sheet2.xml", sheet.as_bytes()),
            ],
            true,
        )
    }

    /// A sheet from texts, `|` between the cells and a line for a row.
    pub fn table(text: &str) -> Vec<u8> {
        let mut xml = String::from("<worksheet><sheetData>");
        for (i, line) in text.lines().enumerate() {
            xml += &format!("<row r=\"{}\">", i + 1);
            for (j, cell) in line.split('|').enumerate() {
                let (mut n, mut letters) = (j + 1, Vec::new());
                while n > 0 {
                    letters.insert(0, char::from(b'A' + ((n - 1) % 26) as u8));
                    n = (n - 1) / 26;
                }
                let letters: String = letters.into_iter().collect();
                let cell = quick_xml::escape::escape(cell.trim());
                if !cell.is_empty() {
                    xml += &format!(
                        "<c r=\"{letters}{}\" t=\"inlineStr\"><is><t>{cell}</t></is></c>",
                        i + 1
                    );
                }
            }
            xml += "</row>";
        }
        book(&(xml + "</sheetData></worksheet>"), "<sst/>")
    }

    #[test]
    fn values_of_all_kinds() {
        let shared = r#"<sst><si><t>Абай</t></si><si><r><t>Область </t></r><r><t>Ұлытау &amp; Ко&#1084;</t></r><rPh><t>нет</t></rPh></si></sst>"#;
        let xml = r#"<x:worksheet xmlns:x="y"><x:sheetData>
            <x:row r="3"><x:c r="A3" t="s"><x:v>1</x:v></x:c><x:c r="AB3"><x:f>A1+1</x:f><x:v>4.0999999999999996</x:v></x:c><x:c r="AC3" t="e"><x:v>#REF!</x:v></x:c></x:row>
            <x:row r="4"/>
            <x:row><x:c t="s"><x:v>0</x:v></x:c><x:c t="inlineStr"><x:is><x:t>да</x:t></x:is></x:c></x:row>
        </x:sheetData></x:worksheet>"#;
        let rows = sheet(&book(xml, shared), "Показатель").unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].number, 3);
        assert_eq!(rows[0].get(0), Some("Область Ұлытау & Ком"));
        assert_eq!(rows[0].get(27), Some("4.0999999999999996"));
        assert_eq!(rows[0].get(28), None);
        assert_eq!(rows[0].over(20), Some("Область Ұлытау & Ком"));
        assert_eq!((rows[1].number, rows[1].get(1)), (5, Some("да")));
    }

    #[test]
    fn damaged_files_are_errors() {
        let good = table("a|b\nc|d");
        assert!(sheet(&good, "Показатель").is_ok());
        assert!(matches!(
            sheet(&good, "Лист1"),
            Err(FormatError::Mapping(_))
        ));
        assert!(sheet(b"", "Показатель").is_err());
        assert!(sheet(b"PK\x03\x04", "Показатель").is_err());
        // Whatever is cut or changed, it is an answer and not a panic.
        for n in 0..good.len() {
            let _ = sheet(&good[..n], "Показатель");
            let mut b = good.clone();
            b[n] ^= 0xff;
            let _ = sheet(&b, "Показатель");
        }
        for xml in [
            "<row><c r=\"B1\"/><c r=\"A1\"/></row>",
            "<row><c r=\"ZZZZ1\"><v>1</v></c></row>",
            "<row><c r=\"1\"><v>1</v></c></row>",
            "<row><c t=\"s\"><v>7</v></c></row>",
            "<row><c t=\"s\"><v>-1</v></c></row>",
            "<c><v>1</v></c>",
            "<row r=\"5\"/><row r=\"4\"/>",
            "<row r=\"99999999999\"/>",
            "<!DOCTYPE a [<!ENTITY b \"c\">]><row/>",
            "<row><c><v>&unknown;</v></c></row>",
        ] {
            assert!(sheet(&book(xml, "<sst/>"), "Показатель").is_err(), "{xml}");
        }
    }

    #[test]
    fn a_small_file_does_not_become_a_large_one() {
        // 65 MB of spaces take 64 KB in the file.
        let bomb = book(&" ".repeat(PART + 1), "<sst/>");
        assert!(bomb.len() < 200_000);
        assert!(matches!(
            sheet(&bomb, "Показатель"),
            Err(FormatError::TooLarge)
        ));
        // A long text many cells point to is there once.
        let long = "я".repeat(1 << 20);
        let cells = "<row><c t=\"s\"><v>0</v></c></row>".repeat(1000);
        let rows = sheet(
            &book(&cells, &format!("<sst><si><t>{long}</t></si></sst>")),
            "Показатель",
        )
        .unwrap();
        assert!(
            rows.iter()
                .all(|r| Arc::ptr_eq(&r.cells[0].1, &rows[0].cells[0].1))
        );
    }
}
