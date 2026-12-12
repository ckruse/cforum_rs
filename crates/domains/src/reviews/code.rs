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

use std::collections::HashMap;
use std::sync::LazyLock;

use cf_markdown::CodeBlock;
use regex::Regex;
use serde::{Deserialize, Serialize};

#[cfg(test)]
mod tests;

const COLOR_LANGUAGES: &[&str] = &["css", "scss", "sass", "less", "html", "svg", "xml", "vue"];
const ELEMENT_LANGUAGES: &[&str] = &["html", "vue"];

const NAMED_COLORS: &[(&str, u32)] = &[
    ("aliceblue", 0xf0f8ff),
    ("antiquewhite", 0xfaebd7),
    ("aqua", 0x00ffff),
    ("aquamarine", 0x7fffd4),
    ("azure", 0xf0ffff),
    ("beige", 0xf5f5dc),
    ("bisque", 0xffe4c4),
    ("black", 0x000000),
    ("blanchedalmond", 0xffebcd),
    ("blue", 0x0000ff),
    ("blueviolet", 0x8a2be2),
    ("brown", 0xa52a2a),
    ("burlywood", 0xdeb887),
    ("cadetblue", 0x5f9ea0),
    ("chartreuse", 0x7fff00),
    ("chocolate", 0xd2691e),
    ("coral", 0xff7f50),
    ("cornflowerblue", 0x6495ed),
    ("cornsilk", 0xfff8dc),
    ("crimson", 0xdc143c),
    ("cyan", 0x00ffff),
    ("darkblue", 0x00008b),
    ("darkcyan", 0x008b8b),
    ("darkgoldenrod", 0xb8860b),
    ("darkgray", 0xa9a9a9),
    ("darkgreen", 0x006400),
    ("darkgrey", 0xa9a9a9),
    ("darkkhaki", 0xbdb76b),
    ("darkmagenta", 0x8b008b),
    ("darkolivegreen", 0x556b2f),
    ("darkorange", 0xff8c00),
    ("darkorchid", 0x9932cc),
    ("darkred", 0x8b0000),
    ("darksalmon", 0xe9967a),
    ("darkseagreen", 0x8fbc8f),
    ("darkslateblue", 0x483d8b),
    ("darkslategray", 0x2f4f4f),
    ("darkslategrey", 0x2f4f4f),
    ("darkturquoise", 0x00ced1),
    ("darkviolet", 0x9400d3),
    ("deeppink", 0xff1493),
    ("deepskyblue", 0x00bfff),
    ("dimgray", 0x696969),
    ("dimgrey", 0x696969),
    ("dodgerblue", 0x1e90ff),
    ("firebrick", 0xb22222),
    ("floralwhite", 0xfffaf0),
    ("forestgreen", 0x228b22),
    ("fuchsia", 0xff00ff),
    ("gainsboro", 0xdcdcdc),
    ("ghostwhite", 0xf8f8ff),
    ("gold", 0xffd700),
    ("goldenrod", 0xdaa520),
    ("gray", 0x808080),
    ("green", 0x008000),
    ("greenyellow", 0xadff2f),
    ("grey", 0x808080),
    ("honeydew", 0xf0fff0),
    ("hotpink", 0xff69b4),
    ("indianred", 0xcd5c5c),
    ("indigo", 0x4b0082),
    ("ivory", 0xfffff0),
    ("khaki", 0xf0e68c),
    ("lavender", 0xe6e6fa),
    ("lavenderblush", 0xfff0f5),
    ("lawngreen", 0x7cfc00),
    ("lemonchiffon", 0xfffacd),
    ("lightblue", 0xadd8e6),
    ("lightcoral", 0xf08080),
    ("lightcyan", 0xe0ffff),
    ("lightgoldenrodyellow", 0xfafad2),
    ("lightgray", 0xd3d3d3),
    ("lightgreen", 0x90ee90),
    ("lightgrey", 0xd3d3d3),
    ("lightpink", 0xffb6c1),
    ("lightsalmon", 0xffa07a),
    ("lightseagreen", 0x20b2aa),
    ("lightskyblue", 0x87cefa),
    ("lightslategray", 0x778899),
    ("lightslategrey", 0x778899),
    ("lightsteelblue", 0xb0c4de),
    ("lightyellow", 0xffffe0),
    ("lime", 0x00ff00),
    ("limegreen", 0x32cd32),
    ("linen", 0xfaf0e6),
    ("magenta", 0xff00ff),
    ("maroon", 0x800000),
    ("mediumaquamarine", 0x66cdaa),
    ("mediumblue", 0x0000cd),
    ("mediumorchid", 0xba55d3),
    ("mediumpurple", 0x9370db),
    ("mediumseagreen", 0x3cb371),
    ("mediumslateblue", 0x7b68ee),
    ("mediumspringgreen", 0x00fa9a),
    ("mediumturquoise", 0x48d1cc),
    ("mediumvioletred", 0xc71585),
    ("midnightblue", 0x191970),
    ("mintcream", 0xf5fffa),
    ("mistyrose", 0xffe4e1),
    ("moccasin", 0xffe4b5),
    ("navajowhite", 0xffdead),
    ("navy", 0x000080),
    ("oldlace", 0xfdf5e6),
    ("olive", 0x808000),
    ("olivedrab", 0x6b8e23),
    ("orange", 0xffa500),
    ("orangered", 0xff4500),
    ("orchid", 0xda70d6),
    ("palegoldenrod", 0xeee8aa),
    ("palegreen", 0x98fb98),
    ("paleturquoise", 0xafeeee),
    ("palevioletred", 0xdb7093),
    ("papayawhip", 0xffefd5),
    ("peachpuff", 0xffdab9),
    ("peru", 0xcd853f),
    ("pink", 0xffc0cb),
    ("plum", 0xdda0dd),
    ("powderblue", 0xb0e0e6),
    ("purple", 0x800080),
    ("rebeccapurple", 0x663399),
    ("red", 0xff0000),
    ("rosybrown", 0xbc8f8f),
    ("royalblue", 0x4169e1),
    ("saddlebrown", 0x8b4513),
    ("salmon", 0xfa8072),
    ("sandybrown", 0xf4a460),
    ("seagreen", 0x2e8b57),
    ("seashell", 0xfff5ee),
    ("sienna", 0xa0522d),
    ("silver", 0xc0c0c0),
    ("skyblue", 0x87ceeb),
    ("slateblue", 0x6a5acd),
    ("slategray", 0x708090),
    ("slategrey", 0x708090),
    ("snow", 0xfffafa),
    ("springgreen", 0x00ff7f),
    ("steelblue", 0x4682b4),
    ("tan", 0xd2b48c),
    ("teal", 0x008080),
    ("thistle", 0xd8bfd8),
    ("tomato", 0xff6347),
    ("turquoise", 0x40e0d0),
    ("violet", 0xee82ee),
    ("wheat", 0xf5deb3),
    ("white", 0xffffff),
    ("whitesmoke", 0xf5f5f5),
    ("yellow", 0xffff00),
    ("yellowgreen", 0x9acd32),
];

