//! A compositor's buffer, in whatever shm format it chose and possibly upside
//! down or turned, to upright BGRA rows with no padding, optionally smaller.

use wayland_client::protocol::wl_shm::Format;

use crate::Transform;

/// How the compositor laid out the buffer it asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Layout {
    pub format: Format,
    pub width: u32,
    pub height: u32,
    pub stride: u32,
}

impl Layout {
    pub fn bytes(&self) -> usize {
        self.stride as usize * self.height as usize
    }
}

/// A copied buffer and what it takes to read it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Raw<'a> {
    pub bytes: &'a [u8],
    pub layout: Layout,
    /// The rows are stored bottom first.
    pub y_invert: bool,
    pub transform: Transform,
}

/// Bytes a pixel, for the formats Mochi reads; `None` for the others.
pub(crate) fn pixel_size(format: Format) -> Option<usize> {
    use Format::*;
    match format {
        Argb8888 | Xrgb8888 | Abgr8888 | Xbgr8888 | Argb2101010 | Xrgb2101010 | Abgr2101010
        | Xbgr2101010 => Some(4),
        Rgb888 | Bgr888 => Some(3),
        _ => None,
    }
}

/// Which offered format to take: the one that copies straight to BGRA
/// first, then the others Mochi reads.
pub(crate) fn preference(format: Format) -> Option<u8> {
    use Format::*;
    Some(match format {
        Xrgb8888 | Argb8888 => 0,
        Xbgr8888 | Abgr8888 => 1,
        Rgb888 | Bgr888 => 2,
        Xrgb2101010 | Argb2101010 | Xbgr2101010 | Abgr2101010 => 3,
        _ => return None,
    })
}

/// Whether the format carries alpha; the X formats' fourth byte is junk.
fn has_alpha(format: Format) -> bool {
    use Format::*;
    matches!(format, Argb8888 | Abgr8888 | Argb2101010 | Abgr2101010)
}

/// One pixel, its bytes as they are in memory, as blue, green, red, alpha.
/// The formats name their channels from the high bit of a little-endian
/// word, so `Xrgb8888` is already blue, green, red, x in memory.
pub(crate) fn bgra(format: Format, pixel: &[u8], opaque: bool) -> [u8; 4] {
    use Format::*;
    let mut word = [0; 4];
    let len = pixel.len().min(4);
    word[..len].copy_from_slice(&pixel[..len]);
    let word = u32::from_le_bytes(word);
    let byte = |shift: u32| (word >> shift) as u8;
    // Ten bits a channel, back to eight.
    let ten = |shift: u32| ((((word >> shift) & 0x3ff) * 255 + 511) / 1023) as u8;
    let alpha = if opaque || !has_alpha(format) {
        255
    } else {
        match format {
            Argb2101010 | Abgr2101010 => ((word >> 30) * 85) as u8,
            _ => byte(24),
        }
    };
    match format {
        Abgr8888 | Xbgr8888 | Bgr888 => [byte(16), byte(8), byte(0), alpha],
        Argb2101010 | Xrgb2101010 => [ten(0), ten(10), ten(20), alpha],
        Abgr2101010 | Xbgr2101010 => [ten(20), ten(10), ten(0), alpha],
        // Argb8888, Xrgb8888 and Rgb888.
        _ => [byte(0), byte(8), byte(16), alpha],
    }
}

/// Whether the transform turns the buffer on its side.
pub(crate) fn turned(transform: Transform) -> bool {
    matches!(
        transform,
        Transform::Rotate90 | Transform::Rotate270 | Transform::Flipped90 | Transform::Flipped270
    )
}

/// The size as the screen shows it.
pub(crate) fn shown_size(layout: Layout, transform: Transform) -> (u32, u32) {
    if turned(transform) {
        (layout.height, layout.width)
    } else {
        (layout.width, layout.height)
    }
}

