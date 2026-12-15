//! Turns photographs into a PDF without a single extra dependency: each page is the
//! photo's JPEG stream embedded whole (the standard `DCTDecode` image encoding every
//! scanner app uses), sized to the photo's pixels at 72 dpi. Pure functions only, so the
//! tests build a PDF and its parser re-reads it without a display.

use std::io::Write;

/// What one scan photo contributes to the PDF, after the app has decoded its size.
pub struct ScanImage {
    /// The photo's exact JPEG bytes, as produced by the camera.
    pub jpeg: Vec<u8>,
    /// Pixel size of the photo.
    pub width: u32,
    pub height: u32,
}

/// Builds a PDF in memory: one page per photo, each page as large as the photo (points =
/// pixels at 72 dpi), the JPEG embedded as the page's only paint operation. Returns the
/// PDF bytes.
pub fn write_scan_pdf(images: &[ScanImage]) -> Result<Vec<u8>, String> {
    if images.is_empty() {
        return Err("There are no scanned pages to save.".to_owned());
    }
    for (index, image) in images.iter().enumerate() {
        if image.jpeg.is_empty() {
            return Err(format!("Scanned page {} has no photo bytes.", index + 1));
        }
    }

    let mut out: Vec<u8> = Vec::new();
    out.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");
    let mut offsets: Vec<usize> = Vec::new();

    // Object layout: 1 = catalogue, 2 = pages tree, then per photo i:
    //   page object   3 + 3*i, content stream  4 + 3*i, image XObject  5 + 3*i
    let kids: Vec<String> = images
        .iter()
        .enumerate()
        .map(|(i, _)| format!("{} 0 R", 3 + i * 3))
        .collect();

    // Object 1: catalogue.
    offsets.push(out.len());
    let _ = write!(out, "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
    // Object 2: pages tree.
    offsets.push(out.len());
    let _ = write!(
        out,
        "2 0 obj\n<< /Type /Pages /Kids [{}] /Count {} >>\nendobj\n",
        kids.join(" "),
        images.len()
    );

    for (index, image) in images.iter().enumerate() {
        let number = 3 + index * 3;
        let width = format_number(image.width.max(1) as f32);
        let height = format_number(image.height.max(1) as f32);

        // Page object.
        offsets.push(out.len());
        let _ = write!(
            out,
            "{number} 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width} {height}] \
             /Resources << /XObject << /Im0 {} 0 R >> >> /Contents {} 0 R >>\nendobj\n",
            number + 2,
            number + 1,
        );
        // Content stream: place the image over the whole page.
        offsets.push(out.len());
        let content = format!("q {width} 0 0 {height} 0 0 cm /Im0 Do Q");
        let _ = write!(
            out,
            "{} 0 obj\n<< /Length {} >>\nstream\n{content}\nendstream\nendobj\n",
            number + 1,
            content.len(),
        );
        // The photo itself, embedded as a DCTDecode image (its own JPEG bytes).
        offsets.push(out.len());
        let _ = write!(
            out,
            "{} 0 obj\n<< /Type /XObject /Subtype /Image /Width {} /Height {} \
             /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",
            number + 2,
            image.width.max(1),
            image.height.max(1),
            image.jpeg.len(),
        );
        out.extend_from_slice(&image.jpeg);
        let _ = write!(out, "\nendstream\nendobj\n");
    }

    // Cross-reference table and trailer.
    let xref_start = out.len();
    let _ = write!(out, "xref\n0 {}\n", offsets.len() + 1);
    let _ = write!(out, "0000000000 65535 f \n");
    for offset in &offsets {
        let _ = write!(out, "{offset:010} 00000 n \n");
    }
    let _ = write!(
        out,
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_start}\n%%EOF\n",
        offsets.len() + 1
    );

    Ok(out)
}

/// Formats a number without a trailing ".0" where the whole part is exact, so the PDF
/// text stays small and clean.
fn format_number(value: f32) -> String {
    if value.is_finite() && value.fract() == 0.0 {
        format!("{}", value as i64)
    } else {
        format!("{value:.2}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A JPEG stand-in: the two SOI/EOI markers plus enough bytes to stream. The tests
    /// check the PDF's shape, not the pixels — the phone's camera supplies the real JPEGs.
    fn fake_jpeg(width: u32, height: u32) -> ScanImage {
        let mut jpeg = vec![0xFF, 0xD8];
        jpeg.extend_from_slice(b"fake-jpeg-payload-for-tests");
        jpeg.push(0xFF);
        jpeg.push(0xD9);
        ScanImage {
            jpeg,
            width,
            height,
        }
    }

    #[test]
    fn scan_pdf_has_one_page_per_photo_and_a_valid_frame() {
        let images = vec![fake_jpeg(1240, 1754), fake_jpeg(1240, 1754)];
        let pdf = write_scan_pdf(&images).expect("write");
        assert!(pdf.starts_with(b"%PDF-1.4"));
        let text = String::from_utf8_lossy(&pdf);
        assert_eq!(text.matches("/Type /Page ").count(), 2, "one page object per photo");
        assert_eq!(text.matches("/MediaBox [0 0 1240 1754]").count(), 2);
        assert_eq!(text.matches("/Type /XObject /Subtype /Image").count(), 2);
        assert_eq!(text.matches("1240 0 0 1754 0 0 cm").count(), 2);
        assert!(text.contains("startxref"), "trailer points at the xref table");
        assert!(text.ends_with("%%EOF\n"));
    }

    #[test]
    fn scan_pdf_rejects_no_photos() {
        assert!(write_scan_pdf(&[]).is_err());
    }

    #[test]
    fn format_number_stays_clean() {
        assert_eq!(format_number(1240.0), "1240");
        assert_eq!(format_number(123.5), "123.50");
    }
}