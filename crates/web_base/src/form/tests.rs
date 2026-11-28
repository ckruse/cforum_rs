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

use axum::body::Body;
use axum::extract::{FromRequest, Request};
use pretty_assertions::assert_eq;
use serde::Deserialize;

use super::{MultipartForm, parse};

#[derive(Debug, Deserialize, PartialEq)]
struct Data {
    text: String,
    #[serde(default)]
    tags: Vec<String>,
}

#[test]
fn normalizes_crlf_to_lf() {
    let data: Data = parse(b"text=a%0D%0Ab%0D%0A").unwrap();

    assert_eq!("a\nb\n", data.text);
}

#[test]
fn normalizes_lone_cr_to_lf() {
    let data: Data = parse(b"text=a%0Db%0d%0Ac").unwrap();

    assert_eq!("a\nb\nc", data.text);
}

#[test]
fn normalizes_unencoded_cr() {
    let data: Data = parse(b"text=a\r\nb").unwrap();

    assert_eq!("a\nb", data.text);
}

#[test]
fn keeps_encoded_percent_sequences() {
    let data: Data = parse(b"text=100%250D+%26+mehr").unwrap();

    assert_eq!("100%0D & mehr", data.text);
}

#[test]
fn keeps_repeated_fields() {
    let data: Data = parse(b"text=x&tags=a%0D%0Ab&tags=c").unwrap();

    assert_eq!(vec!["a\nb".to_owned(), "c".to_owned()], data.tags);
}

#[test]
fn keeps_pairs_in_order() {
    let pairs: Vec<(String, String)> = parse(b"b=1&a=x%0D%0Ay&b=2").unwrap();

    assert_eq!(
        vec![
            ("b".to_owned(), "1".to_owned()),
            ("a".to_owned(), "x\ny".to_owned()),
            ("b".to_owned(), "2".to_owned())
        ],
        pairs
    );
}

#[tokio::test]
async fn multipart_forms_split_text_fields_and_files() {
    let body = concat!(
        "--X\r\nContent-Disposition: form-data; name=\"text\"\r\n\r\na\r\nb\r\n",
        "--X\r\nContent-Disposition: form-data; name=\"thumbnail\"; filename=\"a.png\"\r\n\r\nPNG\r\n",
        "--X\r\nContent-Disposition: form-data; name=\"other\"; filename=\"\"\r\n\r\n\r\n",
        "--X--\r\n",
    );
    let request = Request::builder()
        .method("POST")
        .header("content-type", "multipart/form-data; boundary=X")
        .body(Body::from(body))
        .unwrap();

    let form = MultipartForm::from_request(request, &()).await.unwrap();
    let data: Data = form.data().unwrap();

    assert_eq!("a\nb", data.text);
    assert_eq!(1, form.files.len());
    assert_eq!(Some(b"PNG".as_slice()), form.file("thumbnail").map(|file| file.bytes.as_slice()));
}