/// Where a pixel the screen shows at `x`, `y` is in a `width` by `height`
/// buffer: this undoes the screen's transform. Transform 90 shows the
/// buffer turned a quarter clockwise; flipped-90 mirrors it left to right
/// and turns it the other way. The same mapping as
/// `mochi-compositor/src/capture.rs`, checked against grim on Sway.
pub(crate) fn to_buffer(
    transform: Transform,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
) -> (u32, u32) {
    let (right, bottom) = (width - 1, height - 1);
    let (x, y) = match transform {
        Transform::Rotate90 | Transform::Flipped270 => (y, bottom - x),
        Transform::Rotate180 | Transform::Flipped180 => (right - x, bottom - y),
        Transform::Rotate270 | Transform::Flipped90 => (right - y, x),
        _ => (x, y),
    };
    match transform {
        Transform::Flipped
        | Transform::Flipped90
        | Transform::Flipped180
        | Transform::Flipped270 => (right - x, y),
        _ => (x, y),
    }
}

/// The largest size with `shown`'s aspect that fits in `max`, never bigger
/// than `shown` and never zero.
pub(crate) fn fit(shown: (u32, u32), max: Option<(u32, u32)>) -> (u32, u32) {
    let Some((max_width, max_height)) = max else {
        return shown;
    };
    let (width, height) = (shown.0.max(1), shown.1.max(1));
    let scale = (f64::from(max_width.max(1)) / f64::from(width))
        .min(f64::from(max_height.max(1)) / f64::from(height))
        .min(1.0);
    (
        ((f64::from(width) * scale).round() as u32).max(1),
        ((f64::from(height) * scale).round() as u32).max(1),
    )
}

