use std::io::Cursor;

use image::{DynamicImage, ImageFormat};
use pretty_assertions::assert_eq;

use super::*;

#[test]
fn only_raster_images_are_thumbnails() {
    let mut png = Cursor::new(Vec::new());
    DynamicImage::new_rgb8(20, 10)
        .write_to(&mut png, ImageFormat::Png)
        .unwrap();

    let settings = Options::default();

    assert_eq!(Ok("png"), check(png.get_ref(), &settings));
    assert_eq!(Err(NOT_AN_IMAGE.to_owned()), check(b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>", &settings));
    assert_eq!(Err(NOT_AN_IMAGE.to_owned()), check(b"hello", &settings));
}
