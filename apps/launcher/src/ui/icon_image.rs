//! Addon icons decoded once and kept at the size they are drawn, whatever size the author uploaded. The
//! decoding and shrinking run on GPUI's background threads, and the full-size pixels are freed right after.
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use gpui_kit::{App, Asset, AssetLogger, Image, ImageCacheError, ImageSource, RenderImage, Window};
use image::imageops::{FilterType, resize};
use image::{Frame, GenericImageView, Rgba, RgbaImage};

/// The longest side kept for an icon, in screen pixels: enough for the largest one, 124 px on an addon's page,
/// on a PC window at 200%. A bigger interface doubles it as often as it needs.
const ICON: u32 = 256;
/// The most any copy keeps: the faint picture behind a trending card is about this wide on a 4K screen at 200%.
const MOST: u32 = 1024;

#[derive(Clone)]
struct Wanted {
    image: Arc<Image>,
    side: u32,
}

impl Hash for Wanted {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.image.hash(state);
        self.side.hash(state);
    }
}

enum Shrunk {}

impl Asset for Shrunk {
    type Source = Wanted;
    type Output = Result<Arc<RenderImage>, ImageCacheError>;

    fn load(wanted: Wanted, cx: &mut App) -> impl Future<Output = Self::Output> + Send + 'static {
        let svg = cx.svg_renderer();
        async move { Ok(shrink(wanted.image.to_image_data(svg)?, wanted.side)) }
    }
}

/// `image` for a square of `size`, in the layout units of [`crate::ui::scale::px`].
pub(crate) fn icon(image: Arc<Image>, size: f32) -> ImageSource {
    ImageSource::from(move |window: &mut Window, cx: &mut App| {
        let side = side_for(size * super::scale::current() * window.scale_factor());
        let image = image.clone();
        window.use_asset::<AssetLogger<Shrunk>>(&Wanted { image, side }, cx)
    })
}

/// `image` for the faint picture behind a card or a page's header.
pub(crate) fn backdrop(image: Arc<Image>) -> ImageSource {
    ImageSource::from(move |window: &mut Window, cx: &mut App| {
        let image = image.clone();
        window.use_asset::<AssetLogger<Shrunk>>(&Wanted { image, side: MOST }, cx)
    })
}

fn side_for(pixels: f32) -> u32 {
    let mut side = ICON;
    while side < MOST && (side as f32) < pixels {
        side *= 2;
    }
    side
}

/// `full` with its longest side at most `side`; a smaller picture stays as it is.
fn shrink(full: Arc<RenderImage>, side: u32) -> Arc<RenderImage> {
    let frames: Option<Vec<Frame>> = (0..full.frame_count())
        .map(|frame| {
            let small = shrink_frame(&Premultiplied::of(&full, frame)?, side)?;
            Some(Frame::from_parts(small, 0, 0, full.delay(frame)))
        })
        .collect();
    match frames {
        Some(frames) if !frames.is_empty() => Arc::new(RenderImage::new(frames)),
        _ => full,
    }
}

