//! Text extraction, in-document search and highlight geometry.
//!
//! Text comes straight out of the same `hayro` interpreter that draws the page: a small
//! [`Device`] listens for glyph runs, records what each glyph says and where it sits on the
//! page, and stitches the glyphs back into words with spaces and line breaks.

use hayro::hayro_interpret::font::{Glyph, GlyphRun};
use hayro::hayro_interpret::util::TransformExt;
use hayro::hayro_interpret::{
    interpret_page, BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image,
    ImageDrawProps, InterpreterCache, InterpreterSettings, SoftMask,
};
use hayro::hayro_syntax::Pdf;
use hayro::kurbo::{BezPath, Point, Rect as KurboRect};

/// One page's searchable text plus the page-space box of every character.
///
/// `text`, `raw`, `folded` and `boxes` all have one entry per character so a match found in
/// `folded` (or `raw`) can be turned straight back into highlight rectangles.
#[derive(Clone, Debug, Default)]
pub struct PageText {
    pub text: String,
    /// Original characters, with runs of whitespace collapsed to one space or newline.
    pub raw: Vec<char>,
    /// Case-folded characters (and every whitespace character turned into a plain space).
    pub folded: Vec<char>,
    /// Character box `[x0, y0, x1, y1]` in PDF points (top-left origin, y down), when the
    /// character was drawn by a glyph. Inserted spaces and newlines have no box.
    pub boxes: Vec<Option<[f32; 4]>>,
}

impl PageText {
    fn push_text(&mut self, c: char, rect: Option<[f32; 4]>) {
        self.text.push(c);
        self.raw.push(c);
        self.folded.push(fold_char(c, false));
        self.boxes.push(rect);
    }

    fn push_space(&mut self) {
        match self.raw.last() {
            Some(c) if c.is_whitespace() => {}
            Some(_) => self.push_text(' ', None),
            None => {}
        }
    }

    fn push_newline(&mut self) {
        match self.raw.last() {
            Some(c) if c.is_whitespace() => {}
            Some(_) => self.push_text('\n', None),
            None => {}
        }
    }
}

/// A search result: a character range on one page and the boxes to highlight for it.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub page: usize,
    /// Character index of the first matched character in the page's text.
    pub start: usize,
    /// Character index one past the last matched character.
    pub end: usize,
    /// Merged highlight rectangles in PDF points, top-left origin.
    pub boxes: Vec<[f32; 4]>,
}

/// Normalises one character for matching. Every kind of whitespace becomes a plain space.
pub fn fold_char(c: char, case_sensitive: bool) -> char {
    if c.is_whitespace() {
        ' '
    } else if case_sensitive {
        c
    } else {
        c.to_lowercase().next().unwrap_or(c)
    }
}

/// Turns a typed query into the character sequence used for matching: trimmed, runs of
/// whitespace collapsed to single spaces and (unless matching case) lower-cased.
pub fn normalize_query(query: &str, case_sensitive: bool) -> Vec<char> {
    let mut out = Vec::new();
    let mut pending_space = false;
    for c in query.trim().chars() {
        if c.is_whitespace() {
            pending_space = true;
            continue;
        }
        if pending_space && !out.is_empty() {
            out.push(' ');
        }
        pending_space = false;
        out.push(fold_char(c, case_sensitive));
    }
    out
}

/// Extracts text and character boxes from every page of a document.
pub fn extract_document(pdf: &Pdf) -> Vec<PageText> {
    (0..pdf.pages().len())
        .map(|index| extract_page(pdf, index))
        .collect()
}

/// Extracts text and character boxes from one page (zero-based index).
pub fn extract_page(pdf: &Pdf, index: usize) -> PageText {
    let pages = pdf.pages();
    let Some(page) = pages.get(index) else {
        return PageText::default();
    };
    let (width, height) = page.render_dimensions();
    let cache = InterpreterCache::new();
    let transform = page.initial_transform(true).to_kurbo();
    let settings = InterpreterSettings::default();
    let mut ctx = Context::new(
        transform,
        KurboRect::new(0.0, 0.0, width as f64, height as f64),
        &cache,
        page.xref(),
        settings,
    );
    let mut collector = TextCollector {
        page_w: width.max(1.0),
        page_h: height.max(1.0),
        ..Default::default()
    };
    interpret_page(&page, &mut ctx, &mut collector);
    collector.page
}

