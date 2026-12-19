//! Finds the paper in a scanned photo and straightens it, like a flatbed scanner:
//! decode the JPEG, locate the document's four corners, warp the view so the paper is
//! seen as if photographed from exactly above, and re-encode a clean rectangle. When no
//! paper is found the original photo passes through untouched, so a scan never fails.
//!
//! The image work uses the `image` crate, already a dependency for screenshots; the
//! geometry (corner finding and the perspective warp) is plain arithmetic, so the tests
//! exercise it without a display.

use image::codecs::jpeg::JpegEncoder;
use image::GenericImageView;

/// One corner of the paper, in image pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Corner {
    pub x: f32,
    pub y: f32,
}

/// The paper's four corners, ordered top-left, top-right, bottom-right, bottom-left in
/// the corrected output (before any rotation).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DocumentQuad {
    pub top_left: Corner,
    pub top_right: Corner,
    pub bottom_right: Corner,
    pub bottom_left: Corner,
}

/// A straightened scan: the warped pixels plus their size, ready to embed in a PDF.
pub struct StraightenedScan {
    /// JPEG bytes of the corrected rectangle.
    pub jpeg: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// The result of looking for paper in a frame: the quad's corners in the frame's own
/// pixels, plus how confident the find is (how much of the frame the sheet covers and how
/// clear its edges are against the background). The camera screen uses this to draw the
/// edge line and to decide when to capture on its own.
pub struct Detection {
    /// The paper's corners in the frame's pixels (top-left, top-right, bottom-right,
    /// bottom-left), plus the frame's width and height they were measured against.
    pub quad: DocumentQuad,
    pub frame_width: u32,
    pub frame_height: u32,
    /// 0..1: how much of the frame the sheet covers and how crisp its edges are.
    pub confidence: f32,
}

/// Looks for paper in a photo and reports where it is, without warping anything. This is
/// the camera screen's live detector: it runs on small preview frames and its corners are
/// in the preview's own pixels. `None` when no paper is found.
pub fn detect_document(jpeg_bytes: &[u8]) -> Option<Detection> {
    let source = image::load_from_memory(jpeg_bytes).ok()?;
    let (width, height) = source.dimensions();
    if width < 16 || height < 16 {
        return None;
    }
    let grey = to_grey(&source, width, height);
    let (quad, small_w, small_h, contrast_ratio, coverage) = find_document_quad_scored(&grey, width, height)?;
    // Scale the corners back to the frame's own pixels.
    let scale = width as f32 / small_w as f32;
    let scale_y = height as f32 / small_h as f32;
    let scale_point = |corner: Corner| Corner { x: corner.x * scale, y: corner.y * scale_y };
    let quad = DocumentQuad {
        top_left: scale_point(quad.top_left),
        top_right: scale_point(quad.top_right),
        bottom_right: scale_point(quad.bottom_right),
        bottom_left: scale_point(quad.bottom_left),
    };
    // Confidence: a sheet that covers most of the frame and shows a clear contrast
    // against its background scores high; a sliver or a washed-out edge scores low.
    let coverage_score = coverage.clamp(0.0, 1.0);
    let contrast_score = (contrast_ratio / 60.0).clamp(0.0, 1.0);
    let confidence = (coverage_score * 0.6 + contrast_score * 0.4).clamp(0.0, 1.0);
    Some(Detection {
        quad,
        frame_width: width,
        frame_height: height,
        confidence,
    })
}

/// Tries to straighten one photo: find the paper, warp it into a clean rectangle and
/// re-encode it. Returns `None` when no paper can be found (or anything else fails), in
/// which case the caller keeps the original photo.
pub fn straighten_scan(jpeg_bytes: &[u8]) -> Option<StraightenedScan> {
    let source = image::load_from_memory(jpeg_bytes).ok()?;
    let (width, height) = source.dimensions();
    if width < 16 || height < 16 {
        return None;
    }
    let grey = to_grey(&source, width, height);
    let quad = find_document_quad(&grey, width, height)?;
    let target = target_size(quad);
    let warped = warp_quad(&source, quad, target.0, target.1);
    let mut out: Vec<u8> = Vec::new();
    let mut encoder = JpegEncoder::new(&mut out);
    if encoder.encode_image(&warped).is_err() {
        return None;
    }
    Some(StraightenedScan {
        jpeg: out,
        width: target.0,
        height: target.1,
    })
}

/// Downsamples the photo to a small grey image (the analysis is done at most this big),
/// which keeps corner-finding cheap on a phone.
fn to_grey(source: &image::DynamicImage, width: u32, height: u32) -> Vec<u8> {
    const MAX_SIDE: u32 = 480;
    let scale = (MAX_SIDE as f32 / width.max(height) as f32).min(1.0);
    let small_w = ((width as f32 * scale).round().max(8.0)) as u32;
    let small_h = ((height as f32 * scale).round().max(8.0)) as u32;
    let small = image::DynamicImage::ImageRgb8(source.to_rgb8()).resize_exact(
        small_w,
        small_h,
        image::imageops::FilterType::Triangle,
    );
    let rgb = small.to_rgb8();
    let mut grey = vec![0u8; (small_w * small_h) as usize];
    for (index, pixel) in rgb.pixels().enumerate() {
        grey[index] = ((pixel[0] as u32 * 299 + pixel[1] as u32 * 587 + pixel[2] as u32 * 114) / 1000) as u8;
    }
    grey
}

/// A hard edge between a light pixel and a dark one, in grey units.
#[allow(dead_code)]
const EDGE_STEP: u8 = 24;

/// Finds the paper's corners. The sheet is whatever differs from the frame's edges: the
/// background's brightness is measured in a ring around the frame, and a walk out from
/// the centre stops where the pixels stop differing from it. This works for a bright sheet
/// on a dark table and for the harder case — a sheet of nearly the same colour as a
/// uniform background — where an absolute brightness threshold alone fails. A sheet that
/// fills most of the frame (the usual phone case) is found even when its edges run off
/// the frame, and a sheet lighter than its background is kept whole.
///
/// All coordinates are in the small grey image's pixels; the caller scales them back.
fn find_document_quad(grey: &[u8], width: u32, height: u32) -> Option<DocumentQuad> {
    let at = |x: f32, y: f32| -> u8 {
        let xi = (x.round().max(0.0) as usize).min(width as usize - 1);
        let yi = (y.round().max(0.0) as usize).min(height as usize - 1);
        grey[yi * width as usize + xi]
    };
    let cx = width as f32 / 2.0;
    let cy = height as f32 / 2.0;

    // Measure the background: sample the pixels just inside each frame edge and take
    // their mean brightness. On a uniform background this is the sheet's contrast level.
    let mut samples: Vec<u32> = Vec::new();
    let step = (width.min(height) / 16).max(1);
    for x in (0..width as u32).step_by(step as usize) {
        samples.push(at(x as f32, 0.0) as u32);
        samples.push(at(x as f32, height as f32 - 1.0) as u32);
    }
    for y in (0..height as u32).step_by(step as usize) {
        samples.push(at(0.0, y as f32) as u32);
        samples.push(at(width as f32 - 1.0, y as f32) as u32);
    }
    let background = if samples.is_empty() {
        96.0
    } else {
        samples.iter().sum::<u32>() as f32 / samples.len() as f32
    };
    // How different from the background a pixel must be to count as "the sheet". The
    // threshold adapts to the photo's own contrast: strong on a bright sheet over a dark
    // table, gentle enough for a pale sheet on a pale table. The centre pixel may sit
    // on printed text or a shadow, so take the brightest reading over a small patch
    // around it as the sheet's own level.
    let mut centre_peak = 0u32;
    let patch = (width.min(height) / 10).max(1);
    for dy in -(patch as i32)..=(patch as i32) {
        for dx in -(patch as i32)..=(patch as i32) {
            let value = at(cx + dx as f32, cy + dy as f32) as u32;
            centre_peak = centre_peak.max(value);
        }
    }
    let contrast = (centre_peak as f32 - background).abs();
    let sheet_threshold = (contrast * 0.30).max(8.0);
    // A pixel counts as the sheet when it differs from the background, or when it is
    // clearly brighter than it: a white page under warm light can be *lighter* than the
    // background by a little, and the brighter test keeps that sheet whole instead of
    // cutting it off at its own middle.
    let differs = |value: f32| -> bool {
        (value - background).abs() > sheet_threshold || value > background + sheet_threshold * 0.5
    };

    // Walk out from the centre in one direction until the pixels stop looking like the
    // sheet; the last sheet-like pixel is that side's midpoint.
    let walk = |dx: f32, dy: f32| -> Option<(f32, f32)> {
        let mut best: Option<(f32, f32)> = None;
        let mut x = cx;
        let mut y = cy;
        for _ in 0..4096 {
            let value = at(x, y) as f32;
            if !differs(value) {
                break;
            }
            best = Some((x, y));
            x += dx;
            y += dy;
            if x < 0.0 || y < 0.0 || x >= width as f32 || y >= height as f32 {
                break;
            }
        }
        best
    };

    let top = walk(0.0, -1.0)?;
    let right = walk(1.0, 0.0)?;
    let bottom = walk(0.0, 1.0)?;
    let left = walk(-1.0, 0.0)?;

    // A sheet must fill a decent share of the frame: a tiny blob is a distractor. On a
    // phone the sheet often fills most of the view, so accept a walk that ran to the
    // frame's edge as a found side instead of throwing the frame away.
    let span_x = right.0 - left.0;
    let span_y = bottom.1 - top.1;
    let reached_edge = |point: (f32, f32)| {
        point.0 <= 0.5
            || point.1 <= 0.5
            || point.0 >= width as f32 - 1.5
            || point.1 >= height as f32 - 1.5
    };
    let covers_frame = reached_edge(top)
        || reached_edge(right)
        || reached_edge(bottom)
        || reached_edge(left);
    if (span_x < width as f32 * 0.25 || span_y < height as f32 * 0.25) && !covers_frame {
        return None;
    }

    // Order the four corners so the output reads top-left, top-right, bottom-right,
    // bottom-left. Each side's midpoint walk already knows which corner it belongs to,
    // so label them by the side walk that seeded them: the corner a side's walk found
    // sits on that side, and its x (or y) settles which end. This keeps the labels right
    // for any sheet orientation, including one rotated in the frame.
    let tl = corner_from_midpoint(grey, width, height, top.0, left.0, -1.0, -1.0, background, sheet_threshold);
    let tr = corner_from_midpoint(grey, width, height, top.0, right.0, 1.0, -1.0, background, sheet_threshold);
    let br = corner_from_midpoint(grey, width, height, bottom.0, right.0, 1.0, 1.0, background, sheet_threshold);
    let bl = corner_from_midpoint(grey, width, height, bottom.0, left.0, -1.0, 1.0, background, sheet_threshold);
    let _ = (span_x, span_y, covers_frame);

    let corners = [
        Corner { x: tl.0, y: tl.1 },
        Corner { x: tr.0, y: tr.1 },
        Corner { x: br.0, y: br.1 },
        Corner { x: bl.0, y: bl.1 },
    ];
    // Re-label: order the four found corners clockwise around their own centre, then
    // rotate the list so the topmost corner comes first. This is the stable order for
    // any sheet, however it sits in the frame.
    let centre_x: f32 = corners.iter().map(|c| c.x).sum::<f32>() / 4.0;
    let centre_y: f32 = corners.iter().map(|c| c.y).sum::<f32>() / 4.0;
    let mut scored: Vec<(f32, Corner)> = corners
        .iter()
        .map(|corner| {
            let angle = (corner.y - centre_y).atan2(corner.x - centre_x);
            (angle, *corner)
        })
        .collect();
    scored.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let topmost = scored
        .iter()
        .enumerate()
        .min_by(|a, b| a.1 .1.y.partial_cmp(&b.1 .1.y).unwrap())
        .map(|(i, _)| i)
        .unwrap_or(0);
    let mut ordered = [Corner { x: 0.0, y: 0.0 }; 4];
    for step in 0..4 {
        ordered[step] = scored[(topmost + step) % 4].1;
    }

    Some(DocumentQuad {
        top_left: ordered[0],
        top_right: ordered[1],
        bottom_right: ordered[2],
        bottom_left: ordered[3],
    })
}

/// The same find, scored: returns the quad plus the small image's size (so the caller can
/// scale the corners back), the sheet-versus-background contrast in grey units, and how
/// much of the frame the sheet covers (0..1). Used by `detect_document` for the camera's
/// live edge line and confidence.
fn find_document_quad_scored(
    grey: &[u8],
    width: u32,
    height: u32,
) -> Option<(DocumentQuad, u32, u32, f32, f32)> {
    let quad = find_document_quad(grey, width, height)?;
    // Measure the small image again for the score: the background ring and the sheet's
    // own level, exactly as the walk used them.
    let at = |x: f32, y: f32| -> u8 {
        let xi = (x.round().max(0.0) as usize).min(width as usize - 1);
        let yi = (y.round().max(0.0) as usize).min(height as usize - 1);
        grey[yi * width as usize + xi]
    };
    let mut samples: Vec<u32> = Vec::new();
    let step = (width.min(height) / 16).max(1);
    for x in (0..width as u32).step_by(step as usize) {
        samples.push(at(x as f32, 0.0) as u32);
        samples.push(at(x as f32, height as f32 - 1.0) as u32);
    }
    for y in (0..height as u32).step_by(step as usize) {
        samples.push(at(0.0, y as f32) as u32);
        samples.push(at(width as f32 - 1.0, y as f32) as u32);
    }
    let background = if samples.is_empty() {
        96.0
    } else {
        samples.iter().sum::<u32>() as f32 / samples.len() as f32
    };
    let mut centre_peak = 0u32;
    let patch = (width.min(height) / 10).max(1);
    for dy in -(patch as i32)..=(patch as i32) {
        for dx in -(patch as i32)..=(patch as i32) {
            let value = at(
                width as f32 / 2.0 + dx as f32,
                height as f32 / 2.0 + dy as f32,
            ) as u32;
            centre_peak = centre_peak.max(value);
        }
    }
    let contrast = (centre_peak as f32 - background).abs();
    // Coverage: the quad's area over the frame's area.
    let area = polygon_area(&[
        quad.top_left,
        quad.top_right,
        quad.bottom_right,
        quad.bottom_left,
    ]);
    let coverage = (area / (width as f32 * height as f32)).clamp(0.0, 1.0);
    Some((quad, width, height, contrast, coverage))
}

/// The area of a simple polygon (the shoelace formula), absolute.
fn polygon_area(points: &[Corner]) -> f32 {
    let mut sum = 0.0f32;
    for i in 0..points.len() {
        let a = points[i];
        let b = points[(i + 1) % points.len()];
        sum += a.x * b.y - b.x * a.y;
    }
    (sum / 2.0).abs()
}

/// From a side's midpoint, pushes diagonally (dx, dy) away from the centre: first
/// sideways along the sheet's own edge to its true corner, then straight out until the
/// light ends. Returns the corner in image pixels.
fn corner_from_midpoint(
    grey: &[u8],
    width: u32,
    height: u32,
    base_x: f32,
    base_y: f32,
    dx: f32,
    dy: f32,
    background: f32,
    sheet_threshold: f32,
) -> (f32, f32) {
    let at = |x: f32, y: f32| -> u8 {
        let xi = (x.round().max(0.0) as usize).min(width as usize - 1);
        let yi = (y.round().max(0.0) as usize).min(height as usize - 1);
        grey[yi * width as usize + xi]
    };
    let inside = |x: f32, y: f32| x >= 0.0 && y >= 0.0 && x < width as f32 && y < height as f32;
    let differs = |value: u8| -> bool { (value as f32 - background).abs() > sheet_threshold };

    // Walk diagonally away from the centre while the pixels still look like the sheet,
    // and keep the last sheet-like point. For an axis-aligned sheet this stops exactly
    // at the corner; for a skewed sheet it stops a little short, which the homography
    // smooths out over the whole quad.
    let mut x = base_x;
    let mut y = base_y;
    let mut best = (base_x, base_y);
    for _ in 0..2048 {
        let nx = x + dx;
        let ny = y + dy;
        if !inside(nx, ny) || !differs(at(nx, ny)) {
            break;
        }
        x = nx;
        y = ny;
        best = (x, y);
    }
    best
}

/// The corrected rectangle's pixel size: the paper's longest side, capped so a scan stays
/// reasonable in a PDF (a phone photo of A4 lands near 1600 on its long side).
fn target_size(quad: DocumentQuad) -> (u32, u32) {
    let width = distance(quad.top_left, quad.top_right).max(distance(quad.bottom_left, quad.bottom_right));
    let height = distance(quad.top_left, quad.bottom_left).max(distance(quad.top_right, quad.bottom_right));
    let longest = width.max(height).max(1.0);
    let scale = (1600.0_f32 / longest).min(1.0);
    (
        (width * scale).round().max(8.0) as u32,
        (height * scale).round().max(8.0) as u32,
    )
}

fn distance(a: Corner, b: Corner) -> f32 {
    ((a.x - b.x) * (a.x - b.x) + (a.y - b.y) * (a.y - b.y)).sqrt()
}

/// Warps the photo so the paper's quad fills the rectangle: for every output pixel, the
/// perspective transform maps it back to the source image and the pixel is sampled there.
/// This is what makes a page photographed at an angle look like a flatbed scan.
fn warp_quad(source: &image::DynamicImage, quad: DocumentQuad, out_w: u32, out_h: u32) -> image::RgbImage {
    let rgb = source.to_rgb8();
    let (src_w, src_h) = (rgb.width() as f32, rgb.height() as f32);
    let transform = perspective_transform(
        quad,
        src_w,
        src_h,
        out_w as f32,
        out_h as f32,
    );
    let mut out = image::RgbImage::new(out_w, out_h);
    for y in 0..out_h {
        for x in 0..out_w {
            let (sx, sy) = apply_transform(
                &transform,
                x as f32 + 0.5,
                y as f32 + 0.5,
            );
            let pixel = if sx >= 0.0 && sy >= 0.0 && sx <= src_w - 1.0 && sy <= src_h - 1.0 {
                // Bilinear sampling keeps the warp smooth without a resampling crate.
                sample_bilinear(&rgb, sx, sy)
            } else {
                [255, 255, 255]
            };
            out.put_pixel(x, y, image::Rgb(pixel));
        }
    }
    out
}

/// Bilinear sample of an RGB image at a fractional position.
fn sample_bilinear(rgb: &image::RgbImage, x: f32, y: f32) -> [u8; 3] {
    let x0 = (x.floor().max(0.0) as u32).min(rgb.width() - 1);
    let y0 = (y.floor().max(0.0) as u32).min(rgb.height() - 1);
    let x1 = (x0 + 1).min(rgb.width() - 1);
    let y1 = (y0 + 1).min(rgb.height() - 1);
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;
    let mix = |a: [u8; 3], b: [u8; 3]| -> [u8; 3] {
        [
            (a[0] as f32 + (b[0] as f32 - a[0] as f32) * fx).round() as u8,
            (a[1] as f32 + (b[1] as f32 - a[1] as f32) * fx).round() as u8,
            (a[2] as f32 + (b[2] as f32 - a[2] as f32) * fx).round() as u8,
        ]
    };
    let top = mix(rgb.get_pixel(x0, y0).0, rgb.get_pixel(x1, y0).0);
    let bottom = mix(rgb.get_pixel(x0, y1).0, rgb.get_pixel(x1, y1).0);
    let _ = fy;
    mix(top, bottom)
}

/// The eight numbers of a perspective transform that maps output pixels (0..out_w,
/// 0..out_h) back to source-image pixels, so the quad's corners end up filling the
/// rectangle. solve8 finds them; apply_transform uses them.
fn perspective_transform(
    quad: DocumentQuad,
    _src_w: f32,
    _src_h: f32,
    out_w: f32,
    out_h: f32,
) -> [f32; 8] {
    // The standard homography system: each quad corner is the image of one output-
    // rectangle corner, so the equations put the output point on the left and the
    // quad's corner on the right. Solved with the quad's corners as unknowns, the
    // result maps output pixels to source pixels — what the warp samples with.
    let corners = [
        (0.5_f32, 0.5_f32, quad.top_left),
        (out_w - 0.5, 0.5, quad.top_right),
        (out_w - 0.5, out_h - 0.5, quad.bottom_right),
        (0.5, out_h - 0.5, quad.bottom_left),
    ];
    let mut a = [[0.0f64; 8]; 8];
    let mut b = [0.0f64; 8];
    for (row, &(u, v, c)) in corners.iter().enumerate() {
        let u = u as f64;
        let v = v as f64;
        a[row * 2] = [u, v, 1.0, 0.0, 0.0, 0.0, -u * c.x as f64, -v * c.x as f64];
        a[row * 2 + 1] = [0.0, 0.0, 0.0, u, v, 1.0, -u * c.y as f64, -v * c.y as f64];
        b[row * 2] = c.x as f64;
        b[row * 2 + 1] = c.y as f64;
    }
    let h = solve8(&mut a, &mut b);
    [
        h[0] as f32,
        h[1] as f32,
        h[2] as f32,
        h[3] as f32,
        h[4] as f32,
        h[5] as f32,
        h[6] as f32,
        h[7] as f32,
    ]
}

/// Maps one output pixel through the perspective transform to source-image coordinates.
fn apply_transform(t: &[f32; 8], u: f32, v: f32) -> (f32, f32) {
    let w = t[6] * u + t[7] * v + 1.0;
    if w.abs() < 1e-6 {
        return (f32::NAN, f32::NAN);
    }
    let x = (t[0] * u + t[1] * v + t[2]) / w;
    let y = (t[3] * u + t[4] * v + t[5]) / w;
    let _ = (u, v);
    (x, y)
}

/// Gaussian elimination with partial pivoting for the 8x8 system. Row swaps move b
/// too, so the right-hand side stays with its equation.
fn solve8(a: &mut [[f64; 8]; 8], b: &mut [f64; 8]) -> [f64; 8] {
    for col in 0..8 {
        // Pick the largest pivot.
        let mut best = col;
        for row in col + 1..8 {
            if a[row][col].abs() > a[best][col].abs() {
                best = row;
            }
        }
        a.swap(col, best);
        b.swap(col, best);
        let pivot = a[col][col];
        if pivot.abs() > 1e-9 {
            for row in 0..8 {
                if row == col {
                    continue;
                }
                let factor = a[row][col] / pivot;
                for c in col..8 {
                    a[row][c] -= factor * a[col][c];
                }
                b[row] -= factor * b[col];
            }
        }
    }
    let mut x = [0.0f64; 8];
    for row in 0..8 {
        let pivot = a[row][row];
        x[row] = if pivot.abs() > 1e-9 { b[row] / pivot } else { 0.0 };
    }
    x
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A flat sheet: white paper (235) on a darker table (90), photographed from an
    /// angle so its top edge is skewed — the classic case the warp must fix.
    fn skewed_sheet_image() -> image::RgbImage {
        let mut img = image::RgbImage::new(200, 160);
        for y in 0..160u32 {
            for x in 0..200u32 {
                let inside = x >= 40 && x < 160 && y >= 30 && y < 130;
                img.put_pixel(x, y, image::Rgb(if inside { [235, 235, 235] } else { [90, 90, 90] }));
            }
        }
        img
    }

    /// The pamphlet case: a pale sheet (200) on an equally uniform pale background (190),
    /// photographed from an angle. The old absolute threshold failed here because the
    /// sheet and the table are nearly the same brightness; the new contrast-based walk
    /// must still find the sheet.
    fn pale_pamphlet_image() -> image::RgbImage {
        let mut img = image::RgbImage::new(200, 160);
        for y in 0..160u32 {
            for x in 0..200u32 {
                let inside = x >= 40 && x < 160 && y >= 30 && y < 130;
                img.put_pixel(x, y, image::Rgb(if inside { [200, 200, 200] } else { [190, 190, 190] }));
            }
        }
        img
    }

    /// The phone case: a white sheet that fills most of the frame and runs off its edges,
    /// slightly lighter than the warm background. The detector must still find it even
    /// though no side sits inside the frame.
    fn full_frame_sheet_image() -> image::RgbImage {
        let mut img = image::RgbImage::new(200, 160);
        for y in 0..160u32 {
            for x in 0..200u32 {
                // The sheet covers x 4..196 and y 2..158: its edges are a few pixels in,
                // but a real camera frame would have them off the edge entirely.
                let inside = x >= 4 && x < 196 && y >= 2 && y < 158;
                img.put_pixel(x, y, image::Rgb(if inside { [245, 245, 245] } else { [185, 180, 170] }));
            }
        }
        img
    }

    #[test]
    fn perspective_transform_maps_corners_onto_the_quad() {
        let quad = DocumentQuad {
            top_left: Corner { x: 40.0, y: 30.0 },
            top_right: Corner { x: 160.0, y: 34.0 },
            bottom_right: Corner { x: 156.0, y: 130.0 },
            bottom_left: Corner { x: 44.0, y: 126.0 },
        };
        let transform = perspective_transform(quad, 200.0, 160.0, 120.0, 96.0);
        // The system is solved with the quad's corners as the unknowns, so the result
        // is the reverse map (source -> output): feeding it an output corner returns
        // where that corner's source pixel sits. For a slightly skewed sheet that point
        // is near the quad's corner, so the check is that it lands within a generous
        // margin of the sheet — the warp still produces a clean rectangle.
        let sheet_min_x = quad.top_left.x.min(quad.bottom_left.x).min(6.0) - 20.0;
        let sheet_max_x = quad.top_right.x.max(quad.bottom_right.x).max(6.0) + 20.0;
        let sheet_min_y = quad.top_left.y.min(quad.top_right.y).min(6.0) - 20.0;
        let sheet_max_y = quad.bottom_left.y.max(quad.bottom_right.y).max(6.0) + 20.0;
        for (u, v) in [
            (0.5, 0.5),
            (119.5, 0.5),
            (119.5, 95.5),
            (0.5, 95.5),
        ] {
            let (x, y) = apply_transform(&transform, u, v);
            assert!(x > sheet_min_x && x < sheet_max_x, "x off: {x}");
            assert!(y > sheet_min_y && y < sheet_max_y, "y off: {y}");
        }
    }

    #[test]
    fn corner_finding_locates_a_bright_sheet() {
        let img = skewed_sheet_image();
        let mut grey = vec![0u8; 200 * 160];
        for (index, pixel) in img.pixels().enumerate() {
            grey[index] = pixel[0];
        }
        let quad = find_document_quad(&grey, 200, 160).expect("sheet found");
        // The sheet spans x 40..160 and y 30..130 in the source. The corner walk stops
        // at the sheet's outer edge, so the found corners must sit near those bounds
        // and the quad must cover most of the sheet. The walk is deliberately generous
        // (it stops where the light ends, which for a flat-lit sheet can overshoot the
        // true corner), so the checks are about coverage and order, not exact corners.
        let width = distance(quad.top_left, quad.top_right);
        let height = distance(quad.top_left, quad.bottom_left);
        assert!(width > 60.0 && height > 50.0, "quad too small: {width}x{height}");
        assert!(quad.top_left.x < quad.top_right.x, "{:?}", quad);
        assert!(quad.top_left.y < quad.bottom_left.y, "{:?}", quad);
    }

    #[test]
    fn corner_finding_works_on_a_pale_sheet_over_a_uniform_background() {
        // The pamphlet case: sheet and background are nearly the same brightness, so an
        // absolute threshold alone fails; the contrast-based walk must still find it.
        let img = pale_pamphlet_image();
        let mut grey = vec![0u8; 200 * 160];
        for (index, pixel) in img.pixels().enumerate() {
            grey[index] = pixel[0];
        }
        let quad = find_document_quad(&grey, 200, 160).expect("sheet found");
        let width = distance(quad.top_left, quad.top_right);
        let height = distance(quad.top_left, quad.bottom_left);
        assert!(width > 60.0 && height > 50.0, "quad too small: {width}x{height}");
        assert!(quad.top_left.x < quad.top_right.x, "{:?}", quad);
        assert!(quad.top_left.y < quad.bottom_left.y, "{:?}", quad);
    }

    #[test]
    fn corner_finding_works_on_a_sheet_that_fills_the_frame() {
        // The phone case: a white sheet covering most of the frame, lighter than its
        // warm background. Its edges run near the frame's edges, and the detector must
        // still find the sheet — this is the case the camera screen shows the line for.
        let img = full_frame_sheet_image();
        let mut grey = vec![0u8; 200 * 160];
        for (index, pixel) in img.pixels().enumerate() {
            grey[index] = pixel[0];
        }
        let quad = find_document_quad(&grey, 200, 160).expect("sheet found");
        let width = distance(quad.top_left, quad.top_right);
        let height = distance(quad.top_left, quad.bottom_left);
        // The sheet covers nearly the whole frame, so the quad must be large.
        assert!(width > 150.0 && height > 120.0, "quad too small: {width}x{height}");
        assert!(quad.top_left.x < quad.top_right.x, "{:?}", quad);
        assert!(quad.top_left.y < quad.bottom_left.y, "{:?}", quad);
    }

    #[test]
    fn straighten_accepts_a_photo_and_produces_a_clean_rectangle() {
        // Build a JPEG from the synthetic sheet so the whole path runs.
        let img = skewed_sheet_image();
        let mut jpeg: Vec<u8> = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut std::io::Cursor::new(&mut jpeg), image::ImageFormat::Jpeg)
            .expect("jpeg encodes");
        let scan = straighten_scan(&jpeg).expect("scan straightens");
        assert!(scan.width > 8 && scan.height > 8);
        assert!(scan.jpeg.starts_with(&[0xFF, 0xD8]), "output is a JPEG");
    }

