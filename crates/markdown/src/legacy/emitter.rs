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

use url::Url;

use super::entities;
use super::grammar::{self, Link, Token};
use crate::links::SCHEMES;

pub struct Emitter<'a> {
    base: &'a Url,
    out: String,
    line_start: bool,
    quote_level: usize,
    after_fence: bool,
    in_signature: bool,
}

impl<'a> Emitter<'a> {
    pub fn new(base: &'a Url) -> Self {
        Self {
            base,
            out: String::new(),
            line_start: true,
            quote_level: 0,
            after_fence: false,
            in_signature: false,
        }
    }

    pub fn emit(&mut self, source: &str) {
        for token in grammar::tokens(source, &|name, param| self.resolve(name, param)) {
            self.token(token);
        }
    }

    pub fn finish(mut self) -> String {
        if self.after_fence {
            self.out.push('\n');
        }

        self.out
    }

    fn token(&mut self, token: Token<'_>) {
        if self.after_fence {
            self.after_fence = false;
            self.out.push('\n');

            // the line break directly after `[/code]` is the one of the closing fence
            if token == Token::Break {
                self.begin_line();
                return;
            }

            self.out.push_str(&quote_prefix(self.quote_level));
            self.line_start = true;
        }

        match token {
            Token::Text(text) => self.text(text),
            Token::Break => self.line_break(),
            Token::Signature => self.signature(),
            Token::Quote => self.quote(),
            Token::Link(link) => self.markdown(&markdown_link(&link)),
            Token::Code { lang, body, .. } => self.code(lang, body),
        }
    }

    fn begin_line(&mut self) {
        self.line_start = true;
        self.quote_level = 0;
    }

    fn text(&mut self, text: &str) {
        let text = entities::decode(text);
        let text = if self.line_start {
            text.trim_start_matches([' ', '\t', '\n', '\r'])
        } else {
            &text
        };

        if !text.is_empty() {
            self.line_start = false;
            self.out.push_str(&escape_text(text));
        }
    }

    fn markdown(&mut self, markdown: &str) {
        self.line_start = false;
        self.out.push_str(markdown);
    }

    fn line_break(&mut self) {
        self.out.push_str("  \n");
        self.begin_line();
    }

    fn signature(&mut self) {
        if self.in_signature {
            self.line_break();
            self.text("-- ");
            return self.line_break();
        }

        self.in_signature = true;
        self.out.push_str("\n-- \n");
        self.begin_line();
    }

    fn quote(&mut self) {
        if self.line_start {
            self.quote_level += 1;
            self.out.push_str("> ");
        } else {
            self.markdown("\\>");
        }
    }

    fn resolve(&self, name: &str, raw: &str) -> Option<Link> {
        let param = parameter(raw);

        match name {
            "link" => self.link(&param),
            "image" => self.image(&param),
            "pref" => self.pref(&param),
            "ref" => self.reference(&param),
            "iframe" => self.iframe(&param),
            _ => None,
        }
    }

    fn link(&self, param: &str) -> Option<Link> {
        let (url, title) = split_title(param, "@title=")?;

        if !valid_url(url) {
            return None;
        }

        if let Some(path) = old_archive_path(url) {
            let url = self.base.join(&format!("/archiv/{path}")).ok()?;
            return Some(Link::new(title.unwrap_or(url.as_str()), url.as_str()));
        }

        Some(Link::new(title.unwrap_or(url), url))
    }

    fn image(&self, param: &str) -> Option<Link> {
        let (url, alt) = split_title(param, "@alt=")?;

        if !valid_url(url) {
            return None;
        }

        Some(Link {
            image: true,
            ..Link::new(alt.unwrap_or_default(), url)
        })
    }

    fn iframe(&self, param: &str) -> Option<Link> {
        if !valid_url(param) {
            return None;
        }

        Some(Link::new(param, param))
    }

