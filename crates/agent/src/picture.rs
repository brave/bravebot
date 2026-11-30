//! Scaling a picture down, for the two gestures that carry one: a paste ([`crate::turn`]) and a drop
//! ([`crate::workspace::Workspace::read_dropped_attachment`]).
//!
//! The pixels are decoded and re-encoded and never looked at: nothing here branches on what a
//! picture shows. What is read is the header's canvas size and the file's length, which are facts
//! about the file's shape and not about what it says. The caller decides which gesture's bytes
//! come here, so a picture read by `read_file` or by a tool never does.

use std::io::Cursor;

/// The longest side, in pixels, a picture is scaled down to.
pub const DOWNSCALED_SIDE: u32 = 2048;

/// The largest canvas a picture may declare and still be decoded to be scaled down.
pub const MAX_DECODED_SIDE: u32 = 16384;

/// The most memory a decode of a picture to be scaled down may allocate.
pub const MAX_DECODE_ALLOC_BYTES: u64 = 512 * 1024 * 1024;

fn reader(bytes: &[u8]) -> Option<image::ImageReader<Cursor<&[u8]>>> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_DECODED_SIDE);
    limits.max_image_height = Some(MAX_DECODED_SIDE);
    limits.max_alloc = Some(MAX_DECODE_ALLOC_BYTES);
    reader.limits(limits);
    Some(reader)
}

/// The longer side, in pixels, of the canvas `bytes` declares, or `None` where they are not a
/// picture this build can decode (GIF and WebP have no codec here, and a damaged header names no
/// canvas). Only the header is read, so no pixel is allocated.
pub fn longest_side(bytes: &[u8]) -> Option<u32> {
    let (width, height) = reader(bytes)?.into_dimensions().ok()?;
    Some(width.max(height))
}

/// A picture scaled so its longest side is at most [`DOWNSCALED_SIDE`] and encoded as PNG, or
/// `None` where it will not decode within the limits.
///
/// A picture already inside that side is re-encoded at its own size and never enlarged. The media
/// type of the result is the caller's own literal, `image/png`.
pub fn downscaled(bytes: &[u8]) -> Option<Vec<u8>> {
    let decoded = reader(bytes)?.decode().ok()?;
    let scaled = if decoded.width().max(decoded.height()) > DOWNSCALED_SIDE {
        decoded.resize(
            DOWNSCALED_SIDE,
            DOWNSCALED_SIDE,
            image::imageops::FilterType::Triangle,
        )
    } else {
        decoded
    };
    let mut out = Vec::new();
    scaled
        .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
        .ok()?;
    Some(out)
}

/// What a paste over [`crate::turn::MAX_PASTED_IMAGE_BYTES`] becomes: the picture [`downscaled`],
/// kept only when the result is within that cap, or `None` where it will not decode or is still
/// over. The terminal and the desktop window both call this, so the two hold a paste to one rule.
///
/// The comparison is of the result's length against the cap, a fact about the file's shape.
pub fn pasted_within_cap(bytes: &[u8]) -> Option<Vec<u8>> {
    downscaled(bytes).filter(|smaller| smaller.len() <= crate::turn::MAX_PASTED_IMAGE_BYTES)
}

#[cfg(test)]
#[expect(clippy::expect_used, reason = "a test fails by panicking")]
#[expect(
    clippy::cast_possible_truncation,
    reason = "the fixtures cut a generator's state to a byte of noise on purpose"
)]
mod tests {
    use super::*;
    use crate::turn::MAX_PASTED_IMAGE_BYTES;

    /// A PNG of low-entropy noise, `side` pixels square, over the cap yet small once scaled.
    fn oversized_png(side: u32) -> Vec<u8> {
        let mut state = 0x2545_f491_u32;
        let noise = image::RgbImage::from_fn(side, side, |_, _| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            image::Rgb([
                (state >> 20) as u8 & 0x3f,
                (state >> 12) as u8 & 0x3f,
                (state >> 4) as u8 & 0x3f,
            ])
        });
        let mut out = Vec::new();
        noise
            .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
            .expect("a PNG encodes");
        assert!(
            out.len() > MAX_PASTED_IMAGE_BYTES,
            "the fixture must be over the cap"
        );
        out
    }

    /// A PNG of full-entropy RGBA noise, `side` pixels square, that stays over the cap once scaled.
    fn incompressible_png(side: u32) -> Vec<u8> {
        let mut state = 0x9e37_79b9_u32;
        let noise = image::RgbaImage::from_fn(side, side, |_, _| {
            let mut next = || {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (state >> 16) as u8
            };
            image::Rgba([next(), next(), next(), next()])
        });
        let mut out = Vec::new();
        noise
            .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
            .expect("a PNG encodes");
        assert!(
            out.len() > MAX_PASTED_IMAGE_BYTES,
            "the fixture must be over the cap"
        );
        out
    }

    #[test]
    fn a_paste_over_the_cap_is_scaled_to_a_png_within_it() {
        let scaled = pasted_within_cap(&oversized_png(2800)).expect("the picture was not kept");
        assert!(scaled.len() <= MAX_PASTED_IMAGE_BYTES);
        let decoded = image::load_from_memory_with_format(&scaled, image::ImageFormat::Png)
            .expect("the result is a PNG that decodes");
        assert_eq!(decoded.width().max(decoded.height()), DOWNSCALED_SIDE);
    }

    #[test]
    fn a_paste_that_will_not_decode_is_not_kept() {
        assert_eq!(
            pasted_within_cap(&vec![0u8; MAX_PASTED_IMAGE_BYTES + 1]),
            None
        );
    }

    #[test]
    fn a_paste_still_over_the_cap_once_scaled_is_not_kept() {
        let noisy = incompressible_png(2400);
        let scaled = downscaled(&noisy).expect("the fixture decodes");
        assert!(
            scaled.len() > MAX_PASTED_IMAGE_BYTES,
            "the scaled fixture must still be over the cap"
        );
        assert_eq!(pasted_within_cap(&noisy), None);
    }
}
