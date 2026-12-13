use std::io::{Cursor, Write};

use axum::http::header;
use axum::response::{IntoResponse, Response};

use crate::error::AppResult;

const CONTENT_TYPES: &str = r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#;
const RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#;
const WORKBOOK: &str = r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Leads" sheetId="1" r:id="rId1"/></sheets></workbook>"#;
const BOOK_RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#;

fn row<R, C>(writer: &mut impl Write, cells: R) -> std::io::Result<()>
where R: IntoIterator<Item=C>, C: AsRef<str> {
    writer.write_all(b"<row>")?;
    for cell in cells {
        let text: String = cell.as_ref().chars().filter(|ch| matches!(ch,'\t'|'\n'|'\r') || (*ch >= ' ' && *ch != '\u{fffe}' && *ch != '\u{ffff}')).take(32767).collect();
        // An inline string remains text in Excel even if it starts with '='.
        write!(writer, "<c t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>", quick_xml::escape::escape(&text))?;
    }
    writer.write_all(b"</row>")
}

fn workbook<R,C>(fields: &[&str], rows: impl IntoIterator<Item=R>) -> anyhow::Result<Vec<u8>>
where R: IntoIterator<Item=C>, C: AsRef<str> {
    let mut zip=zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options=zip::write::SimpleFileOptions::default();
    for (name,xml) in [("[Content_Types].xml",CONTENT_TYPES),("_rels/.rels",RELS),("xl/workbook.xml",WORKBOOK),("xl/_rels/workbook.xml.rels",BOOK_RELS)] {
        zip.start_file(name, options)?;
        zip.write_all(xml.as_bytes())?;
    }
    zip.start_file("xl/worksheets/sheet1.xml", options)?;
    zip.write_all(br#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>"#)?;
    row(&mut zip,fields)?;
    for item in rows { row(&mut zip,item)?; }
    zip.write_all(b"</sheetData></worksheet>")?;
    Ok(zip.finish()?.into_inner())
}

pub fn download<R,C>(filename: &str, fields: &[&str], rows: impl IntoIterator<Item=R>) -> AppResult<Response>
where R: IntoIterator<Item=C>, C: AsRef<str> {
    Ok(([(header::CONTENT_TYPE, "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet".to_owned()),
        (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{filename}\""))],workbook(fields,rows)?).into_response())
}

#[cfg(test)]
mod tests {
    use calamine::Reader;
    use super::*;
    #[test]
    fn excel_reopens_with_formula_like_values_as_text() {
        let bytes = workbook(&["name","note"], [["=1+1","a & <b>"]]).unwrap();
        let mut book = calamine::open_workbook_auto_from_rs(Cursor::new(bytes)).unwrap();
        let sheet = book.worksheet_range_at(0).unwrap().unwrap();
        assert_eq!(sheet.get((1,0)).unwrap().to_string(),"=1+1");
        assert_eq!(sheet.get((1,1)).unwrap().to_string(),"a & <b>");
    }
}