    fn pref(&self, param: &str) -> Option<Link> {
        let (ids, title) = split_title(param, "@title=")?;
        let ids = ids.strip_prefix("t=")?;

        let (thread, message) = ids.split_once(";m=").or_else(|| ids.split_once("&m="))?;
        let url = self.base.join(&format!("?t={}&m={}", id(thread)?, id(message)?)).ok()?;

        Some(Link::new(title.unwrap_or(url.as_str()), url.as_str()))
    }

    fn reference(&self, param: &str) -> Option<Link> {
        let (target, path) = param.split_once(';')?;
        let (path, title) = split_title(path, "@title=")?;
        let url = format!("{}{path}", reference_base(target)?);

        Some(Link::new(title.unwrap_or(&url), &url))
    }

    fn code(&mut self, lang: Option<String>, body: &str) {
        let unnested = grammar::unnest(body);
        let mut lines = grammar::lines(&unnested);
        let mut links = vec![];

        if lines.len() == 1 {
            let code = self.code_text(lines[0], &mut links);
            return self.code_span(&code, lang, &links);
        }

        if lines.first().is_some_and(|line| line.trim().is_empty()) {
            lines.remove(0);
        }

        if lines.last().is_some_and(|line| line.trim().is_empty()) {
            lines.pop();
        }

        let code = lines
            .iter()
            .map(|line| self.code_text(strip_quotes(line, self.quote_level), &mut links))
            .collect::<Vec<_>>()
            .join("\n");

        self.code_block(&code.split('\n').collect::<Vec<_>>(), lang, &links);
    }

    fn code_text(&self, raw: &str, links: &mut Vec<Link>) -> String {
        let mut code = String::new();

        for token in grammar::tokens(raw, &|name, param| self.resolve(name, param)) {
            match token {
                Token::Text(text) => code.push_str(&plain_code(text)),
                Token::Quote => code.push_str("> "),
                Token::Break => code.push_str("<br />"),
                Token::Signature => code.push_str("<br />-- <br />"),
                Token::Code { source, .. } => code.push_str(source),

                Token::Link(link) => {
                    code.push_str(link.label());

                    if !links.contains(&link) {
                        links.push(link);
                    }
                }
            }
        }

        code
    }

    fn code_span(&mut self, code: &str, lang: Option<String>, links: &[Link]) {
        let mut span = code_span(code, lang);

        if !links.is_empty() {
            let links = links.iter().map(markdown_link).collect::<Vec<_>>();
            span.push_str(&format!(" ({})", links.join(", ")));
        }

        self.markdown(&span);
    }

    fn code_block(&mut self, lines: &[&str], lang: Option<String>, links: &[Link]) {
        let prefix = quote_prefix(self.quote_level);

        if !self.line_start {
            self.out.push('\n');
            self.out.push_str(&prefix);
        }

        let fence = fence(lines);
        self.out.push_str(&fence);
        self.out.push_str(&lang.unwrap_or_default());
        self.out.push('\n');

        for line in lines {
            self.out.push_str(&prefix);
            self.out.push_str(line);
            self.out.push('\n');
        }

        self.out.push_str(&prefix);
        self.out.push_str(&fence);

        if !links.is_empty() {
            self.code_links(links, &prefix);
        }

        self.line_start = false;
        self.after_fence = true;
    }

    fn code_links(&mut self, links: &[Link], prefix: &str) {
        self.out.push('\n');
        self.out.push_str(prefix);
        self.out.push('\n');

        for link in links {
            self.out.push_str(prefix);
            self.out.push_str("- ");
            self.out.push_str(&inline_link(link.label(), &link.url));
            self.out.push('\n');
        }

        self.out.push_str(prefix);
        self.out.push('\n');
        self.out.push_str(prefix);
        self.out.push_str("{:.code-links}\n");
        self.out.push_str(prefix);
    }
}

fn quote_prefix(level: usize) -> String {
    "> ".repeat(level)
}

fn escape_text(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len() * 2);

    for c in text.chars() {
        match c {
            '\n' | '\r' => escaped.push(' '),

            c if c.is_ascii_punctuation() => {
                escaped.push('\\');
                escaped.push(c);
            }

            c => escaped.push(c),
        }
    }

    escaped
}

