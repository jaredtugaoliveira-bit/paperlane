//! PDF loading and page rasterisation, powered by the pure-Rust `hayro` renderer.

use egui::{ColorImage, Context, TextureHandle, TextureId, TextureOptions};
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings};

/// PDF points are 1/72 inch; egui points are logical pixels at 96 dpi.
pub const PT_TO_PX: f32 = 96.0 / 72.0;

const MAX_RENDER_DIM: f32 = 4800.0;
const MAX_RENDER_PIXELS: f32 = 14_000_000.0;
const THUMB_MAX_W: f32 = 110.0;
const THUMB_MAX_H: f32 = 150.0;

#[derive(Clone, Copy, PartialEq, Eq)]
struct RenderKey {
    width: u32,
    height: u32,
    rotation: u16,
}

pub struct PageSlot {
    /// Page size in points after the PDF's own page rotation.
    pub width_pt: f32,
    pub height_pt: f32,
    texture: Option<TextureHandle>,
    rendered: Option<RenderKey>,
    thumbnail: Option<TextureHandle>,
}

impl PageSlot {
    pub fn render_size(&self, rotation: u16) -> (f32, f32) {
        rotated_dims(self.width_pt, self.height_pt, rotation)
    }
}

pub struct Document {
    pub pdf: Pdf,
    pub name: String,
    pub size_bytes: u64,
    pub version_label: String,
    pub encrypted: bool,
    pub pages: Vec<PageSlot>,
    pub generation: u64,
}

impl Document {
    pub fn from_pdf(
        pdf: Pdf,
        name: String,
        size_bytes: u64,
        encrypted: bool,
        generation: u64,
    ) -> Result<Self, String> {
        let version_label = version_label(&pdf);
        let pages: Vec<PageSlot> = pdf
            .pages()
            .iter()
            .map(|page| {
                let (width_pt, height_pt) = page.render_dimensions();
                PageSlot {
                    width_pt: width_pt.max(1.0),
                    height_pt: height_pt.max(1.0),
                    texture: None,
                    rendered: None,
                    thumbnail: None,
                }
            })
            .collect();
        if pages.is_empty() {
            return Err("This PDF doesn't contain any pages.".to_owned());
        }
        Ok(Self {
            pdf,
            name,
            size_bytes,
            version_label,
            encrypted,
            pages,
            generation,
        })
    }

    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    pub fn thumbnail_id(&self, index: usize) -> Option<TextureId> {
        self.pages.get(index).and_then(|p| p.thumbnail.as_ref()).map(|t| t.id())
    }

    /// Render a thumbnail if it is not cached yet. Returns `true` when a texture is ready.
    pub fn ensure_thumbnail(&mut self, ctx: &Context, index: usize) -> bool {
        if index >= self.pages.len() {
            return false;
        }
        if self.pages[index].thumbnail.is_some() {
            return true;
        }
        let slot = &self.pages[index];
        let scale = (THUMB_MAX_W / slot.width_pt)
            .min(THUMB_MAX_H / slot.height_pt)
            .max(0.01);
        match render_page_rgba(&self.pdf, index, scale, 0) {
            Ok((pixels, width, height)) => {
                let image = ColorImage::from_rgba_unmultiplied([width as usize, height as usize], &pixels);
                let texture = ctx.load_texture(
                    format!("paperlane-thumb-{}-{index}", self.generation),
                    image,
                    TextureOptions::LINEAR,
                );
                self.pages[index].thumbnail = Some(texture);
                true
            }
            Err(_) => false,
        }
    }

