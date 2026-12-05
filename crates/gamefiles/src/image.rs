//! Decoding of the two payloads NosVibeBOT shows, and their encoding as PNG.

use png::{BitDepth, ColorType, Encoder};

use crate::MapGrid;

pub struct Image {
    width: u32,
    height: u32,
    color: ColorType,
    /// Row-major, 8 bits per channel.
    pixels: Vec<u8>,
}

impl Image {
    pub fn to_png(&self) -> Result<Vec<u8>, png::EncodingError> {
        let mut png = Vec::new();
        let mut encoder = Encoder::new(&mut png, self.width, self.height);
        encoder.set_color(self.color);
        encoder.set_depth(BitDepth::Eight);
        encoder.write_header()?.write_image_data(&self.pixels)?;
        Ok(png)
    }
}

/// The first frame of a sprite as RGBA.
///
/// A sprite is a `u8` frame count and one 12-byte descriptor per frame — `u16` width,
/// `u16` height, two `i16` placement coordinates, `u32` offset of the pixels — and each
/// pixel is a little-endian `A4R4G4B4` word.
pub fn first_frame(sprite: &[u8]) -> Option<Image> {
    if *sprite.first()? == 0 {
        return None;
    }
    let descriptor = sprite.get(1..13)?;
    let width = u16::from_le_bytes([descriptor[0], descriptor[1]]) as usize;
    let height = u16::from_le_bytes([descriptor[2], descriptor[3]]) as usize;
    let offset = u32::from_le_bytes(descriptor[8..12].try_into().unwrap()) as usize;
    if width == 0 || height == 0 {
        return None;
    }

    let words = sprite.get(offset..offset.checked_add(width * height * 2)?)?;
    // A 4-bit channel becomes 8 bits by repeating the nibble: 0xA -> 0xAA.
    let widen = |nibble: u8| nibble * 0x11;
    let pixels = words
        .as_chunks::<2>()
        .0
        .iter()
        .flat_map(|&[low, high]| [widen(high & 0x0f), widen(low >> 4), widen(low & 0x0f), widen(high >> 4)])
        .collect();
    Some(Image { width: width as u32, height: height as u32, color: ColorType::Rgba, pixels })
}

/// A map's cell grid as an image whose walkable cells are opaque white and whose other
/// cells are transparent.
pub fn map_layout(grid: &MapGrid) -> Image {
    let pixels = grid.walkable_cells().flat_map(|walkable| [0xff, if walkable { 0xff } else { 0 }]).collect();
    Image { width: grid.width.into(), height: grid.height.into(), color: ColorType::GrayscaleAlpha, pixels }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_the_first_frame_of_a_sprite() {
        // One 2x1 frame: opaque red, then half-transparent blue.
        let mut sprite = vec![1, 2, 0, 1, 0, 0, 0, 0, 0, 13, 0, 0, 0];
        sprite.extend([0x00, 0xff, 0x0f, 0x80]);
        let image = first_frame(&sprite).unwrap();
        assert_eq!((image.width, image.height), (2, 1));
        assert_eq!(image.pixels, [0xff, 0, 0, 0xff, 0, 0, 0xff, 0x88]);
    }

    #[test]
    fn rejects_a_sprite_whose_pixels_are_missing() {
        assert!(first_frame(&[1, 2, 0, 1, 0, 0, 0, 0, 0, 13, 0, 0, 0, 0x00]).is_none());
        assert!(first_frame(&[0]).is_none());
    }

    #[test]
    fn marks_walkable_cells_opaque() {
        let image = map_layout(&MapGrid::parse(&[2, 0, 1, 0, 0x00, 0x01]).unwrap());
        assert_eq!(image.pixels, [0xff, 0xff, 0xff, 0]);
    }
}
