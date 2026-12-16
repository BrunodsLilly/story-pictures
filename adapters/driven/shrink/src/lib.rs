//! Makes smaller copies of pictures, as JPEG. The only crate that decodes them.

use std::io::Cursor;

use domain::{Image, ImageFormat, SizeLimit};
use image::{
    DynamicImage, ImageDecoder, ImageEncoder, ImageReader, RgbImage, codecs::jpeg::JpegEncoder,
    imageops::FilterType,
};
use ports::driven::{PortError, PortResult, Shrinker};

/// Tried in order until the copy is light enough. If none is, the picture gets
/// smaller, because a lower quality than this shows.
const QUALITIES: &[u8] = &[90, 82, 74, 66];
/// Below this a copy is of no use.
const SMALLEST_SIDE: u32 = 64;

pub struct JpegShrinker;

impl Shrinker for JpegShrinker {
    fn shrink(&self, image: &Image, limit: SizeLimit) -> PortResult<Option<Image>> {
        if image.format == ImageFormat::Svg {
            return Ok(None);
        }
        let failed = |e: image::ImageError| PortError::new("making a smaller copy of a picture", e);
        let mut decoder = ImageReader::new(Cursor::new(&image.bytes))
            .with_guessed_format()
            .map_err(|e| failed(e.into()))?
            .into_decoder()
            .map_err(failed)?;
        let (width, height) = decoder.dimensions();
        if width.max(height) <= limit.long_side && image.bytes.len() <= limit.bytes {
            return Ok(None);
        }
        // A phone's photo may lie on its side, with a note to turn it. The copy
        // carries no note, so it is turned here.
        let turn = decoder.orientation().map_err(failed)?;
        let colors = decoder.icc_profile().map_err(failed)?.filter(|p| is_rgb(p));
        let mut picture = DynamicImage::from_decoder(decoder).map_err(failed)?;
        picture.apply_orientation(turn);
        let picture = DynamicImage::ImageRgb8(on_white(picture));

        let mut side = width.max(height).min(limit.long_side);
        while side >= SMALLEST_SIDE.min(limit.long_side) {
            let copy = if side < width.max(height) {
                picture.resize(side, side, FilterType::Lanczos3).into_rgb8()
            } else {
                picture.to_rgb8()
            };
            for &quality in QUALITIES {
                let bytes = jpeg(&copy, quality, colors.as_deref()).map_err(failed)?;
                if bytes.len() <= limit.bytes {
                    return Ok(Some(Image {
                        format: ImageFormat::Jpeg,
                        bytes,
                    }));
                }
            }
            side = side * 3 / 4;
        }
        Err(PortError::new(
            "making a smaller copy of a picture",
            format!("it does not fit in {} bytes", limit.bytes),
        ))
    }
}

/// JPEG has no transparency, and a sheet or a page is white.
fn on_white(picture: DynamicImage) -> RgbImage {
    if !picture.color().has_alpha() {
        return picture.into_rgb8();
    }
    let picture = picture.into_rgba8();
    RgbImage::from_fn(picture.width(), picture.height(), |x, y| {
        let [r, g, b, alpha] = picture.get_pixel(x, y).0;
        let alpha = u32::from(alpha);
        let over = |c: u8| ((u32::from(c) * alpha + 255 * (255 - alpha)) / 255) as u8;
        image::Rgb([over(r), over(g), over(b)])
    })
}

/// The copy is always RGB, so a profile for gray or for ink would spoil it.
fn is_rgb(profile: &[u8]) -> bool {
    profile.get(16..20) == Some(b"RGB ")
}

