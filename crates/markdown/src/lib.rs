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

use comrak::{Arena, Options, parse_document};
use regex::Regex;
use url::Url;

mod ast;
mod code_blocks;
mod fence;
mod fixes;
mod html;
mod images;
pub mod legacy;
mod links;
mod mentions;
mod plain;
mod protect;
mod signature;

pub use code_blocks::{CodeBlock, code_blocks};
pub use images::image_sources;
pub use mentions::{MentionCandidate, mention_candidates};
pub use plain::plain;
pub use signature::split as split_signature;

#[cfg(test)]
mod tests;

#[derive(Clone, Debug)]
pub struct Config {
    pub follow_allowlist: Option<Regex>,
    pub link_target_blank: bool,
    pub base: Url,
    pub html: bool,
    pub header_start_index: u8,
}

#[derive(Clone, Copy, Debug)]
pub struct Mention<'a> {
    pub name: &'a str,
    pub user_id: i64,

    pub classes: &'a str,

    pub status: &'a str,
}

pub fn allowlist(lines: &[String]) -> Option<Regex> {
    let valid = lines
        .iter()
        .map(|line| line.trim())
        .filter(|line| !line.is_empty() && Regex::new(line).is_ok())
        .collect::<Vec<_>>();

    if valid.is_empty() {
        return None;
    }

    Regex::new(&format!("^(?:{})$", valid.join("|"))).ok()
}

pub fn render(markdown: &str, config: &Config, doc_id: Option<&str>, mentions: &[Mention]) -> String {
    let markdown = protect::sanitize(markdown);
    let (markdown, sites) = mentions::tokenize(&markdown, Some(mentions));
    let markdown = fixes::manual_fixes(&markdown);
    let (body, signature) = signature::split(&markdown);

    let options = options(config.html);
    let renderer = html::Renderer::new(config, doc_id, mentions);
    let mut out = String::with_capacity(markdown.len() * 2);

    let arena = Arena::new();
    let body = protect::protect(body, config.html);
    let root = parse_document(&arena, &body, &options);
    ast::limit_depth(&arena, root);
    ast::postprocess(&arena, root);
    mentions::link(&arena, root, &sites);
    renderer.document(root, &mut out);

    if let Some(signature) = signature {
        let signature = protect::protect(&signature::inline_source(signature), config.html);
        let root = parse_document(&arena, &signature, &signature_options(config.html));

        ast::limit_depth(&arena, root);
        ast::postprocess(&arena, root);
        ast::paragraphs_only(&arena, root);
        mentions::link(&arena, root, &sites);
        out.push_str("<div class=\"signature\">-- <br>\n");

        let start = out.len();
        renderer.inline_document(root, &mut out);

        if out.len() > start {
            out.push('\n');
        }

        out.push_str("</div>\n");
    }

    renderer.footnotes(root, &mut out);

    out
}

fn signature_options(html: bool) -> Options<'static> {
    let mut options = options(html);
    options.extension.footnotes = false;
    options.extension.inline_footnotes = false;

    options
}

fn options(html: bool) -> Options<'static> {
    let mut options = Options::default();
    options.extension.strikethrough = true;
    options.extension.table = true;
    options.extension.footnotes = true;
    options.extension.inline_footnotes = true;
    options.extension.description_lists = true;
    options.extension.math_dollars = true;
    options.parse.escaped_char_spans = true;
    options.render.r#unsafe = html;

    options
}