    /// Make sure the page texture matches the requested logical zoom, rotation and DPI scale.
    pub fn ensure_page(
        &mut self,
        ctx: &Context,
        index: usize,
        zoom: f32,
        rotation: u16,
        pixels_per_point: f32,
    ) -> Option<TextureId> {
        if index >= self.pages.len() {
            return None;
        }
        let slot = &self.pages[index];
        let ppp = pixels_per_point.clamp(0.5, 4.0);
        let mut scale = zoom.clamp(0.1, 6.0) * PT_TO_PX * ppp;
        let est_w = slot.width_pt * scale;
        let est_h = slot.height_pt * scale;
        let ratio = (MAX_RENDER_DIM / est_w.max(est_h))
            .min((MAX_RENDER_PIXELS / (est_w * est_h).max(1.0)).sqrt());
        if ratio < 1.0 {
            scale *= ratio;
        }
        let (rot_w, rot_h) = slot.render_size(rotation);
        let px_w = (rot_w * scale).round().max(1.0) as u32;
        let px_h = (rot_h * scale).round().max(1.0) as u32;
        let key = RenderKey {
            width: px_w,
            height: px_h,
            rotation,
        };

        if self.pages[index].rendered == Some(key) {
            if let Some(texture) = &self.pages[index].texture {
                return Some(texture.id());
            }
        }

        match render_page_rgba(&self.pdf, index, scale, rotation) {
            Ok((pixels, width, height)) => {
                let image =
                    ColorImage::from_rgba_unmultiplied([width as usize, height as usize], &pixels);
                let texture = ctx.load_texture(
                    format!(
                        "paperlane-page-{}-{index}-{}-{rotation}",
                        self.generation, width
                    ),
                    image,
                    TextureOptions::LINEAR,
                );
                let id = texture.id();
                self.pages[index].texture = Some(texture);
                self.pages[index].rendered = Some(RenderKey {
                    width,
                    height,
                    rotation,
                });
                Some(id)
            }
            Err(_) => None,
        }
    }

    /// Drops page textures that are outside the window so huge zoomed documents do not hoard memory.
    pub fn trim_textures(&mut self, keep: &[usize]) {
        for (i, slot) in self.pages.iter_mut().enumerate() {
            if !keep.contains(&i) && slot.texture.is_some() {
                slot.texture = None;
                slot.rendered = None;
            }
        }
    }
}

fn rotated_dims(width_pt: f32, height_pt: f32, rotation: u16) -> (f32, f32) {
    if matches!(rotation % 360, 90 | 270) {
        (height_pt, width_pt)
    } else {
        (width_pt, height_pt)
    }
}

/// Rasterise one page with hayro and return straight-alpha RGBA pixels, rotated clockwise.
pub(crate) fn render_page_rgba(
    pdf: &Pdf,
    index: usize,
    scale: f32,
    rotation: u16,
) -> Result<(Vec<u8>, u32, u32), String> {
    let pages = pdf.pages();
    let page = pages.get(index).ok_or_else(|| "Page not found".to_owned())?;
    let cache = RenderCache::new();
    let interpreter = InterpreterSettings::default();
    let render_settings = RenderSettings::default();
    let pixmap_settings = PixmapSettings {
        x_scale: scale,
        y_scale: scale,
        bg_color: WHITE,
    };
    let pixmap = hayro::render(page, &cache, &interpreter, &render_settings, &pixmap_settings);
    let width = pixmap.width() as usize;
    let height = pixmap.height() as usize;
    if width == 0 || height == 0 {
        return Err("The page rendered empty.".to_owned());
    }
    // A white background makes every pixel opaque, so premultiplied and straight RGBA agree.
    let src = pixmap.data_as_u8_slice();
    let mut straight = src.to_vec();
    for pixel in straight.chunks_exact_mut(4) {
        pixel[3] = 255;
    }
    drop(pixmap);
    let (pixels, width, height) = rotate_rgba(straight, width, height, rotation);
    Ok((pixels, width as u32, height as u32))
}