struct TextCollector {
    page: PageText,
    page_w: f32,
    page_h: f32,
    last_origin: Option<Point>,
    last_end: Option<Point>,
    last_em: f32,
    last_dir: [f32; 2],
}

impl Default for TextCollector {
    fn default() -> Self {
        Self {
            page: PageText::default(),
            page_w: 1.0,
            page_h: 1.0,
            last_origin: None,
            last_end: None,
            last_em: 0.0,
            last_dir: [1.0, 0.0],
        }
    }
}

impl<'a> Device<'a> for TextCollector {
    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}

    fn push_clip_path(&mut self, _: &ClipPath) {}

    fn push_transparency_group(
        &mut self,
        _: f32,
        _: Option<SoftMask<'a>>,
        _: BlendMode,
        _: bool,
        _: bool,
    ) {
    }

    fn pop_clip(&mut self) {}

    fn pop_transparency_group(&mut self) {}

    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {}

    fn draw_glyph_run(
        &mut self,
        glyph_run: &GlyphRun<'_, 'a>,
        props: DrawProps<'a>,
        _draw_mode: &DrawMode,
    ) {
        let vertical = matches!(
            glyph_run.writing_mode(),
            hayro::hayro_interpret::hayro_cmap::WritingMode::Vertical
        );
        for glyph in glyph_run.glyphs() {
            let t = props.transform * glyph.transform();
            let origin = t * Point::ZERO;
            let em_point = t * Point::new(0.0, 1000.0);
            let em = ((em_point.x - origin.x).hypot(em_point.y - origin.y)) as f32;
            let advance_units = match &**glyph {
                Glyph::Outline(g) => g.advance_width().unwrap_or(500.0),
                Glyph::Type3(g) => g.advance_width().unwrap_or(500.0),
            }
            .max(0.0) as f64;
            let adv_point = t * Point::new(advance_units, 0.0);
            let adv = ((adv_point.x - origin.x).hypot(adv_point.y - origin.y)) as f32;
            let ox = origin.x as f32;
            let oy = origin.y as f32;

            // Text drawn entirely off the page (for example clipped overflow) is ignored.
            let on_page = ox >= -2.0
                && oy >= -2.0
                && ox <= self.page_w + 2.0
                && oy <= self.page_h + 2.0;
            if !on_page || em < 0.05 {
                continue;
            }

            let adv_dir = if adv > 1e-4 {
                [((adv_point.x - origin.x) / adv as f64) as f32, ((adv_point.y - origin.y) / adv as f64) as f32]
            } else {
                self.last_dir
            };

            // Insert spaces and line breaks by comparing this glyph's baseline with the end of
            // the previous glyph.
            if let (Some(prev_origin), Some(prev_end)) = (self.last_origin, self.last_end) {
                let prev_em = self.last_em.max(em);
                if prev_em > 0.5 {
                    let dir = self.last_dir;
                    let rel_x = ox - prev_origin.x as f32;
                    let rel_y = oy - prev_origin.y as f32;
                    let along = rel_x * dir[0] + rel_y * dir[1];
                    let cross = -rel_x * dir[1] + rel_y * dir[0];
                    let aligned = adv_dir[0] * dir[0] + adv_dir[1] * dir[1] > 0.9 || adv <= 1e-4;
                    let same_line = cross.abs() < 0.6 * prev_em && aligned;
                    if same_line {
                        let gap = (ox - prev_end.x as f32) * dir[0] + (oy - prev_end.y as f32) * dir[1];
                        // Letter-spaced headings leave gaps up to about a fifth of an em
                        // between glyphs, so only wider gaps count as word breaks.
                        if along < -0.6 * prev_em || gap < -1.5 * prev_em || gap > 0.23 * em.min(prev_em) {
                            self.page.push_space();
                        }
                    } else {
                        self.page.push_newline();
                    }
                }
            }

            // The character box: an em-height strip above the baseline, as wide as the advance.
            let box_adv = if adv > 0.05 * em { adv } else { 0.3 * em };
            let local: [(f64, f64); 4] = if vertical {
                [
                    (-500.0, -60.0),
                    (500.0, -60.0),
                    (500.0, (box_adv / em * 1000.0) as f64),
                    (-500.0, (box_adv / em * 1000.0) as f64),
                ]
            } else {
                let w_units = (box_adv / em * 1000.0) as f64;
                [(0.0, -210.0), (w_units, -210.0), (w_units, 880.0), (0.0, 880.0)]
            };
            let mut x0 = f32::MAX;
            let mut y0 = f32::MAX;
            let mut x1 = f32::MIN;
            let mut y1 = f32::MIN;
            for (lx, ly) in local {
                let p = t * Point::new(lx, ly);
                x0 = x0.min(p.x as f32);
                y0 = y0.min(p.y as f32);
                x1 = x1.max(p.x as f32);
                y1 = y1.max(p.y as f32);
            }
            let rect = if x1 > x0 && y1 > y0 {
                Some([x0, y0, x1, y1])
            } else {
                None
            };

            if let Some(text) = glyph.as_unicode() {
                let chars: Vec<char> = match text {
                    hayro::hayro_interpret::hayro_cmap::BfString::Char(c) => vec![c],
                    hayro::hayro_interpret::hayro_cmap::BfString::String(s) => s.chars().collect(),
                };
                for c in chars {
                    if c.is_whitespace() {
                        self.page.push_space();
                    } else if c.is_control() {
                        // Control characters carry no searchable text.
                    } else {
                        self.page.push_text(c, rect);
                    }
                }
            }

            self.last_origin = Some(origin);
            self.last_end = Some(Point::new(adv_point.x, adv_point.y));
            self.last_em = em;
            if adv > 1e-4 {
                self.last_dir = adv_dir;
            }
        }
    }
}

