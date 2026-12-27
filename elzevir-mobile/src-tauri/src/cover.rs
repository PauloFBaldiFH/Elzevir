use image::ImageFormat;
use std::io::Cursor;

const MAX_COVER_WIDTH: u32 = 900;
const MAX_COVER_HEIGHT: u32 = 1350;
const JPEG_QUALITY: u8 = 82;

pub fn compress_cover_jpeg(raw_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let img = image::load_from_memory(raw_bytes)
        .map_err(|e| format!("imagem inválida: {e}"))?;

    let resized = img.thumbnail(MAX_COVER_WIDTH, MAX_COVER_HEIGHT);

    let mut out = Cursor::new(Vec::new());
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY);
    encoder
        .encode_image(&resized)
        .map_err(|e| format!("falha ao comprimir JPEG: {e}"))?;

    let bytes = out.into_inner();
    if bytes.is_empty() {
        return Err("buffer JPEG vazio após compressão".to_string());
    }

    let _ = ImageFormat::Jpeg;
    Ok(bytes)
}