/// Rotates a packed RGBA buffer clockwise by 0/90/180/270 degrees.
fn rotate_rgba(
    src: Vec<u8>,
    width: usize,
    height: usize,
    rotation: u16,
) -> (Vec<u8>, usize, usize) {
    match rotation % 360 {
        0 => (src, width, height),
        180 => {
            let mut dst = vec![0u8; src.len()];
            for y in 0..height {
                for x in 0..width {
                    let sx = width - 1 - x;
                    let sy = height - 1 - y;
                    let si = (sy * width + sx) * 4;
                    let di = (y * width + x) * 4;
                    dst[di..di + 4].copy_from_slice(&src[si..si + 4]);
                }
            }
            (dst, width, height)
        }
        90 => {
            let new_w = height;
            let new_h = width;
            let mut dst = vec![0u8; src.len()];
            for ny in 0..new_h {
                for nx in 0..new_w {
                    let sx = ny;
                    let sy = height - 1 - nx;
                    let si = (sy * width + sx) * 4;
                    let di = (ny * new_w + nx) * 4;
                    dst[di..di + 4].copy_from_slice(&src[si..si + 4]);
                }
            }
            (dst, new_w, new_h)
        }
        _ => {
            // 270 degrees clockwise (90 counter-clockwise).
            let new_w = height;
            let new_h = width;
            let mut dst = vec![0u8; src.len()];
            for ny in 0..new_h {
                for nx in 0..new_w {
                    let sx = width - 1 - ny;
                    let sy = nx;
                    let si = (sy * width + sx) * 4;
                    let di = (ny * new_w + nx) * 4;
                    dst[di..di + 4].copy_from_slice(&src[si..si + 4]);
                }
            }
            (dst, new_w, new_h)
        }
    }
}

fn version_label(pdf: &Pdf) -> String {
    let debug = format!("{:?}", pdf.version());
    let digits = debug.trim_start_matches("Pdf");
    let mut chars = digits.chars();
    match (chars.next(), chars.next()) {
        (Some(a), Some(b)) => format!("PDF {a}.{b}"),
        _ => "PDF".to_owned(),
    }
}

pub fn format_file_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    let b = bytes as f64;
    if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

pub fn file_name_for_path(path: &std::path::Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Document.pdf".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 2x3 image whose red channel stores a pixel id: 1 2 / 3 4 / 5 6.
    fn grid() -> (Vec<u8>, usize, usize) {
        let mut data = Vec::new();
        for id in 1..=6u8 {
            data.extend_from_slice(&[id, 0, 0, 255]);
        }
        (data, 2, 3)
    }

    fn ids(data: &[u8]) -> Vec<u8> {
        data.chunks_exact(4).map(|p| p[0]).collect()
    }

    #[test]
    fn rotate_90_clockwise_swaps_axes() {
        let (data, w, h) = grid();
        let (out, nw, nh) = rotate_rgba(data, w, h, 90);
        assert_eq!((nw, nh), (3, 2));
        assert_eq!(ids(&out), vec![5, 3, 1, 6, 4, 2]);
    }

    #[test]
    fn rotate_180_keeps_shape_and_reverses_pixels() {
        let (data, w, h) = grid();
        let (out, nw, nh) = rotate_rgba(data, w, h, 180);
        assert_eq!((nw, nh), (2, 3));
        assert_eq!(ids(&out), vec![6, 5, 4, 3, 2, 1]);
    }

    #[test]
    fn rotate_270_clockwise_swaps_axes() {
        let (data, w, h) = grid();
        let (out, nw, nh) = rotate_rgba(data, w, h, 270);
        assert_eq!((nw, nh), (3, 2));
        assert_eq!(ids(&out), vec![2, 4, 6, 1, 3, 5]);
    }

    #[test]
    fn rotate_360_is_identity() {
        let (data, w, h) = grid();
        let (out, nw, nh) = rotate_rgba(data, w, h, 360);
        assert_eq!((nw, nh), (2, 3));
        assert_eq!(ids(&out), vec![1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn file_sizes_are_human_readable() {
        assert_eq!(format_file_size(512), "512 B");
        assert_eq!(format_file_size(1024), "1 KB");
        assert_eq!(format_file_size(105_260), "103 KB");
        assert_eq!(format_file_size(2_621_440), "2.5 MB");
    }
}
