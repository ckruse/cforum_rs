use std::sync::LazyLock;

use regex::Regex;

#[cfg(test)]
mod tests;

static FENCE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:> *)*\s*(`{3,}|~{3,})").unwrap());
static BLOCK_START: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:[-+*](?:\s|$)|#{1,6}(?:\s|$)|>|=+\s*$|-+\s*$|(?:[*_]\s*){3,}$|\|)").unwrap());
static ORDERED_LIST: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\d+)([.)])(\s|$)").unwrap());

pub fn split(markdown: &str) -> (&str, Option<&str>) {
    let mut fence: Option<&str> = None;
    let mut previous_blank = true;
    let mut pos = 0;

    for line in markdown.split_inclusive('\n') {
        let start = pos;
        pos += line.len();
        let content = line.trim_end_matches('\n');
        let fence_match = FENCE.captures(content).map(|c| c.get(1).unwrap().as_str());

        if let Some(open) = fence {
            if let Some(close) = fence_match
                && close.starts_with(&open[..1])
                && close.len() >= open.len()
            {
                fence = None;
            }

            previous_blank = false;
            continue;
        }

        if fence_match.is_some() {
            fence = fence_match;
            previous_blank = false;
            continue;
        }

        if line == "-- \n" && previous_blank && !markdown[start + 4..].contains("-- \n") {
            return (&markdown[..start], Some(&markdown[start + 4..]));
        }

        previous_blank = content.trim().is_empty();
    }

    (markdown, None)
}

pub fn inline_source(signature: &str) -> String {
    signature
        .lines()
        .map(str::trim_start)
        .filter(|line| !line.is_empty())
        .map(|line| {
            if BLOCK_START.is_match(line) {
                format!("\\{line}")
            } else if ORDERED_LIST.is_match(line) {
                ORDERED_LIST.replace(line, "$1\\$2$3").into_owned()
            } else {
                line.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}
