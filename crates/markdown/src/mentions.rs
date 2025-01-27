use std::sync::LazyLock;

use regex::Regex;

use crate::Mention;

#[cfg(test)]
mod tests;

static FENCE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:> *)*\s*(`{3,}|~{3,})(.*)$").unwrap());

pub fn markup(content: &str, mentions: &[Mention]) -> String {
    if mentions.is_empty() {
        return content.to_owned();
    }

    let mut sorted = mentions.to_vec();
    sorted.sort_by(|a, b| a.name.cmp(b.name));
    sorted.dedup_by(|a, b| a.name == b.name);
    sorted.sort_by_key(|mention| std::cmp::Reverse(mention.name.chars().count()));

    let lines = content
        .split("\r\n")
        .flat_map(|l| l.split(['\r', '\n']))
        .collect::<Vec<_>>();
    let mut result = Vec::with_capacity(lines.len());
    let mut i = 0;

    while i < lines.len() {
        let line = lines[i];

        if let Some((open, _)) = fence(line) {
            let end = (i + 1..lines.len()).find(|&j| {
                fence(lines[j]).is_some_and(|(close, rest)| {
                    close.starts_with(&open[..1]) && close.len() >= open.len() && rest.trim().is_empty()
                })
            });

            if let Some(end) = end {
                result.extend(lines[i..=end].iter().map(|l| (*l).to_owned()));
                i = end + 1;
            } else {
                // unfinished code block: the fence line is kept, parsing goes on
                result.push(line.to_owned());
                i += 1;
            }

            continue;
        }

        result.push(parse_line(line, &sorted));
        i += 1;
    }

    result.join("\n")
}

fn fence(line: &str) -> Option<(&str, &str)> {
    FENCE
        .captures(line)
        .map(|c| (c.get(1).unwrap().as_str(), c.get(2).unwrap().as_str()))
}

fn parse_line(line: &str, mentions: &[Mention]) -> String {
    let chars = line.chars().collect::<Vec<_>>();
    let mut out = String::with_capacity(line.len());
    let mut pos = 0;

    while pos < chars.len() {
        if chars[pos] == '@' && chars.get(pos + 1) == Some(&'@') {
            out.push_str("@@");
            pos += 2;
            continue;
        }

        if chars[pos] == '@'
            && let Some(mention) = match_mention(&chars, pos, mentions)
        {
            out.push_str(&format!(
                "[@{}](/users/{}){{: .mention .registered-user {}}}",
                escape_name(mention.name),
                mention.user_id,
                mention.classes
            ));
            pos += 1 + mention.name.chars().count();

            continue;
        }

        if chars[pos] == '`' {
            let (code, next) = skip_code(&chars, pos);

            if let Some(code) = code {
                out.push_str(&code);
                pos = next;
            } else {
                // unterminated code span: keep the backtick, continue after it
                out.push('`');
                pos += 1;
            }

            continue;
        }

        out.push(chars[pos]);
        pos += 1;
    }

    out
}

fn match_mention<'a>(chars: &[char], pos: usize, mentions: &[Mention<'a>]) -> Option<Mention<'a>> {
    mentions.iter().copied().find(|mention| {
        let name = mention.name.chars().collect::<Vec<_>>();
        let Some(candidate) = chars.get(pos + 1..pos + 1 + name.len()) else {
            return false;
        };

        if candidate != name.as_slice() {
            return false;
        }

        let next = chars.get(pos + 1 + name.len()).copied();
        !(name.last().copied().is_some_and(is_word_char) && next.is_some_and(is_word_char))
    })
}

fn escape_name(name: &str) -> String {
    let mut escaped = String::with_capacity(name.len());

    for c in name.chars() {
        if c.is_ascii_punctuation() {
            escaped.push('\\');
        }
        escaped.push(c);
    }

    escaped
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn skip_code(chars: &[char], pos: usize) -> (Option<String>, usize) {
    let mut code = String::from("`");
    let mut i = pos + 1;

    while i < chars.len() {
        if chars[i] == '`' {
            code.push('`');
            return (Some(code), i + 1);
        }

        if chars[i] == '\\' && chars.get(i + 1) == Some(&'`') {
            code.push_str("\\`");
            i += 2;
            continue;
        }

        code.push(chars[i]);
        i += 1;
    }

    (None, i)
}
