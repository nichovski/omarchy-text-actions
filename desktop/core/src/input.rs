use crate::Result;
use base64::{engine::general_purpose::STANDARD, Engine};
use image::{ImageDecoder, ImageReader};
use serde::{Deserialize, Serialize};
use std::io::Cursor;

pub const MAX_SELECTION_BYTES: usize = 200_000;
pub const MAX_IMAGE_BYTES: usize = 15_000_000;
pub const MAX_IMAGE_PIXELS: u64 = 40_000_000;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", content = "value", rename_all = "lowercase")]
pub enum Input {
    Text(String),
    Image(String),
}
impl Input {
    pub fn text(mut text: String) -> Result<Self> {
        let mut end = text.len().min(MAX_SELECTION_BYTES);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        Ok(Self::Text(text))
    }
    pub fn png(bytes: &[u8]) -> Result<Self> {
        validate_png(bytes)?;
        Ok(Self::Image(format!(
            "data:image/png;base64,{}",
            STANDARD.encode(bytes)
        )))
    }
    pub fn validate(&self) -> Result<()> {
        match self {
            Self::Text(text) => {
                anyhow::ensure!(
                    !text.is_empty() && text.len() <= MAX_SELECTION_BYTES,
                    "No text or selection too large"
                );
            }
            Self::Image(data) => {
                anyhow::ensure!(
                    data.len() <= MAX_IMAGE_BYTES.div_ceil(3) * 4 + 22,
                    "Screenshot too large"
                );
                let encoded = data
                    .strip_prefix("data:image/png;base64,")
                    .ok_or_else(|| anyhow::anyhow!("Expected a PNG data URL"))?;
                validate_png(&STANDARD.decode(encoded)?)?;
            }
        }
        Ok(())
    }
    pub fn is_image(&self) -> bool {
        matches!(self, Self::Image(_))
    }
}
pub fn validate_png(bytes: &[u8]) -> Result<()> {
    anyhow::ensure!(bytes.len() <= MAX_IMAGE_BYTES, "Screenshot exceeds 15 MB");
    let mut reader = ImageReader::with_format(Cursor::new(bytes), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16000);
    limits.max_image_height = Some(16000);
    limits.max_alloc = Some(MAX_IMAGE_PIXELS * 4);
    reader.limits(limits);
    let decoder = reader.into_decoder()?;
    let (width, height) = decoder.dimensions();
    anyhow::ensure!(
        u64::from(width) * u64::from(height) <= MAX_IMAGE_PIXELS,
        "Screenshot exceeds 40 million pixels"
    );
    image::DynamicImage::from_decoder(decoder)?;
    Ok(())
}
