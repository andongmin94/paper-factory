//! Reads a compiled PDF and rasterizes single pages for the preview pane.

use std::{path::Path, sync::Arc};

use anyhow::{Context as _, Result, anyhow};
use gpui::RenderImage;
use hayro::{
    PixmapSettings, RenderCache, RenderSettings, hayro_interpret::InterpreterSettings,
    hayro_syntax::Pdf, render, vello_cpu::color::palette::css::WHITE,
};
use image::{Frame, RgbaImage};

/// Pixels rendered per PDF point, so pages stay sharp on high-DPI displays.
const RASTER_SCALE: f32 = 2.0;

/// A loaded PDF. Pages are rendered on demand, so a long manuscript does not
/// hold every page image in memory at once.
pub struct PdfDocument {
    data: Arc<Vec<u8>>,
    /// Each page's size in PDF points.
    pub page_sizes: Vec<(f32, f32)>,
}

impl PdfDocument {
    /// Reads the PDF at `path` and measures its pages.
    pub fn open(path: &Path) -> Result<Self> {
        let data = Arc::new(
            std::fs::read(path)
                .with_context(|| format!("{}을(를) 읽지 못했습니다", path.display()))?,
        );
        let pdf = parse(&data)?;
        let page_sizes = pdf
            .pages()
            .iter()
            .map(|page| page.render_dimensions())
            .collect();
        Ok(Self { data, page_sizes })
    }

    /// Rasterizes one page. Runs on a background thread.
    pub fn render_page(&self, index: usize) -> Result<Arc<RenderImage>> {
        // Parsing shares the bytes and only reads the cross-reference table.
        let pdf = parse(&self.data)?;
        let page = pdf
            .pages()
            .get(index)
            .with_context(|| format!("{}쪽이 없습니다", index + 1))?;
        let pixmap = render(
            page,
            &RenderCache::new(),
            &InterpreterSettings::default(),
            &RenderSettings::default(),
            &PixmapSettings {
                x_scale: RASTER_SCALE,
                y_scale: RASTER_SCALE,
                bg_color: WHITE,
            },
        );
        // Pages are painted on an opaque white background, so premultiplied
        // RGBA equals straight RGBA. GPUI expects BGRA.
        let mut pixels = pixmap.data_as_u8_slice().to_vec();
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        let buffer = RgbaImage::from_raw(pixmap.width().into(), pixmap.height().into(), pixels)
            .context("페이지 이미지 크기가 맞지 않습니다")?;
        Ok(Arc::new(RenderImage::new(vec![Frame::new(buffer)])))
    }
}

fn parse(data: &Arc<Vec<u8>>) -> Result<Pdf> {
    Pdf::new(data.clone()).map_err(|error| anyhow!("PDF를 해석하지 못했습니다: {error:?}"))
}

#[test]
fn preview_renders_at_double_resolution_in_gpui_color_order() -> Result<()> {
    // An 8 by 4 point page with a red left half and a transparent right half.
    let pdf = concat!(
        "%PDF-1.4\n",
        "1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n",
        "2 0 obj << /Type /Pages /Count 1 /Kids [3 0 R] >> endobj\n",
        "3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 8 4] /Resources << >> /Contents 4 0 R >> endobj\n",
        "4 0 obj << /Length 22 >>\n",
        "stream\n",
        "1 0 0 rg 0 0 4 4 re f\n",
        "endstream endobj\n",
        "xref\n",
        "0 5\n",
        "0000000000 65535 f \n",
        "0000000009 00000 n \n",
        "0000000058 00000 n \n",
        "0000000115 00000 n \n",
        "0000000215 00000 n \n",
        "trailer\n",
        "<< /Size 5 /Root 1 0 R >>\n",
        "startxref\n",
        "286\n",
        "%%EOF\n",
    );
    let directory = crate::research::tests::test_folder("preview");
    let file = directory.join("원고.pdf");
    std::fs::write(&file, pdf)?;
    let document = PdfDocument::open(&file)?;
    std::fs::remove_file(file)?;
    std::fs::remove_dir(directory)?;

    assert_eq!(document.page_sizes, [(8.0, 4.0)]);
    let image = document.render_page(0)?;
    let size = image.size(0);
    assert_eq!((size.width.0, size.height.0), (16, 8));
    let pixels = image.as_bytes(0).context("missing preview frame")?;
    let pixel = |x: usize| &pixels[(4 * 16 + x) * 4..(4 * 16 + x + 1) * 4];
    assert_eq!(pixel(4), [0, 0, 255, 255]);
    assert_eq!(pixel(12), [255, 255, 255, 255]);
    Ok(())
}