fn markdown_link(link: &Link) -> String {
    if link.image {
        format!("!{}", inline_link(&link.text, &link.url))
    } else {
        inline_link(&link.text, &link.url)
    }
}

fn inline_link(text: &str, url: &str) -> String {
    format!("[{}]({})", escape_text(text), link_destination(url))
}

fn link_destination(url: &str) -> String {
    let mut destination = String::with_capacity(url.len());

    for c in url.chars() {
        match c {
            ' ' => destination.push_str("%20"),

            '(' | ')' | '<' | '>' | '\\' => {
                destination.push('\\');
                destination.push(c);
            }

            c => destination.push(c),
        }
    }

    destination
}

fn parameter(raw: &str) -> String {
    let unescaped = raw.replace("\\]", "]");
    entities::decode(&unescaped)
        .replace("\r\n", " ")
        .replace(['\r', '\n'], " ")
        .trim_start()
        .to_owned()
}

fn split_title<'p>(param: &'p str, marker: &str) -> Option<(&'p str, Option<&'p str>)> {
    match param.split_once(marker) {
        Some((_, title)) if title.trim().is_empty() => None,
        Some((url, title)) => Some((url, Some(title))),
        None => Some((param, None)),
    }
}

fn valid_url(url: &str) -> bool {
    url.starts_with(['/', '?'])
        || url.starts_with("..")
        || Url::parse(url).is_ok_and(|url| SCHEMES.contains(&url.scheme()))
}

fn old_archive_path(url: &str) -> Option<&str> {
    let mut relative = url;

    while let Some(rest) = relative.strip_prefix("../") {
        relative = rest;
    }

    if relative.len() < url.len()
        && let Some(path) = relative.strip_prefix("sfarchiv/")
    {
        return Some(path);
    }

    [
        "http://www.teamone.de",
        "http://teamone.de",
        "https://www.teamone.de",
        "https://teamone.de",
        "",
    ]
    .iter()
    .find_map(|host| url.strip_prefix(host)?.strip_prefix("/selfhtml/sfarchiv/"))
}

fn id(digits: &str) -> Option<u64> {
    if digits.bytes().all(|b| b.is_ascii_digit()) {
        digits.parse().ok()
    } else {
        None
    }
}

fn reference_base(target: &str) -> Option<&'static str> {
    match target {
        "self8" | "self81" | "self811" | "self812" | "sel811" | "sef811" | "slef812" => Some("http://de.selfhtml.org/"),
        "self7" => Some("http://aktuell.de.selfhtml.org/archiv/doku/7.0/"),
        "zitat" => Some("/cites/old/"),
        _ => None,
    }
}

fn strip_quotes(mut line: &str, level: usize) -> &str {
    for _ in 0..level {
        match line.strip_prefix('\u{7f}') {
            Some(rest) => line = rest,
            None => break,
        }
    }

    line
}

fn plain_code(raw: &str) -> String {
    entities::decode(raw)
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\u{a0}', " ")
        .replace('\u{7f}', "> ")
}

fn code_span(code: &str, lang: Option<String>) -> String {
    let code = code.replace('\n', " ");
    let fence = "`".repeat(longest_run(&code, '`') + 1);
    let padding = if code.starts_with(['`', ' ']) || code.ends_with(['`', ' ']) {
        " "
    } else {
        ""
    };

    let mut span = format!("{fence}{padding}{code}{padding}{fence}");

    if let Some(lang) = lang {
        // IAL class names can't contain `+`, so `c++` becomes `cpp`
        span.push_str(&format!("{{:.language-{}}}", lang.replace('+', "p")));
    }

    span
}

fn fence(lines: &[&str]) -> String {
    let longest = lines
        .iter()
        .map(|line| longest_run(line, '~'))
        .max()
        .unwrap_or_default();
    "~".repeat(longest.max(2) + 1)
}

fn longest_run(text: &str, c: char) -> usize {
    let mut longest = 0;
    let mut current = 0;

    for ch in text.chars() {
        if ch == c {
            current += 1;
            longest = longest.max(current);
        } else {
            current = 0;
        }
    }

    longest
}