fn shrink_frame(source: &Premultiplied, side: u32) -> Option<RgbaImage> {
    let longest = source.width.max(source.height);
    if longest <= side {
        return None;
    }
    let fit = |length: u32| {
        let scaled = f64::from(length) * f64::from(side) / f64::from(longest);
        (scaled.round() as u32).max(1)
    };
    let mut small = resize(
        source,
        fit(source.width),
        fit(source.height),
        FilterType::Triangle,
    );
    for pixel in small.pixels_mut() {
        let alpha = u32::from(pixel.0[3]);
        if alpha > 0 && alpha < 255 {
            for colour in &mut pixel.0[..3] {
                *colour = ((u32::from(*colour) * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
    Some(small)
}

/// One frame read with its colours weighted by their alpha, so that the hidden colour of transparent pixels
/// doesn't bleed into the edges.
struct Premultiplied<'a> {
    width: u32,
    height: u32,
    bytes: &'a [u8],
}

impl<'a> Premultiplied<'a> {
    fn of(image: &'a RenderImage, frame: usize) -> Option<Self> {
        let size = image.size(frame);
        Some(Self {
            width: u32::try_from(size.width.0).ok()?,
            height: u32::try_from(size.height.0).ok()?,
            bytes: image.as_bytes(frame)?,
        })
    }
}

impl GenericImageView for Premultiplied<'_> {
    type Pixel = Rgba<u8>;

    fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    fn get_pixel(&self, x: u32, y: u32) -> Rgba<u8> {
        let at = (y as usize * self.width as usize + x as usize) * 4;
        let alpha = self.bytes[at + 3];
        let weighted = |colour: u8| ((u32::from(colour) * u32::from(alpha) + 127) / 255) as u8;
        Rgba([
            weighted(self.bytes[at]),
            weighted(self.bytes[at + 1]),
            weighted(self.bytes[at + 2]),
            alpha,
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::memory_image::rgba;
    use gpui_kit::{ImageFormat, TestAppContext};

    fn dimensions(image: &RenderImage) -> (i32, i32) {
        let size = image.size(0);
        (size.width.0, size.height.0)
    }

    fn plain(width: u32, height: u32, colour: [u8; 4]) -> Arc<RenderImage> {
        rgba(
            width,
            height,
            &colour.repeat(width as usize * height as usize),
            false,
        )
        .unwrap()
    }

    fn load(cx: &mut TestAppContext, bytes: Vec<u8>) -> Result<Arc<RenderImage>, ImageCacheError> {
        let wanted = Wanted {
            image: Arc::new(Image::from_bytes(ImageFormat::Png, bytes)),
            side: ICON,
        };
        cx.update(|cx| cx.fetch_asset::<AssetLogger<Shrunk>>(&wanted));
        cx.run_until_parked();
        cx.update(|cx| cx.fetch_asset::<AssetLogger<Shrunk>>(&wanted))
            .expect("the icon finished loading")
    }

    #[test]
    fn an_icon_keeps_256_pixels_until_the_screen_needs_more() {
        assert_eq!(side_for(48.), 256);
        assert_eq!(side_for(124. * 0.85 * 2.), 256);
        assert_eq!(side_for(124. * 1.3 * 2.), 512);
        assert_eq!(side_for(9000.), 1024);
    }

    #[test]
    fn a_wide_picture_keeps_its_shape() {
        let small = shrink(plain(1600, 900, [10, 20, 30, 255]), 256);
        assert_eq!(dimensions(&small), (256, 144));
        assert_eq!(&small.as_bytes(0).unwrap()[..4], &[30, 20, 10, 255]);
        assert_eq!(dimensions(&shrink(plain(2000, 1, [0; 4]), 256)), (256, 1));
    }

    #[test]
    fn a_small_picture_is_never_enlarged() {
        let icon = plain(200, 100, [1, 2, 3, 255]);
        assert_eq!(shrink(icon.clone(), 256).id, icon.id);
    }

    #[test]
    fn transparency_stays_and_hidden_colour_does_not_bleed() {
        let half = shrink(plain(512, 512, [200, 100, 50, 128]), 256);
        let pixel = &half.as_bytes(0).unwrap()[..4];
        assert_eq!(pixel[3], 128);
        for (got, want) in pixel.iter().zip([50u8, 100, 200]) {
            assert!(got.abs_diff(want) <= 1, "{pixel:?}");
        }

        let stripes: Vec<u8> = [[255, 0, 0, 255], [0, 255, 0, 0]].concat().repeat(512 * 512 / 2);
        let edges = shrink(rgba(512, 512, &stripes, false).unwrap(), 256);
        for pixel in edges.as_bytes(0).unwrap().chunks_exact(4) {
            assert_eq!(pixel[1], 0, "the hidden green shows: {pixel:?}");
            assert!((1..255).contains(&pixel[3]), "{pixel:?}");
        }
    }

    #[gpui_kit::test]
    fn a_large_file_is_kept_small(cx: &mut TestAppContext) {
        let mut png = std::io::Cursor::new(Vec::new());
        RgbaImage::from_pixel(3000, 2000, Rgba([10, 20, 30, 255]))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let icon = load(cx, png.into_inner()).unwrap();
        assert_eq!(dimensions(&icon), (256, 171));
    }

    #[gpui_kit::test]
    fn a_broken_file_is_an_error_and_not_a_crash(cx: &mut TestAppContext) {
        assert!(load(cx, b"\x89PNG\r\n\x1a\nnot a picture".to_vec()).is_err());
        assert!(load(cx, Vec::new()).is_err());
    }
}
