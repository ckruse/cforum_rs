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

use std::io::Cursor;
use std::path::PathBuf;

use image::{DynamicImage, ImageFormat};
use pretty_assertions::assert_eq;

use super::upload::clean_orig_name;
use super::*;

fn encoded(width: u32, height: u32, format: ImageFormat) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    DynamicImage::new_rgb8(width, height)
        .write_to(&mut out, format)
        .unwrap();
    out.into_inner()
}

fn tempdir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cf-media-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn aspect_ratio_is_kept_and_images_are_never_enlarged() {
    assert_eq!(fit((2824, 1464), Version::Medium.bounds()), (800, 415));
    assert_eq!(fit((3000, 4000), Version::Medium.bounds()), (450, 600));
    assert_eq!(fit((40, 30), Version::Thumb.bounds()), (40, 30));
}

#[test]
fn versions_keep_format_and_aspect_ratio() {
    for (file, format) in [
        ("a.png", ImageFormat::Png),
        ("a.jpg", ImageFormat::Jpeg),
        ("a.webp", ImageFormat::WebP),
    ] {
        let dir = tempdir();
        std::fs::write(dir.join(file), encoded(1600, 900, format)).unwrap();

        write_versions(&dir, file).unwrap();

        let size = |version: &str| image::image_dimensions(dir.join(version).join(file)).unwrap();
        assert_eq!((size("thumb"), size("medium")), ((100, 56), (800, 450)), "{file}");

        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn gifs_over_the_frame_limit_are_kept_as_they_are() {
    let mut out = Cursor::new(Vec::new());
    let mut encoder = GifEncoder::new(&mut out);

    for _ in 0..=MAX_GIF_FRAMES {
        encoder.encode_frame(Frame::new(image::RgbaImage::new(801, 1))).unwrap();
    }

    drop(encoder);

    let original = out.into_inner();
    let dir = tempdir();
    std::fs::write(dir.join("a.gif"), &original).unwrap();

    let mut scratch = BufWriter::new(File::create(dir.join("scratch.gif")).unwrap());

    assert!(matches!(scale_gif(&original, Version::Medium.bounds(), &mut scratch), Err(ScaleError::TooLarge)));

    write_versions(&dir, "a.gif").unwrap();

    assert_eq!(original, std::fs::read(dir.join("medium").join("a.gif")).unwrap());

    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn files_are_judged_by_their_content() {
    assert_eq!(
        inspect(&encoded(10, 10, ImageFormat::Png)),
        Ok(Inspected {
            content_type: "image/png",
            extension: "png",
        })
    );
    assert_eq!(
        inspect(b"<?xml version=\"1.0\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\"/>").map(|i| i.extension),
        Ok("svg")
    );
    assert_eq!(inspect(b"<html><svg></svg></html>"), Err(MediaError::NotAnImage));
}

#[test]
fn paths_never_leave_the_media_dir() {
    let dir = PathBuf::from("/media");

    assert_eq!(path(&dir, "a.png", Some(Version::Thumb)), Some(PathBuf::from("/media/thumb/a.png")));
    assert_eq!(path(&dir, "../a.png", None), None);
    assert_eq!(path(&dir, ".hidden", None), None);
}

#[test]
fn orig_names_are_cleaned() {
    assert_eq!(clean_orig_name(Some("C:\\Users\\me\\foto.png"), "png"), "foto.png");
    assert_eq!(clean_orig_name(Some("../../etc/foto\n.png"), "png"), "foto.png");
    assert_eq!(clean_orig_name(None, "jpg"), "bild.jpg");
}