const HTML_ELEMENTS: &[&str] = &[
    "a",
    "abbr",
    "address",
    "area",
    "article",
    "aside",
    "audio",
    "b",
    "base",
    "bdi",
    "bdo",
    "blockquote",
    "body",
    "br",
    "button",
    "canvas",
    "caption",
    "cite",
    "code",
    "col",
    "colgroup",
    "data",
    "datalist",
    "dd",
    "del",
    "details",
    "dfn",
    "dialog",
    "div",
    "dl",
    "dt",
    "em",
    "embed",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "head",
    "header",
    "hgroup",
    "hr",
    "html",
    "i",
    "iframe",
    "img",
    "input",
    "ins",
    "kbd",
    "label",
    "legend",
    "li",
    "link",
    "main",
    "map",
    "mark",
    "menu",
    "meta",
    "meter",
    "nav",
    "noscript",
    "object",
    "ol",
    "optgroup",
    "option",
    "output",
    "p",
    "picture",
    "pre",
    "progress",
    "q",
    "rp",
    "rt",
    "ruby",
    "s",
    "samp",
    "script",
    "search",
    "section",
    "select",
    "slot",
    "small",
    "source",
    "span",
    "strong",
    "style",
    "sub",
    "summary",
    "sup",
    "svg",
    "table",
    "tbody",
    "td",
    "template",
    "textarea",
    "tfoot",
    "th",
    "thead",
    "time",
    "title",
    "tr",
    "track",
    "u",
    "ul",
    "var",
    "video",
    "wbr",
];

