use std::time::Duration;

use jiff_sqlx::DateTime;
use similar::{ChangeTag, TextDiff};

use super::Message;
use super::update::MessageVersion;

#[cfg(test)]
mod tests;

const DIFF_TIMEOUT: Duration = Duration::from_millis(100);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartKind {
    Same,
    Added,
    Removed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub kind: PartKind,
    pub text: String,
}

pub fn diff(old: &str, new: &str) -> Vec<Part> {
    let old_tokens = tokenize(old);
    let new_tokens = tokenize(new);
    let diff = TextDiff::configure()
        .timeout(DIFF_TIMEOUT)
        .diff_slices(&old_tokens, &new_tokens);
    let mut parts: Vec<Part> = Vec::new();

    for change in diff.iter_all_changes() {
        let kind = match change.tag() {
            ChangeTag::Equal => PartKind::Same,
            ChangeTag::Insert => PartKind::Added,
            ChangeTag::Delete => PartKind::Removed,
        };

        match parts.last_mut() {
            Some(last) if last.kind == kind => last.text.push_str(change.value()),
            _ => parts.push(Part {
                kind,
                text: change.value().to_owned(),
            }),
        }
    }

    parts
}

fn tokenize(text: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let mut start = 0;
    let mut in_whitespace = false;

    for (index, ch) in text.char_indices() {
        if ch == '\n' {
            if start < index {
                tokens.push(&text[start..index]);
            }

            tokens.push(&text[index..index + 1]);
            start = index + 1;
            continue;
        }

        if start < index && in_whitespace != ch.is_whitespace() {
            tokens.push(&text[start..index]);
            start = index;
        }

        in_whitespace = ch.is_whitespace();
    }

    if start < text.len() {
        tokens.push(&text[start..]);
    }

    tokens
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stand {
    pub version_id: Option<i64>,
    pub subject: String,
    pub content: String,
    pub author: String,
    pub user_id: Option<i64>,
    pub written_at: DateTime,
    pub original: bool,
}

pub fn stands(message: &Message, versions: &[MessageVersion]) -> Vec<Stand> {
    let Some(newest) = versions.first() else {
        return Vec::new();
    };

    let mut stands = vec![Stand {
        version_id: None,
        subject: message.subject.clone(),
        content: message.content.clone(),
        author: newest.author.clone(),
        user_id: newest.user_id,
        written_at: newest.created_at,
        original: false,
    }];

    for (index, version) in versions.iter().enumerate() {
        let writer = versions.get(index + 1);

        stands.push(Stand {
            version_id: Some(version.message_version_id),
            subject: version.subject.clone(),
            content: version.content.clone(),
            author: writer.map_or_else(|| message.author.clone(), |w| w.author.clone()),
            user_id: writer.map_or(message.user_id, |w| w.user_id),
            written_at: writer.map_or(message.created_at, |w| w.created_at),
            original: writer.is_none(),
        });
    }

    stands
}

pub struct Compared {
    pub stand: Stand,
    pub subject: Vec<Part>,
    pub content: Vec<Part>,
    pub unchanged: bool,
}

pub fn compare(stands: Vec<Stand>) -> Vec<Compared> {
    let older = stands
        .iter()
        .skip(1)
        .map(|s| Some((s.subject.clone(), s.content.clone())))
        .chain(std::iter::once(None))
        .collect::<Vec<_>>();

    stands
        .into_iter()
        .zip(older)
        .map(|(stand, older)| match older {
            Some((subject, content)) => Compared {
                subject: if subject == stand.subject {
                    Vec::new()
                } else {
                    diff(&subject, &stand.subject)
                },
                content: diff(&content, &stand.content),
                unchanged: subject == stand.subject && content == stand.content,
                stand,
            },
            None => Compared {
                subject: Vec::new(),
                content: vec![Part {
                    kind: PartKind::Same,
                    text: stand.content.clone(),
                }],
                unchanged: false,
                stand,
            },
        })
        .collect()
}