/// Finds every (non-overlapping) occurrence of `query`, walking pages in order.
pub fn find_matches(pages: &[PageText], query: &str, case_sensitive: bool) -> Vec<Hit> {
    let needle = normalize_query(query, case_sensitive);
    let mut hits = Vec::new();
    if needle.is_empty() {
        return hits;
    }
    for (page_index, page) in pages.iter().enumerate() {
        let haystack: Vec<char> = if case_sensitive {
            page.raw
                .iter()
                .map(|c| if c.is_whitespace() { ' ' } else { *c })
                .collect()
        } else {
            page.folded.clone()
        };
        if haystack.len() < needle.len() {
            continue;
        }
        let mut i = 0usize;
        while i + needle.len() <= haystack.len() {
            if haystack[i..i + needle.len()] == needle[..] {
                let end = i + needle.len();
                let boxes = highlight_boxes(page, i, end);
                hits.push(Hit {
                    page: page_index,
                    start: i,
                    end,
                    boxes,
                });
                i = end;
            } else {
                i += 1;
            }
        }
    }
    hits
}

/// Merges the character boxes of one match into a few line-shaped highlight rectangles.
pub fn highlight_boxes(page: &PageText, start: usize, end: usize) -> Vec<[f32; 4]> {
    let mut out: Vec<[f32; 4]> = Vec::new();
    let end = end.min(page.boxes.len());
    for i in start..end {
        let Some(rect) = page.boxes[i] else {
            continue;
        };
        if let Some(last) = out.last_mut() {
            let last_h = (last[3] - last[1]).max(1.0);
            let cur_h = (rect[3] - rect[1]).max(1.0);
            let min_h = last_h.min(cur_h);
            let overlap = (last[3].min(rect[3]) - last[1].max(rect[1])).max(0.0);
            let gap = rect[0] - last[2];
            let same_line = overlap > 0.55 * min_h
                && (last_h - cur_h).abs() < 0.5 * min_h.max(last_h)
                && gap > -0.6 * cur_h
                && gap < 1.1 * cur_h;
            if same_line {
                last[0] = last[0].min(rect[0]);
                last[1] = last[1].min(rect[1]);
                last[2] = last[2].max(rect[2]);
                last[3] = last[3].max(rect[3]);
                continue;
            }
        }
        out.push(rect);
    }
    out
}

/// Rotates a point given in unrotated page points into the displayed (clockwise-rotated)
/// page points, matching the rasteriser's rotation.
pub fn rotate_point(x: f32, y: f32, w: f32, h: f32, rotation: u16) -> (f32, f32) {
    match rotation % 360 {
        90 => (h - y, x),
        180 => (w - x, h - y),
        270 => (y, w - x),
        _ => (x, y),
    }
}

