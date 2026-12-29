//! Server icons and banners picked from disk: decoded, centre-cropped to the shape the engine takes (a square icon,
//! a 16:9 banner), scaled and encoded under the engine's byte caps, all on the blocking pool. The web UI's crop
//! editor (pan, zoom, rotate) is not ported: the picture is cropped around its centre.

use std::io::Cursor;
use std::sync::Arc;

use iced::widget::image::Handle;
use image::{imageops::FilterType, DynamicImage, ImageFormat};

/// What a picked picture is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// A server icon: 256 px square, at most `ICON_BYTES`.
    Icon,
    /// A banner: 960 by 540, at most `BANNER_BYTES` (`dissent_events::picture::MAX_BANNER_BYTES`).
    Banner,
}

pub const ICON_SIDE: u32 = 256;
pub const BANNER_W: u32 = 960;
pub const BANNER_H: u32 = 540;
/// The engine's cap for an icon (`MAX_PICTURE_BYTES`), with room to spare.
pub const ICON_BYTES: usize = 200 * 1024;
pub const BANNER_BYTES: usize = 512 * 1024;

/// A prepared picture: the bytes to publish and a handle to preview them.
#[derive(Clone, Debug)]
pub struct Prepared {
    pub bytes: Arc<Vec<u8>>,
    pub preview: Handle,
}

/// Crops `img` around its centre to `w:h`.
fn crop_centre(img: &DynamicImage, w: u32, h: u32) -> DynamicImage {
    let (iw, ih) = (img.width(), img.height());
    // The largest w:h box that fits.
    let (cw, ch) = if u64::from(iw) * u64::from(h) > u64::from(ih) * u64::from(w) {
        ((u64::from(ih) * u64::from(w) / u64::from(h)) as u32, ih)
    } else {
        (iw, (u64::from(iw) * u64::from(h) / u64::from(w)) as u32)
    };
    img.crop_imm((iw - cw) / 2, (ih - ch) / 2, cw.max(1), ch.max(1))
}

fn encode(img: &DynamicImage, format: ImageFormat) -> Result<Vec<u8>, String> {
    let mut out = Cursor::new(Vec::new());
    match format {
        ImageFormat::Jpeg => {
            let rgb = DynamicImage::ImageRgb8(img.to_rgb8());
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85).encode_image(&rgb).map_err(|e| e.to_string())?;
        }
        _ => img.write_to(&mut out, format).map_err(|e| e.to_string())?,
    }
    Ok(out.into_inner())
}

/// Decodes, crops, scales and encodes `bytes` for `shape`. Blocking: run it on the blocking pool.
pub fn prepare_blocking(bytes: &[u8], shape: Shape) -> Result<Prepared, String> {
    let img = image::load_from_memory(bytes).map_err(|_| "That file is not a picture Dissent can read.".to_string())?;
    let (w, h, cap) = match shape {
        Shape::Icon => (ICON_SIDE, ICON_SIDE, ICON_BYTES),
        Shape::Banner => (BANNER_W, BANNER_H, BANNER_BYTES),
    };
    let img = crop_centre(&img, w, h).resize_exact(w, h, FilterType::Lanczos3);
    // PNG keeps an icon's transparency; a photo that is too large as PNG goes as JPEG.
    let mut out = encode(&img, ImageFormat::Png)?;
    if out.len() > cap {
        out = encode(&img, ImageFormat::Jpeg)?;
    }
    if out.len() > cap {
        return Err(format!("The picture is still over {} KB once cropped.", cap / 1024));
    }
    let rgba = img.to_rgba8();
    let preview = Handle::from_rgba(rgba.width(), rgba.height(), rgba.into_raw());
    Ok(Prepared { bytes: Arc::new(out), preview })
}

/// Asks for a picture with the system file dialog and prepares it. `Ok(None)` when the user cancelled.
pub async fn pick(shape: Shape) -> Result<Option<Prepared>, String> {
    let Some(file) = rfd::AsyncFileDialog::new()
        .set_title(if shape == Shape::Icon { "Choose a server icon" } else { "Choose a banner" })
        .add_filter("Pictures", &["png", "jpg", "jpeg", "webp", "gif"])
        .pick_file()
        .await
    else {
        return Ok(None);
    };
    let bytes = file.read().await;
    prepare(bytes, shape).await.map(Some)
}

/// [`prepare_blocking`] on the blocking pool.
pub async fn prepare(bytes: Vec<u8>, shape: Shape) -> Result<Prepared, String> {
    tokio::task::spawn_blocking(move || prepare_blocking(&bytes, shape)).await.map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let img = DynamicImage::ImageRgba8(image::RgbaImage::from_fn(w, h, |x, y| image::Rgba([(x % 256) as u8, (y % 256) as u8, 90, 255])));
        encode(&img, ImageFormat::Png).expect("png")
    }

    #[test]
    fn an_icon_is_a_256_square_and_a_banner_960_by_540_under_their_caps() {
        for (shape, w, h, cap) in [(Shape::Icon, ICON_SIDE, ICON_SIDE, ICON_BYTES), (Shape::Banner, BANNER_W, BANNER_H, BANNER_BYTES)] {
            let p = prepare_blocking(&png(1200, 500), shape).expect("prepared");
            let back = image::load_from_memory(&p.bytes).expect("decodes");
            assert_eq!((back.width(), back.height()), (w, h));
            assert!(p.bytes.len() <= cap);
        }
        assert!(prepare_blocking(b"not a picture", Shape::Icon).is_err());
    }

    #[test]
    fn the_crop_keeps_the_centre() {
        let img = DynamicImage::ImageRgba8(image::RgbaImage::new(400, 100));
        let c = crop_centre(&img, 1, 1);
        assert_eq!((c.width(), c.height()), (100, 100));
        let c = crop_centre(&img, 16, 9);
        assert_eq!((c.width(), c.height()), (177, 100));
    }
}