/// The buffer upright, as BGRA rows of `out` size with no padding. A smaller
/// `out` samples the buffer; at half size or less each pixel averages four
/// samples, so text doesn't shimmer as much. `None` when the buffer is
/// shorter than its layout says or in a format Mochi can't read.
pub(crate) fn to_bgra(raw: &Raw<'_>, out: (u32, u32), opaque: bool) -> Option<Vec<u8>> {
    let layout = raw.layout;
    let size = pixel_size(layout.format)?;
    if layout.width == 0 || layout.height == 0 || raw.bytes.len() < layout.bytes() {
        return None;
    }
    if (layout.stride as usize) < layout.width as usize * size {
        return None;
    }
    let (out_width, out_height) = (out.0.max(1), out.1.max(1));
    let mut pixels = Vec::with_capacity(out_width as usize * out_height as usize * 4);
    let shown = shown_size(layout, raw.transform);

    // The common case: a whole, upright XRGB buffer is BGRA already.
    if shown == (out_width, out_height)
        && raw.transform == Transform::Normal
        && matches!(layout.format, Format::Xrgb8888 | Format::Argb8888)
    {
        let alpha = opaque || layout.format == Format::Xrgb8888;
        for row in 0..layout.height {
            let row = if raw.y_invert {
                layout.height - 1 - row
            } else {
                row
            };
            let start = row as usize * layout.stride as usize;
            let line = raw.bytes.get(start..start + layout.width as usize * 4)?;
            let at = pixels.len();
            pixels.extend_from_slice(line);
            if alpha {
                for pixel in pixels[at..].as_chunks_mut::<4>().0 {
                    pixel[3] = 255;
                }
            }
        }
        return Some(pixels);
    }

    let read = |x: u32, y: u32| -> [u8; 4] {
        let (x, y) = to_buffer(raw.transform, x, y, layout.width, layout.height);
        let y = if raw.y_invert {
            layout.height - 1 - y
        } else {
            y
        };
        let at = y as usize * layout.stride as usize + x as usize * size;
        raw.bytes
            .get(at..at + size)
            .map_or([0, 0, 0, 255], |pixel| bgra(layout.format, pixel, opaque))
    };
    let average = shown.0 >= out_width * 2 && shown.1 >= out_height * 2;
    // A sample's position in the shown image, in quarters of an output
    // pixel: 1 and 3 for the four samples, 2 for the centre.
    let at = |index: u32, quarter: u64, shown: u32, out: u32| -> u32 {
        let position = (u64::from(index) * 4 + quarter) * u64::from(shown) / (u64::from(out) * 4);
        (position as u32).min(shown - 1)
    };
    for y in 0..out_height {
        for x in 0..out_width {
            if average {
                let mut sum = [0u32; 4];
                for (qx, qy) in [(1, 1), (3, 1), (1, 3), (3, 3)] {
                    let pixel = read(
                        at(x, qx, shown.0, out_width),
                        at(y, qy, shown.1, out_height),
                    );
                    for (total, channel) in sum.iter_mut().zip(pixel) {
                        *total += u32::from(channel);
                    }
                }
                pixels.extend(sum.map(|total| ((total + 2) / 4) as u8));
            } else {
                pixels.extend(read(
                    at(x, 2, shown.0, out_width),
                    at(y, 2, shown.1, out_height),
                ));
            }
        }
    }
    Some(pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 3 by 2 XRGB buffer whose pixels are numbered by their red channel,
    /// with rows padded to 16 bytes.
    fn numbered() -> Vec<u8> {
        let mut bytes = Vec::new();
        for row in 0..2u8 {
            for column in 0..3u8 {
                bytes.extend_from_slice(&[0, 0, row * 3 + column, 0]);
            }
            bytes.extend_from_slice(&[0xee; 4]);
        }
        bytes
    }

    fn raw(bytes: &[u8], transform: Transform, y_invert: bool) -> Raw<'_> {
        Raw {
            bytes,
            layout: Layout {
                format: Format::Xrgb8888,
                width: 3,
                height: 2,
                stride: 16,
            },
            y_invert,
            transform,
        }
    }

    /// The red channels, row by row.
    fn reds(pixels: &[u8], width: u32) -> Vec<Vec<u8>> {
        pixels
            .chunks_exact(width as usize * 4)
            .map(|row| {
                row.as_chunks::<4>()
                    .0
                    .iter()
                    .map(|pixel| pixel[2])
                    .collect()
            })
            .collect()
    }

    fn upright(transform: Transform, y_invert: bool) -> Vec<Vec<u8>> {
        let bytes = numbered();
        let raw = raw(&bytes, transform, y_invert);
        let shown = shown_size(raw.layout, transform);
        let pixels = to_bgra(&raw, shown, true).unwrap_or_default();
        reds(&pixels, shown.0)
    }

    #[test]
    fn undoes_the_output_transform() {
        // The buffer:
        //   0 1 2
        //   3 4 5
        assert_eq!(upright(Transform::Normal, false), [[0, 1, 2], [3, 4, 5]]);
        assert_eq!(upright(Transform::Rotate180, false), [[5, 4, 3], [2, 1, 0]]);
        // A quarter turn clockwise.
        assert_eq!(
            upright(Transform::Rotate90, false),
            [[3, 0], [4, 1], [5, 2]]
        );
        assert_eq!(
            upright(Transform::Rotate270, false),
            [[2, 5], [1, 4], [0, 3]]
        );
        // Mirrored left to right first.
        assert_eq!(upright(Transform::Flipped, false), [[2, 1, 0], [5, 4, 3]]);
        assert_eq!(
            upright(Transform::Flipped90, false),
            [[0, 3], [1, 4], [2, 5]]
        );
    }

    #[test]
    fn flips_rows_stored_bottom_first() {
        assert_eq!(upright(Transform::Normal, true), [[3, 4, 5], [0, 1, 2]]);
        // The slow path flips them the same way.
        assert_eq!(upright(Transform::Rotate180, true), [[2, 1, 0], [5, 4, 3]]);
    }

    #[test]
    fn drops_padding_and_makes_x_formats_opaque() {
        let bytes = numbered();
        let raw = raw(&bytes, Transform::Normal, false);
        let pixels = to_bgra(&raw, (3, 2), false).unwrap_or_default();
        assert_eq!(pixels.len(), 3 * 2 * 4);
        assert!(
            pixels
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| pixel[3] == 255)
        );
        assert!(!pixels.contains(&0xee));
    }

    #[test]
    fn reads_each_format() {
        let word = u32::to_le_bytes(0x80_1e_2e_3e);
        assert_eq!(
            bgra(Format::Xrgb8888, &word, false),
            [0x3e, 0x2e, 0x1e, 255]
        );
        assert_eq!(
            bgra(Format::Argb8888, &word, false),
            [0x3e, 0x2e, 0x1e, 0x80]
        );
        assert_eq!(bgra(Format::Argb8888, &word, true), [0x3e, 0x2e, 0x1e, 255]);
        assert_eq!(
            bgra(Format::Abgr8888, &word, false),
            [0x1e, 0x2e, 0x3e, 0x80]
        );
        // Three bytes: blue, green, red in memory for RGB888.
        assert_eq!(bgra(Format::Rgb888, &[3, 2, 1], false), [3, 2, 1, 255]);
        assert_eq!(bgra(Format::Bgr888, &[1, 2, 3], false), [3, 2, 1, 255]);
        // Full red, half green, no blue, in ten bits.
        let ten = u32::to_le_bytes((0x3ff << 20) | (0x200 << 10));
        assert_eq!(bgra(Format::Xrgb2101010, &ten, false), [0, 128, 255, 255]);
        assert_eq!(bgra(Format::Xbgr2101010, &ten, false), [255, 128, 0, 255]);
        assert_eq!(pixel_size(Format::Bgr888), Some(3));
        assert_eq!(pixel_size(Format::Rgb565), None);
        assert!(preference(Format::Xrgb8888) < preference(Format::Abgr8888));
        assert_eq!(preference(Format::Rgb565), None);
    }

    #[test]
    fn fits_inside_the_largest_size() {
        assert_eq!(fit((1920, 1080), None), (1920, 1080));
        assert_eq!(fit((1920, 1080), Some((480, 480))), (480, 270));
        assert_eq!(fit((1080, 1920), Some((480, 480))), (270, 480));
        // Never bigger than the screen.
        assert_eq!(fit((800, 600), Some((4000, 4000))), (800, 600));
        assert_eq!(fit((10000, 1), Some((100, 100))), (100, 1));
    }

    #[test]
    fn a_small_copy_averages_and_keeps_its_aspect() {
        // 4 by 2: left half black, right half white.
        let mut bytes = Vec::new();
        for _ in 0..2 {
            for column in 0..4 {
                let value = if column < 2 { 0 } else { 255 };
                bytes.extend_from_slice(&[value, value, value, 0]);
            }
        }
        let raw = Raw {
            bytes: &bytes,
            layout: Layout {
                format: Format::Xrgb8888,
                width: 4,
                height: 2,
                stride: 16,
            },
            y_invert: false,
            transform: Transform::Normal,
        };
        let pixels = to_bgra(&raw, (2, 1), true).unwrap_or_default();
        assert_eq!(pixels, [0, 0, 0, 255, 255, 255, 255, 255]);
        // A 1 by 1 copy of it averages both halves.
        let pixels = to_bgra(&raw, (1, 1), true).unwrap_or_default();
        assert_eq!(pixels, [128, 128, 128, 255]);
    }

    #[test]
    fn refuses_a_short_buffer() {
        let raw = Raw {
            bytes: &[0; 8],
            layout: Layout {
                format: Format::Xrgb8888,
                width: 4,
                height: 2,
                stride: 16,
            },
            y_invert: false,
            transform: Transform::Normal,
        };
        assert!(to_bgra(&raw, (4, 2), true).is_none());
    }
}