static HEX_COLOR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:^|[^&\w])#([0-9a-fA-F]{8}|[0-9a-fA-F]{6}|[0-9a-fA-F]{3,4})\b").unwrap());

static RGB_COLOR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\brgba?\(\s*(\d{1,3}(?:\.\d+)?)(%?)[\s,]+(\d{1,3}(?:\.\d+)?)(%?)[\s,]+(\d{1,3}(?:\.\d+)?)(%?)")
        .unwrap()
});

static HSL_COLOR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\bhsla?\(\s*(-?\d{1,3}(?:\.\d+)?)(?:deg)?[\s,]+(\d{1,3}(?:\.\d+)?)%[\s,]+(\d{1,3}(?:\.\d+)?)%")
        .unwrap()
});

static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[A-Za-z][A-Za-z0-9_-]*").unwrap());

static OPEN_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<([a-zA-Z][a-zA-Z0-9]*)[\s/>]").unwrap());

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    fn from_u32(value: u32) -> Self {
        Self(channel(value >> 16), channel(value >> 8), channel(value))
    }

    pub fn hex(&self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }

    pub fn name(&self) -> Option<&'static str> {
        NAMED_COLORS
            .iter()
            .find(|(_, value)| Self::from_u32(*value) == *self)
            .map(|(name, _)| *name)
    }
}

