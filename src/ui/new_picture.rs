//! Turning a file the person chose into a profile picture or the cover of a playlist.

use std::{io::Cursor, path::Path, sync::Arc};

use gpui_kit::{App, AppContext, Image, ImageFormat, PathPromptOptions, Task};
use image::{
    DynamicImage, ImageDecoder, ImageReader, codecs::jpeg::JpegEncoder, imageops::FilterType,
};

/// Spotify takes nothing smaller.
pub const MIN_SIZE: u32 = 300;
/// Plenty for a picture that is mostly shown small, and well within Spotify's 10 MB.
const MAX_SIZE: u32 = 1024;
/// Larger images shrink to this along their short side, which leaves room to zoom in.
const WORKING_SIZE: u32 = 2000;
const JPEG_QUALITY: u8 = 90;

#[derive(Debug, PartialEq)]
pub enum PictureProblem {
    Unreadable,
    TooSmall,
}

impl PictureProblem {
    pub fn message(&self) -> &'static str {
        match self {
            PictureProblem::Unreadable => t!("Use a JPEG, PNG, or WebP image."),
            PictureProblem::TooSmall => t!("Use an image of at least 300 × 300 pixels."),
        }
    }
}

/// Lets the person choose an image file. Nothing comes of it if they change their mind.
pub fn choose_picture(cx: &mut App) -> Task<Option<Result<NewPicture, PictureProblem>>> {
    let chosen = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some(t!("Choose").into()),
    });
    cx.background_spawn(async move {
        let path = chosen.await.ok()?.ok()??.into_iter().next()?;
        Some(NewPicture::read(&path))
    })
}

/// An image to cut a picture from.
#[derive(Clone)]
pub struct NewPicture {
    pixels: Arc<DynamicImage>,
    /// All of it, to show while choosing the part to use.
    pub preview: Arc<Image>,
}

/// A part of an image, in its pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Square {
    pub x: u32,
    pub y: u32,
    pub side: u32,
}

impl NewPicture {
    pub fn read(path: &Path) -> Result<Self, PictureProblem> {
        let unreadable = |_| PictureProblem::Unreadable;
        let mut decoder = ImageReader::open(path)
            .and_then(ImageReader::with_guessed_format)
            .map_err(|_| PictureProblem::Unreadable)?
            .into_decoder()
            .map_err(unreadable)?;
        // Phones save photos sideways and note which way is up.
        let orientation = decoder.orientation().map_err(unreadable)?;
        let mut image = DynamicImage::from_decoder(decoder).map_err(unreadable)?;
        image.apply_orientation(orientation);
        Self::new(image)
    }

    fn new(mut image: DynamicImage) -> Result<Self, PictureProblem> {
        let short = image.width().min(image.height());
        if short < MIN_SIZE {
            return Err(PictureProblem::TooSmall);
        }
        if short > WORKING_SIZE {
            let shrink = |length| (length as u64 * WORKING_SIZE as u64 / short as u64) as u32;
            let (width, height) = (shrink(image.width()), shrink(image.height()));
            image = image.resize_exact(width, height, FilterType::Triangle);
        }
        let preview = encode(&image)?;
        Ok(Self {
            pixels: Arc::new(image),
            preview,
        })
    }

    /// Width and height.
    pub fn size(&self) -> (u32, u32) {
        (self.pixels.width(), self.pixels.height())
    }

    /// The finished picture. Takes a moment, so not for the interface's thread.
    pub fn cut(&self, square: Square) -> Result<Arc<Image>, PictureProblem> {
        encode(&self.part(square))
    }

    /// The same, but always a JPEG. That is all Spotify takes for playlists.
    pub fn cut_jpeg(&self, square: Square) -> Result<Arc<Image>, PictureProblem> {
        let part = self.part(square);
        if !part.color().has_alpha() {
            return encode(&part);
        }
        // What shines through is black, as in Spotify's own apps.
        let mut pixels = part.to_rgba8();
        for pixel in pixels.pixels_mut() {
            let alpha = u16::from(pixel.0[3]);
            for color in &mut pixel.0[..3] {
                *color = (u16::from(*color) * alpha / 255) as u8;
            }
        }
        encode(&DynamicImage::from(pixels).to_rgb8().into())
    }

