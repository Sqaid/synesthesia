//! Makes the picture for a key out of a video's thumbnail.

use jpeg_decoder::{Decoder, PixelFormat};
use std::{
    fs::{self, File},
    io::BufWriter,
    path::Path,
};

/// Thumbnails are wide and keys are square, so this keeps the middle.
pub fn for_key(thumbnail: &Path, key: &Path) -> Result<(), String> {
    let failed = |e: &dyn std::fmt::Display| format!("The thumbnail can't be used: {e}");
    let data = fs::read(thumbnail).map_err(|e| failed(&e))?;
    let mut decoder = Decoder::new(&data[..]);
    let pixels = decoder.decode().map_err(|e| failed(&e))?;
    let info = decoder.info().ok_or_else(|| failed(&"it is empty"))?;
    let (colour, bytes) = match info.pixel_format {
        PixelFormat::RGB24 => (png::ColorType::Rgb, 3),
        PixelFormat::L8 => (png::ColorType::Grayscale, 1),
        _ => return Err(failed(&"its colours are in an unknown format")),
    };
    let (side, middle) = middle(&pixels, info.width as usize, info.height as usize, bytes);

    let file = File::create(key).map_err(|e| failed(&e))?;
    let mut out = png::Encoder::new(BufWriter::new(file), side as u32, side as u32);
    out.set_color(colour);
    out.set_depth(png::BitDepth::Eight);
    out.write_header().and_then(|mut w| w.write_image_data(&middle)).map_err(|e| failed(&e))
}

/// The biggest square in the middle, and how long its sides are.
fn middle(pixels: &[u8], width: usize, height: usize, bytes: usize) -> (usize, Vec<u8>) {
    let side = width.min(height);
    let (left, top) = ((width - side) / 2, (height - side) / 2);
    let rows = pixels.chunks_exact(width * bytes).skip(top).take(side);
    (side, rows.flat_map(|row| &row[left * bytes..(left + side) * bytes]).copied().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_middle() {
        let wide = [0, 1, 2, 3, 10, 11, 12, 13];
        assert_eq!(middle(&wide, 4, 2, 1), (2, vec![1, 2, 11, 12]));
        assert_eq!(middle(&wide, 2, 4, 1), (2, vec![2, 3, 10, 11]));
        assert_eq!(middle(&[1, 2, 3, 4, 5, 6, 7, 8, 9], 3, 1, 3), (1, vec![4, 5, 6]));
    }

    #[test]
    fn something_else_is_explained() {
        let file = std::env::temp_dir().join(format!("synesthesia-picture-{}.jpg", std::process::id()));
        fs::write(&file, "not a picture").unwrap();
        let result = for_key(&file, &file.with_extension("png"));
        fs::remove_file(&file).unwrap();
        assert!(result.unwrap_err().contains("thumbnail"));
        assert!(!file.with_extension("png").exists());
    }
}