fn channel(value: u32) -> u8 {
    u8::try_from(value & 0xff).unwrap_or(u8::MAX)
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeStats {
    pub blocks: i64,
    pub languages: HashMap<String, i64>,
    #[serde(with = "color_counts")]
    pub colors: HashMap<Rgb, i64>,
    pub elements: HashMap<String, i64>,
}

impl CodeStats {
    pub fn add(&mut self, blocks: &[CodeBlock]) {
        for block in blocks {
            self.blocks += 1;

            let Some(lang) = block.lang.as_deref().map(normalize_language) else {
                continue;
            };

            if COLOR_LANGUAGES.contains(&lang.as_str()) {
                for color in colors(&block.code) {
                    *self.colors.entry(color).or_default() += 1;
                }
            }

            if ELEMENT_LANGUAGES.contains(&lang.as_str()) {
                for element in elements(&block.code) {
                    *self.elements.entry(element.to_owned()).or_default() += 1;
                }
            }

            *self.languages.entry(lang).or_default() += 1;
        }
    }

    pub fn language(&self) -> Option<(String, i64)> {
        top(&self.languages).map(|(lang, count)| (lang.clone(), count))
    }

    pub fn color(&self) -> Option<(Rgb, i64)> {
        top(&self.colors).map(|(color, count)| (*color, count))
    }

    pub fn element(&self) -> Option<(String, i64)> {
        top(&self.elements).map(|(element, count)| (element.clone(), count))
    }
}

mod color_counts {
    use std::collections::HashMap;

    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use super::Rgb;

    pub fn serialize<S: Serializer>(colors: &HashMap<Rgb, i64>, serializer: S) -> Result<S::Ok, S::Error> {
        colors.iter().collect::<Vec<_>>().serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<HashMap<Rgb, i64>, D::Error> {
        Ok(Vec::<(Rgb, i64)>::deserialize(deserializer)?.into_iter().collect())
    }
}

fn top<K: Ord>(counts: &HashMap<K, i64>) -> Option<(&K, i64)> {
    counts
        .iter()
        .max_by(|(a_key, a), (b_key, b)| a.cmp(b).then_with(|| b_key.cmp(a_key)))
        .map(|(key, count)| (key, *count))
}

pub fn normalize_language(lang: &str) -> String {
    let lang = lang.trim().to_lowercase();
    let lang = lang.strip_prefix("language-").unwrap_or(&lang);

    match lang {
        "js" | "mjs" | "jsx" | "ecmascript" => "javascript",
        "ts" | "tsx" => "typescript",
        "htm" | "xhtml" => "html",
        "sh" | "shell" | "zsh" => "bash",
        "py" => "python",
        "md" => "markdown",
        "yml" => "yaml",
        "c++" | "cxx" => "cpp",
        "rb" => "ruby",
        "rs" => "rust",
        other => other,
    }
    .to_owned()
}

pub fn colors(code: &str) -> Vec<Rgb> {
    let mut found = Vec::new();

    for caps in HEX_COLOR.captures_iter(code) {
        if let Some(color) = caps.get(1).and_then(|m| parse_hex(m.as_str())) {
            found.push(color);
        }
    }

    for caps in RGB_COLOR.captures_iter(code) {
        let value = |i: usize| -> Option<u8> {
            let number = caps.get(i)?.as_str().parse::<f64>().ok()?;
            let percent = caps.get(i + 1).is_some_and(|m| m.as_str() == "%");
            let number = if percent { number * 2.55 } else { number };

            to_channel(number)
        };

        if let (Some(r), Some(g), Some(b)) = (value(1), value(3), value(5)) {
            found.push(Rgb(r, g, b));
        }
    }

    for caps in HSL_COLOR.captures_iter(code) {
        let value = |i: usize| caps.get(i).and_then(|m| m.as_str().parse::<f64>().ok());

        if let (Some(h), Some(s), Some(l)) = (value(1), value(2), value(3))
            && let Some(color) = hsl(h, s / 100.0, l / 100.0)
        {
            found.push(color);
        }
    }

    for word in WORD.find_iter(code) {
        let word = word.as_str().to_lowercase();

        if let Some((_, value)) = NAMED_COLORS.iter().find(|(name, _)| *name == word) {
            found.push(Rgb::from_u32(*value));
        }
    }

    found
}

fn parse_hex(hex: &str) -> Option<Rgb> {
    let digits = match hex.len() {
        3 | 4 => hex.chars().take(3).flat_map(|c| [c, c]).collect::<String>(),
        6 | 8 => hex.chars().take(6).collect(),
        _ => return None,
    };

    u32::from_str_radix(&digits, 16).ok().map(Rgb::from_u32)
}

fn to_channel(value: f64) -> Option<u8> {
    if !value.is_finite() {
        return None;
    }

    let rounded = value.round().clamp(0.0, 255.0);

    (0..=255u8).find(|channel| f64::from(*channel) >= rounded)
}

fn hsl(hue: f64, saturation: f64, lightness: f64) -> Option<Rgb> {
    let saturation = saturation.clamp(0.0, 1.0);
    let lightness = lightness.clamp(0.0, 1.0);
    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let sector = hue.rem_euclid(360.0) / 60.0;
    let x = chroma * (1.0 - (sector.rem_euclid(2.0) - 1.0).abs());

    let (r, g, b) = match sector {
        s if s < 1.0 => (chroma, x, 0.0),
        s if s < 2.0 => (x, chroma, 0.0),
        s if s < 3.0 => (0.0, chroma, x),
        s if s < 4.0 => (0.0, x, chroma),
        s if s < 5.0 => (x, 0.0, chroma),
        _ => (chroma, 0.0, x),
    };

    let m = lightness - chroma / 2.0;

    Some(Rgb(to_channel((r + m) * 255.0)?, to_channel((g + m) * 255.0)?, to_channel((b + m) * 255.0)?))
}

pub fn elements(code: &str) -> Vec<&'static str> {
    OPEN_TAG
        .captures_iter(code)
        .filter_map(|caps| {
            let name = caps.get(1)?.as_str().to_lowercase();
            HTML_ELEMENTS.iter().find(|element| **element == name).copied()
        })
        .collect()
}