/// Splits a surrounding passage into (before, matched, after) pieces for a result list.
/// The pieces keep the document's original capitalisation and have whitespace tidied.
pub fn snippet(page: &PageText, start: usize, end: usize, before: usize, after: usize) -> (String, String, String) {
    let chars = &page.raw;
    let len = chars.len();
    let start = start.min(len);
    let end = end.min(len).max(start);

    let mut s0 = start.saturating_sub(before);
    if s0 > 0 {
        // Begin at the start of a word when we can.
        let mut moved = s0;
        while moved < start && !chars[moved - 1].is_whitespace() {
            moved += 1;
        }
        if moved < start {
            s0 = moved;
        }
    }
    let mut e0 = (end + after).min(len);
    if e0 < len {
        // End at the end of a word when we can.
        let mut moved = e0;
        while moved > end && !chars[moved].is_whitespace() {
            moved -= 1;
        }
        if moved > end {
            e0 = moved;
        }
    }

    let tidy = |slice: &[char]| -> String {
        let raw: String = slice
            .iter()
            .map(|c| if c.is_whitespace() { ' ' } else { *c })
            .collect();
        raw.split_whitespace().collect::<Vec<_>>().join(" ")
    };

    let before_text = tidy(&chars[s0..start]);
    let match_text = tidy(&chars[start..end]);
    let after_text = tidy(&chars[end..e0]);

    let before_text = if s0 > 0 && !before_text.is_empty() {
        format!("…{before_text}")
    } else {
        before_text
    };
    let after_text = if e0 < len && !after_text.is_empty() {
        format!("{after_text}…")
    } else {
        after_text
    };
    (before_text, match_text, after_text)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_PDF: &[u8] = include_bytes!("../assets/sample.pdf");

    fn sample_pages() -> Vec<PageText> {
        let pdf = Pdf::new(SAMPLE_PDF.to_vec()).expect("sample parses");
        extract_document(&pdf)
    }

    #[test]
    fn sample_text_is_extracted_from_every_page() {
        let pages = sample_pages();
        assert_eq!(pages.len(), 5);
        for (i, page) in pages.iter().enumerate() {
            assert!(page.text.chars().count() > 120, "page {} is too sparse: {:?}", i + 1, page.text);
            assert_eq!(page.raw.len(), page.folded.len());
            assert_eq!(page.raw.len(), page.boxes.len());
            assert!(page.boxes.iter().any(|b| b.is_some()), "page {} has no glyph boxes", i + 1);
        }
        let joined: String = pages.iter().map(|p| p.text.as_str()).collect::<Vec<_>>().join("\n");
        assert!(joined.contains("The Quiet"), "title missing: {joined}");
        assert!(joined.contains("Craft of"), "title missing: {joined}");
        assert!(joined.contains("Reading"), "title missing: {joined}");
        assert!(joined.contains("A case for slower pages"), "page 2 heading missing");
        assert!(
            pages[1].text.contains("PAPERLANE FIELD NOTES"),
            "letter-spaced running header was split: {:?}",
            pages[1].text
        );
        assert!(
            pages[1].text.contains("Attention is the rarest and purest"),
            "quote was not joined into words: {:?}",
            pages[1].text
        );
        assert!(joined.contains("Five ways to read deeply"), "page 3 heading missing");
        assert!(
            joined.contains("Attention is the rarest and purest") && joined.contains("form of generosity."),
            "quote missing"
        );
    }

    #[test]
    fn words_are_rejoined_with_spaces() {
        let pages = sample_pages();
        for page in &pages {
            assert!(!page.text.contains("TheQuiet"), "glyphs glued together: {:?}", &page.text[..page.text.len().min(200)]);
        }
        // A phrase spanning the big title's line break still matches when typed with a space.
        let hits = find_matches(&pages, "Quiet Craft", false);
        assert!(!hits.is_empty(), "phrase across a line break was not found");
        assert_eq!(hits[0].page, 0);
        assert!(!hits[0].boxes.is_empty());
    }

    #[test]
    fn search_is_case_insensitive_by_default_and_can_match_case() {
        let pages = sample_pages();
        let loose = find_matches(&pages, "attention", false);
        let strict_lower = find_matches(&pages, "attention", true);
        let strict_upper = find_matches(&pages, "Attention", true);
        assert!(!loose.is_empty());
        assert!(loose.len() >= strict_upper.len());
        assert!(strict_upper.len() >= 1);
        assert!(strict_lower.is_empty() || strict_lower.len() <= loose.len());
        assert!(strict_upper.len() < loose.len(), "case-sensitive search should find fewer hits");
    }

    #[test]
    fn queries_ignore_extra_whitespace_and_find_all_pages() {
        let pages = sample_pages();
        let hits = find_matches(&pages, "  reading   slowly ", false);
        assert!(!hits.is_empty());
        assert!(hits.iter().all(|h| h.page < pages.len()));
        assert_eq!(find_matches(&pages, "   ", false), vec![]);
        assert_eq!(find_matches(&pages, "", false), vec![]);
        // Every hit's text really equals the query.
        for hit in &hits {
            let found: String = pages[hit.page].raw[hit.start..hit.end].iter().collect();
            assert_eq!(found.to_lowercase(), "reading slowly");
        }
    }

    #[test]
    fn highlight_boxes_sit_inside_the_page_and_cover_the_word() {
        let pages = sample_pages();
        let hits = find_matches(&pages, "generosity", false);
        assert!(!hits.is_empty());
        let hit = &hits[0];
        assert!(!hit.boxes.is_empty());
        let b = hit.boxes[0];
        assert!(b[0] >= 0.0 && b[2] <= 612.0, "box outside width: {b:?}");
        assert!(b[1] >= 0.0 && b[3] <= 792.0, "box outside height: {b:?}");
        let w = b[2] - b[0];
        let h = b[3] - b[1];
        assert!(w > 40.0 && w < 200.0, "unexpected highlight width {w} for 'generosity'");
        assert!(h > 6.0 && h < 40.0, "unexpected highlight height {h}");
    }

    #[test]
    fn snippets_keep_original_case_and_mark_trimmed_edges() {
        let pages = sample_pages();
        let hits = find_matches(&pages, "slower pages", false);
        assert!(!hits.is_empty());
        let hit = &hits[0];
        let (before, matched, after) = snippet(&pages[hit.page], hit.start, hit.end, 24, 30);
        assert_eq!(matched.to_lowercase(), "slower pages");
        assert!(!before.ends_with(' ') && !after.starts_with(' '));
        let (b, m, a) = snippet(&pages[hit.page], hit.start, hit.end, 8, 8);
        assert!(b.starts_with('…'), "trimmed prefix should be marked: {b:?}");
        assert!(a.ends_with('…'), "trimmed suffix should be marked: {a:?}");
        assert!(!m.is_empty());
    }

    #[test]
    fn rotation_maps_corners_clockwise() {
        // 100 x 50 page; top-left corner under each rotation.
        assert_eq!(rotate_point(0.0, 0.0, 100.0, 50.0, 0), (0.0, 0.0));
        assert_eq!(rotate_point(0.0, 0.0, 100.0, 50.0, 90), (50.0, 0.0));
        assert_eq!(rotate_point(0.0, 0.0, 100.0, 50.0, 180), (100.0, 50.0));
        assert_eq!(rotate_point(0.0, 0.0, 100.0, 50.0, 270), (0.0, 100.0));
        // The bottom-left corner goes to the top-left after a quarter turn clockwise.
        assert_eq!(rotate_point(0.0, 50.0, 100.0, 50.0, 90), (0.0, 0.0));
    }

    /// Builds a tiny one-page PDF that uses the built-in Helvetica font (no embedded font
    /// data), to make sure standard-font PDFs are searchable too.
    fn standard_font_pdf(text: &str) -> Vec<u8> {
        let content = format!("BT /F1 18 Tf 72 700 Td ({text}) Tj ET");
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>".to_owned(),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
            format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()),
        ];
        let mut pdf = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();
        for (i, body) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            pdf.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", i + 1).as_bytes());
        }
        let xref_at = pdf.len();
        pdf.extend_from_slice(format!("xref\n0 {}\n", objects.len() + 1).as_bytes());
        pdf.extend_from_slice(b"0000000000 65535 f \n");
        for off in &offsets {
            pdf.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
        }
        pdf.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_at}\n%%EOF\n",
                objects.len() + 1
            )
            .as_bytes(),
        );
        pdf
    }

    #[test]
    fn built_in_standard_fonts_are_searchable() {
        let pdf = Pdf::new(standard_font_pdf("Hello Standard Font World")).expect("hand-built PDF parses");
        let pages = extract_document(&pdf);
        assert_eq!(pages.len(), 1);
        assert!(
            pages[0].text.contains("Hello Standard Font World"),
            "standard font text missing: {:?}",
            pages[0].text
        );
        let hits = find_matches(&pages, "standard font", false);
        assert_eq!(hits.len(), 1);
        assert!(!hits[0].boxes.is_empty());
        let b = hits[0].boxes[0];
        assert!(b[0] > 60.0 && b[2] < 400.0, "box out of place: {b:?}");
    }
}
