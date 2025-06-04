use comrak::nodes::NodeValue;
use comrak::{Arena, parse_document};

use crate::protect::{protect, restore};
use crate::{fixes, options};

#[cfg(test)]
mod tests;

pub fn image_sources(markdown: &str) -> Vec<String> {
    let markdown = fixes::manual_fixes(markdown);
    let body = protect(&markdown, false);

    let arena = Arena::new();
    let root = parse_document(&arena, &body, &options(false));

    root.descendants()
        .filter_map(|node| match &node.data().value {
            NodeValue::Image(link) => Some(restore(&link.url).into_owned()),
            _ => None,
        })
        .collect()
}