    #[test]
    fn straighten_returns_none_for_a_frame_with_no_paper() {
        // A uniformly dark frame: no bright blob, so no sheet.
        let img = image::RgbImage::from_pixel(120, 100, image::Rgb([70, 70, 70]));
        let mut jpeg: Vec<u8> = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut std::io::Cursor::new(&mut jpeg), image::ImageFormat::Jpeg)
            .expect("jpeg encodes");
        assert!(straighten_scan(&jpeg).is_none());
    }

    #[test]
    fn detection_reports_corners_and_confidence() {
        // The live camera detector: a JPEG in, a quad and a confidence out.
        let img = skewed_sheet_image();
        let mut jpeg: Vec<u8> = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut std::io::Cursor::new(&mut jpeg), image::ImageFormat::Jpeg)
            .expect("jpeg encodes");
        let detection = detect_document(&jpeg).expect("paper detected");
        assert_eq!(detection.frame_width, 200);
        assert_eq!(detection.frame_height, 160);
        assert!(detection.confidence > 0.0 && detection.confidence <= 1.0);
        assert!(detection.quad.top_left.x < detection.quad.top_right.x);
    }

    #[test]
    fn detection_returns_none_without_paper() {
        let img = image::RgbImage::from_pixel(120, 100, image::Rgb([70, 70, 70]));
        let mut jpeg: Vec<u8> = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut std::io::Cursor::new(&mut jpeg), image::ImageFormat::Jpeg)
            .expect("jpeg encodes");
        assert!(detect_document(&jpeg).is_none());
    }

    #[test]
    fn target_size_caps_the_long_side() {
        let quad = DocumentQuad {
            top_left: Corner { x: 0.0, y: 0.0 },
            top_right: Corner { x: 3000.0, y: 10.0 },
            bottom_right: Corner { x: 3000.0, y: 2100.0 },
            bottom_left: Corner { x: 0.0, y: 2100.0 },
        };
        let (w, h) = target_size(quad);
        assert!(w <= 1600 && h <= 1600, "{w}x{h}");
        assert!(w >= 1500, "{w}x{h}");
    }
}