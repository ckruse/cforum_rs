/* Copyright 2026 Christian Kruse
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU Affero General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU Affero General Public License for more details.
 *
 * You should have received a copy of the GNU Affero General Public License
 * along with this program.  If not, see <https://www.gnu.org/licenses/>.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

use std::fs::File;
use std::io::{BufWriter, Cursor, Write};
use std::path::{Path, PathBuf};

use cf_core::CoreError;
pub use clean_images_job::CleanImagesJob;
use image::codecs::gif::{GifDecoder, GifEncoder, Repeat};
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{self, PngEncoder};
use image::codecs::webp::WebPDecoder;
use image::imageops::{self, FilterType};
use image::{AnimationDecoder, DynamicImage, Frame, ImageDecoder, ImageError, ImageFormat, ImageReader, Limits};
pub use records::{ImagePage, ListedImage, Medium, get_image, image_messages, list_images};
pub use resize_image_job::ResizeImageJob;
use sqlx::PgConnection;
pub use upload::{Served, UploadError, delivery, guest_limit_reached, upload};

use crate::settings::Options;

mod clean_images_job;
mod records;
mod resize_image_job;
mod upload;

#[cfg(test)]
mod tests;

const MAX_DIMENSION: u32 = 8192;
const MAX_ALLOC: u64 = 256 * 1024 * 1024;
const MAX_GIF_FRAMES: u64 = 1000;
const MAX_GIF_PIXELS: u64 = 1 << 29;
const JPEG_QUALITY: u8 = 85;
const WEBP_QUALITY: f32 = 80.0;
const GIF_SPEED: i32 = 10;

const MAX_UPLOAD_MB: i64 = 15;
pub const BODY_LIMIT: usize = (MAX_UPLOAD_MB as usize + 1) * 1024 * 1024;

const DELIVERED: [&str; 7] = [
    "image/png",
    "image/jpeg",
    "image/gif",
    "image/webp",
    "image/svg+xml",
    "image/x-icon",
    "image/bmp",
];

const SCALABLE: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];

pub fn max_filesize_mb(settings: &Options) -> i64 {
    settings.max_image_filesize.unwrap_or(2).clamp(1, MAX_UPLOAD_MB)
}

pub fn max_upload_bytes(settings: &Options) -> i64 {
    max_filesize_mb(settings) * 1024 * 1024
}

pub fn is_delivered(content_type: &str) -> bool {
    DELIVERED.contains(&content_type)
}

pub fn is_scalable(content_type: &str) -> bool {
    SCALABLE.contains(&content_type)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Version {
    Thumb,
    Medium,
}

impl Version {
    const ALL: [Self; 2] = [Self::Thumb, Self::Medium];

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "thumb" => Some(Self::Thumb),
            "medium" => Some(Self::Medium),
            _ => None,
        }
    }

    fn bounds(self) -> (u32, u32) {
        match self {
            Self::Thumb => (100, 100),
            Self::Medium => (800, 600),
        }
    }

    fn dir(self) -> &'static str {
        match self {
            Self::Thumb => "thumb",
            Self::Medium => "medium",
        }
    }
}

pub fn path(media_dir: &Path, file_name: &str, version: Option<Version>) -> Option<PathBuf> {
    if file_name.is_empty() || file_name.contains(['/', '\\']) || file_name.starts_with('.') {
        return None;
    }

    match version {
        Some(version) => Some(media_dir.join(version.dir()).join(file_name)),
        None => Some(media_dir.join(file_name)),
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum MediaError {
    #[error("Das ist kein Bild im Format PNG, JPEG, GIF, SVG oder WebP.")]
    NotAnImage,
    #[error("Das Bild ist zu groß (höchstens 8192 × 8192 Pixel).")]
    TooLarge,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Inspected {
    pub content_type: &'static str,
    pub extension: &'static str,
}

fn limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    limits.max_alloc = Some(MAX_ALLOC);

    limits
}

pub fn inspect(bytes: &[u8]) -> Result<Inspected, MediaError> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| MediaError::NotAnImage)?;

    let Some(format) = reader.format() else {
        if is_svg(bytes) {
            return Ok(Inspected {
                content_type: "image/svg+xml",
                extension: "svg",
            });
        }

        return Err(MediaError::NotAnImage);
    };

    let (content_type, extension) = match format {
        ImageFormat::Png => ("image/png", "png"),
        ImageFormat::Jpeg => ("image/jpeg", "jpg"),
        ImageFormat::Gif => ("image/gif", "gif"),
        ImageFormat::WebP => ("image/webp", "webp"),
        _ => return Err(MediaError::NotAnImage),
    };

    reader.limits(limits());
    reader.into_dimensions().map_err(|error| match error {
        ImageError::Limits(_) => MediaError::TooLarge,
        _ => MediaError::NotAnImage,
    })?;

    Ok(Inspected {
        content_type,
        extension,
    })
}

fn is_svg(bytes: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };

    let mut rest = text.strip_prefix('\u{feff}').unwrap_or(text).trim_start();

    loop {
        let skipped = if rest.starts_with("<?") {
            rest.find("?>").map(|end| end + 2)
        } else if rest.starts_with("<!--") {
            rest.find("-->").map(|end| end + 3)
        } else if rest
            .get(..9)
            .is_some_and(|start| start.eq_ignore_ascii_case("<!doctype"))
        {
            doctype_end(rest)
        } else {
            break;
        };

        let Some(skipped) = skipped else {
            return false;
        };

        rest = rest[skipped..].trim_start();
    }

    rest.strip_prefix("<svg")
        .and_then(|after| after.chars().next())
        .is_some_and(|next| next.is_ascii_whitespace() || next == '>' || next == '/')
}

fn doctype_end(text: &str) -> Option<usize> {
    let mut depth = 0_u32;

    for (position, c) in text.char_indices() {
        match c {
            '[' => depth += 1,
            ']' => depth = depth.saturating_sub(1),
            '>' if depth == 0 => return Some(position + 1),
            _ => {}
        }
    }

    None
}

pub fn new_file_name(extension: &str) -> String {
    format!("{}.{extension}", uuid::Uuid::new_v4())
}

pub async fn store(media_dir: &Path, file_name: &str, bytes: &[u8]) -> std::io::Result<()> {
    let target = path(media_dir, file_name, None).ok_or(std::io::ErrorKind::InvalidInput)?;
    tokio::fs::create_dir_all(media_dir).await?;
    tokio::fs::write(target, bytes).await
}

pub async fn remove(media_dir: &Path, file_name: &str) {
    let versions = Version::ALL.map(Some);

    for version in std::iter::once(None).chain(versions) {
        let Some(target) = path(media_dir, file_name, version) else {
            return;
        };

        if let Err(error) = tokio::fs::remove_file(&target).await
            && error.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(%error, path = %target.display(), "could not remove image");
        }
    }
}

pub async fn delete(
    media_dir: &Path,
    medium: &Medium,
    user_id: Option<i64>,
    db: &mut PgConnection,
) -> Result<(), CoreError> {
    records::delete(medium, user_id, db).await?;
    remove(media_dir, &medium.filename).await;

    Ok(())
}

#[derive(Debug, thiserror::Error)]
pub enum ScaleError {
    #[error("{0}")]
    Undecodable(String),
    #[error("animation exceeds the scaling budget")]
    TooLarge,
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

fn undecodable(error: impl std::fmt::Display) -> ScaleError {
    ScaleError::Undecodable(error.to_string())
}

impl From<ImageError> for ScaleError {
    fn from(error: ImageError) -> Self {
        match error {
            ImageError::IoError(error) => Self::Io(error),
            error => undecodable(error),
        }
    }
}

fn fit((width, height): (u32, u32), (max_width, max_height): (u32, u32)) -> (u32, u32) {
    let ratio = (f64::from(max_width) / f64::from(width))
        .min(f64::from(max_height) / f64::from(height))
        .min(1.0);
    let scaled = |side: u32| ((f64::from(side) * ratio).round() as u32).max(1);

    (scaled(width), scaled(height))
}

pub fn write_versions(media_dir: &Path, file_name: &str) -> Result<(), ScaleError> {
    let source = path(media_dir, file_name, None).ok_or_else(|| undecodable("invalid file name"))?;
    let bytes = std::fs::read(&source)?;
    let format = ImageReader::new(Cursor::new(&bytes[..]))
        .with_guessed_format()?
        .format();
    let target = |version| path(media_dir, file_name, Some(version)).ok_or_else(|| undecodable("invalid file name"));

    match format {
        Some(ImageFormat::Gif) => {
            for version in Version::ALL {
                let target = target(version)?;

                match write_atomically(&target, Some(&bytes), |out| scale_gif(&bytes, version.bounds(), out)) {
                    Err(ScaleError::TooLarge) => copy_original(&target, &bytes)?,
                    written => written?,
                }
            }
        }

        Some(ImageFormat::WebP) if is_animated_webp(&bytes)? => {
            for version in Version::ALL {
                copy_original(&target(version)?, &bytes)?;
            }
        }

        Some(format @ (ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP)) => {
            let image = decode(&bytes)?;

            for version in Version::ALL {
                write_scaled(&image, &bytes, format, version.bounds(), &target(version)?)?;
            }
        }

        _ => return Err(undecodable("not a scalable image format")),
    }

    Ok(())
}

fn write_scaled(
    image: &DynamicImage,
    original: &[u8],
    format: ImageFormat,
    bounds: (u32, u32),
    target: &Path,
) -> Result<(), ScaleError> {
    let (width, height) = fit((image.width(), image.height()), bounds);
    if (width, height) == (image.width(), image.height()) {
        return write_atomically(target, Some(original), |out| encode(image, format, out));
    }

    let scaled = image.resize_exact(width, height, FilterType::Lanczos3);
    write_atomically(target, None, |out| encode(&scaled, format, out))
}

pub(crate) fn decode(bytes: &[u8]) -> Result<DynamicImage, ScaleError> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(undecodable)?;
    reader.limits(limits());

    let mut decoder = reader.into_decoder().map_err(undecodable)?;
    let orientation = decoder.orientation().map_err(undecodable)?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(undecodable)?;
    image.apply_orientation(orientation);

    Ok(image)
}

fn encode(image: &DynamicImage, format: ImageFormat, out: &mut BufWriter<File>) -> Result<(), ScaleError> {
    match format {
        ImageFormat::Jpeg => image
            .to_rgb8()
            .write_with_encoder(JpegEncoder::new_with_quality(out, JPEG_QUALITY))?,

        ImageFormat::Png => image.write_with_encoder(PngEncoder::new_with_quality(
            out,
            png::CompressionType::Best,
            png::FilterType::Adaptive,
        ))?,

        ImageFormat::WebP if image.color().has_alpha() => {
            let rgba = image.to_rgba8();
            write_webp(webp::Encoder::from_rgba(&rgba, image.width(), image.height()), out)?;
        }

        ImageFormat::WebP => {
            let rgb = image.to_rgb8();
            write_webp(webp::Encoder::from_rgb(&rgb, image.width(), image.height()), out)?;
        }

        _ => image.write_to(out, format)?,
    }

    Ok(())
}

fn write_webp(encoder: webp::Encoder, out: &mut BufWriter<File>) -> Result<(), ScaleError> {
    let encoded = encoder
        .encode_simple(false, WEBP_QUALITY)
        .map_err(|error| undecodable(format!("{error:?}")))?;
    out.write_all(&encoded)?;
    Ok(())
}

fn scale_gif(bytes: &[u8], bounds: (u32, u32), out: &mut BufWriter<File>) -> Result<(), ScaleError> {
    let mut decoder = GifDecoder::new(Cursor::new(bytes)).map_err(undecodable)?;
    decoder.set_limits(limits()).map_err(undecodable)?;

    let (width, height) = fit(decoder.dimensions(), bounds);

    if (width, height) == decoder.dimensions() {
        out.write_all(bytes)?;
        return Ok(());
    }

    let mut encoder = GifEncoder::new_with_speed(out, GIF_SPEED);
    encoder.set_repeat(Repeat::Infinite)?;

    let canvas = u64::from(decoder.dimensions().0) * u64::from(decoder.dimensions().1);

    for (index, frame) in (1..).zip(decoder.into_frames()) {
        if index > MAX_GIF_FRAMES || canvas.saturating_mul(index) > MAX_GIF_PIXELS {
            return Err(ScaleError::TooLarge);
        }

        let frame = frame.map_err(undecodable)?;
        let delay = frame.delay();
        let scaled = imageops::resize(frame.buffer(), width, height, FilterType::Lanczos3);
        encoder.encode_frame(Frame::from_parts(scaled, 0, 0, delay))?;
    }

    Ok(())
}

fn copy_original(target: &Path, bytes: &[u8]) -> Result<(), ScaleError> {
    write_atomically(target, Some(bytes), |out| Ok(out.write_all(bytes)?))
}

fn is_animated_webp(bytes: &[u8]) -> Result<bool, ScaleError> {
    Ok(WebPDecoder::new(Cursor::new(bytes))
        .map_err(undecodable)?
        .has_animation())
}

fn write_atomically(
    target: &Path,
    copy_if_larger: Option<&[u8]>,
    write: impl FnOnce(&mut BufWriter<File>) -> Result<(), ScaleError>,
) -> Result<(), ScaleError> {
    if let Some(dir) = target.parent() {
        std::fs::create_dir_all(dir)?;
    }

    let temporary = target.with_added_extension("tmp");
    let written = write_to(&temporary, target, copy_if_larger, write);

    if written.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }

    written
}

fn write_to(
    temporary: &Path,
    target: &Path,
    copy_if_larger: Option<&[u8]>,
    write: impl FnOnce(&mut BufWriter<File>) -> Result<(), ScaleError>,
) -> Result<(), ScaleError> {
    let mut out = BufWriter::new(File::create(temporary)?);
    write(&mut out)?;
    out.flush()?;
    drop(out);

    if let Some(original) = copy_if_larger
        && std::fs::metadata(temporary)?.len() >= original.len() as u64
    {
        std::fs::write(temporary, original)?;
    }

    std::fs::rename(temporary, target)?;
    Ok(())
}