    fn part(&self, Square { x, y, side }: Square) -> DynamicImage {
        let mut image = self.pixels.crop_imm(x, y, side, side);
        if side > MAX_SIZE {
            image = image.resize_exact(MAX_SIZE, MAX_SIZE, FilterType::Lanczos3);
        }
        image
    }
}

fn encode(image: &DynamicImage) -> Result<Arc<Image>, PictureProblem> {
    let mut bytes = Vec::new();
    // JPEG has no transparency.
    let (format, encoded) = if image.color().has_alpha() {
        let encoded = image.write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png);
        (ImageFormat::Png, encoded)
    } else {
        let encoder = JpegEncoder::new_with_quality(&mut bytes, JPEG_QUALITY);
        (
            ImageFormat::Jpeg,
            image.to_rgb8().write_with_encoder(encoder),
        )
    };
    encoded.map_err(|_| PictureProblem::Unreadable)?;
    Ok(Arc::new(Image::from_bytes(format, bytes)))
}

#[cfg(test)]
mod tests {
    use image::{Rgb, RgbImage, Rgba, RgbaImage};

    use super::*;

    fn decode(image: &Image) -> DynamicImage {
        image::load_from_memory(&image.bytes).unwrap()
    }

    #[test]
    fn the_chosen_part_becomes_the_picture() {
        // Red on the left, blue on the right.
        let pixels = RgbImage::from_fn(800, 400, |x, _| {
            Rgb(if x < 400 { [255, 0, 0] } else { [0, 0, 255] })
        });
        let picture = NewPicture::new(pixels.into()).unwrap();
        let right = Square {
            x: 400,
            y: 0,
            side: 400,
        };
        let cut = decode(&picture.cut(right).unwrap()).to_rgb8();
        assert_eq!(cut.dimensions(), (400, 400));
        let Rgb([red, _, blue]) = *cut.get_pixel(5, 200);
        assert!(red < 20 && blue > 235);
    }

    #[test]
    fn covers_are_jpegs_with_black_behind_them() {
        let clear = RgbaImage::from_pixel(300, 300, Rgba([255, 255, 255, 0]));
        let all = Square {
            x: 0,
            y: 0,
            side: 300,
        };
        let cover = NewPicture::new(clear.into())
            .unwrap()
            .cut_jpeg(all)
            .unwrap();
        assert_eq!(cover.format, ImageFormat::Jpeg);
        assert!(decode(&cover).to_rgb8().get_pixel(9, 9).0 < [5, 5, 5]);
    }

    #[test]
    fn sizes_are_kept_reasonable() {
        let photo = NewPicture::new(DynamicImage::new_rgb8(6000, 4000)).unwrap();
        assert_eq!(photo.size(), (3000, 2000));
        let all = Square {
            x: 0,
            y: 0,
            side: 2000,
        };
        let cut = photo.cut(all).unwrap();
        assert_eq!(
            (cut.format, decode(&cut).width()),
            (ImageFormat::Jpeg, 1024)
        );

        let drawing = NewPicture::new(DynamicImage::new_rgba8(300, 500)).unwrap();
        assert_eq!(
            (drawing.preview.format, drawing.size()),
            (ImageFormat::Png, (300, 500))
        );
    }

    #[test]
    fn a_picture_spotify_would_refuse_is_caught_first() {
        let tiny = NewPicture::new(DynamicImage::new_rgb8(1000, 299));
        assert_eq!(tiny.err(), Some(PictureProblem::TooSmall));

        let not_an_image = NewPicture::read(Path::new(file!()));
        assert_eq!(not_an_image.err(), Some(PictureProblem::Unreadable));
    }
}
