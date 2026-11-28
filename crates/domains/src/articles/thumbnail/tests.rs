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