fn jpeg(
    picture: &RgbImage,
    quality: u8,
    colors: Option<&[u8]>,
) -> Result<Vec<u8>, image::ImageError> {
    let mut bytes = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut bytes, quality);
    if let Some(profile) = colors {
        // Without it the colors are only a little off, so a refusal is no reason to stop.
        let _ = encoder.set_icc_profile(profile.to_vec());
    }
    encoder.encode_image(picture)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat as Kind, Rgb, Rgba, RgbaImage};

    const SHEET: SizeLimit = SizeLimit {
        long_side: 1_536,
        bytes: 1_000_000,
    };

    fn png(picture: impl Into<DynamicImage>) -> Image {
        let mut bytes = Cursor::new(Vec::new());
        picture.into().write_to(&mut bytes, Kind::Png).unwrap();
        Image::from_bytes(bytes.into_inner()).unwrap()
    }

    /// The hardest picture to compress: every pixel has a color of its own.
    fn noise(width: u32, height: u32) -> RgbImage {
        let mut seed = 1_u32;
        RgbImage::from_fn(width, height, |_, _| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let [a, b, c, _] = seed.to_be_bytes();
            Rgb([a, b, c])
        })
    }

    fn open(image: &Image) -> DynamicImage {
        image::load_from_memory(&image.bytes).unwrap()
    }

    #[test]
    fn a_huge_sheet_fits_and_keeps_its_shape() {
        let sheet = png(noise(2_000, 1_000));
        assert!(sheet.bytes.len() > 5_000_000);
        let before = sheet.clone();
        let copy = JpegShrinker.shrink(&sheet, SHEET).unwrap().unwrap();
        assert_eq!(sheet, before);
        assert_eq!(copy.format, ImageFormat::Jpeg);
        assert_eq!(Image::from_bytes(copy.bytes.clone()), Some(copy.clone()));
        assert!(copy.bytes.len() <= SHEET.bytes, "{copy:?}");
        let copy = open(&copy);
        assert!(copy.width() <= SHEET.long_side);
        assert_eq!(copy.width(), copy.height() * 2);
    }

    #[test]
    fn a_light_picture_with_too_many_pixels_is_made_smaller() {
        let wide = png(RgbImage::from_pixel(3_000, 100, Rgb([9, 99, 199])));
        assert!(wide.bytes.len() < SHEET.bytes);
        let copy = open(&JpegShrinker.shrink(&wide, SHEET).unwrap().unwrap());
        assert_eq!((copy.width(), copy.height()), (1_536, 51));
        let Rgb([r, g, b]) = *copy.to_rgb8().get_pixel(700, 25);
        assert!(r.abs_diff(9) < 4 && g.abs_diff(99) < 4 && b.abs_diff(199) < 4);
    }

    #[test]
    fn what_fits_is_left_alone() {
        let small = png(RgbImage::from_pixel(1_536, 10, Rgb([1, 2, 3])));
        assert_eq!(JpegShrinker.shrink(&small, SHEET).unwrap(), None);
        let drawing = Image::from_bytes(b"<svg/>".to_vec()).unwrap();
        let tiny = SizeLimit {
            long_side: 1,
            bytes: 1,
        };
        assert_eq!(JpegShrinker.shrink(&drawing, tiny).unwrap(), None);
    }

    #[test]
    fn see_through_parts_turn_white() {
        let clear = png(RgbaImage::from_pixel(2_000, 20, Rgba([0, 0, 0, 0])));
        let copy = open(&JpegShrinker.shrink(&clear, SHEET).unwrap().unwrap());
        assert_eq!(*copy.to_rgb8().get_pixel(9, 9), Rgb([255, 255, 255]));
    }

    #[test]
    fn a_photo_on_its_side_is_turned_up() {
        let mut bytes = Vec::new();
        let mut encoder = JpegEncoder::new(&mut bytes);
        // A TIFF header and one entry: orientation 6, a quarter turn.
        let turned = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
        encoder.set_exif_metadata(turned.to_vec()).unwrap();
        encoder.encode_image(&noise(1_800, 900)).unwrap();
        let photo = Image::from_bytes(bytes).unwrap();
        let copy = open(&JpegShrinker.shrink(&photo, SHEET).unwrap().unwrap());
        assert_eq!(copy.height(), copy.width() * 2);
    }

    #[test]
    fn a_broken_picture_or_an_impossible_limit_is_an_error() {
        let broken = Image::from_bytes(b"\x89PNG\r\n\x1a\n not really".to_vec()).unwrap();
        assert!(JpegShrinker.shrink(&broken, SHEET).is_err());
        let nothing = SizeLimit {
            long_side: 100,
            bytes: 10,
        };
        let error = JpegShrinker.shrink(&png(noise(200, 200)), nothing);
        assert!(error.unwrap_err().to_string().contains("does not fit"));
    }
}
