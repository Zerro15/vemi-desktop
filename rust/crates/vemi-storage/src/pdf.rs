use std::{fs::File, io::Read, path::Path};
use vemi_core::model::{Material, PdfTextStatus};

const MAX_PDF_EXTRACTION_INPUT: usize = 8 * 1024 * 1024;
const MAX_PDF_EXTRACTION_PAGES: usize = 200;

pub(crate) fn extract(material: &mut Material, bytes: &[u8]) {
    material.extracted_text.clear();
    if bytes.len() > MAX_PDF_EXTRACTION_INPUT {
        material.pdf_text_status = PdfTextStatus::SkippedLarge;
        return;
    }

    let document = std::panic::catch_unwind(|| lopdf::Document::load_mem(bytes));
    let document = match document {
        Ok(Ok(document)) => document,
        Ok(Err(_)) | Err(_) => {
            material.pdf_text_status = PdfTextStatus::Failed;
            return;
        }
    };
    if document.is_encrypted() {
        material.pdf_text_status = PdfTextStatus::Failed;
        return;
    }
    let page_count =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| document.get_pages().len()));
    if !matches!(page_count, Ok(count) if count <= MAX_PDF_EXTRACTION_PAGES) {
        material.pdf_text_status = PdfTextStatus::SkippedLarge;
        return;
    }

    let result = std::panic::catch_unwind(|| pdf_extract::extract_text_from_mem(bytes));
    match result {
        Ok(Ok(text)) if text.len() <= vemi_core::model::MAX_TEXT => {
            let text = text
                .chars()
                .filter(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'))
                .collect::<String>();
            if text.trim().is_empty() {
                material.pdf_text_status = PdfTextStatus::NoText;
            } else {
                material.extracted_text = text;
                material.pdf_text_status = PdfTextStatus::Extracted;
            }
        }
        Ok(Ok(_)) => material.pdf_text_status = PdfTextStatus::SkippedLarge,
        Ok(Err(_)) | Err(_) => material.pdf_text_status = PdfTextStatus::Failed,
    }
}

pub(crate) fn extract_file(material: &mut Material, path: &Path) {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(_) => {
            material.pdf_text_status = PdfTextStatus::Failed;
            return;
        }
    };
    let mut bytes = Vec::new();
    if file
        .by_ref()
        .take((MAX_PDF_EXTRACTION_INPUT + 1) as u64)
        .read_to_end(&mut bytes)
        .is_err()
    {
        material.pdf_text_status = PdfTextStatus::Failed;
        return;
    }
    extract(material, &bytes);
}
