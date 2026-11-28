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

#[cfg(test)]
mod tests;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Term {
    pub text: String,
    pub phrase: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Terms {
    pub include: Vec<Term>,
    pub exclude: Vec<Term>,
}

impl Terms {
    pub fn is_empty(&self) -> bool {
        self.include.is_empty() && self.exclude.is_empty()
    }

    pub fn tsquery(&self) -> String {
        let include = self.include.iter().map(|term| ts_term(&term.text, ""));
        let exclude = self.exclude.iter().map(|term| ts_term(&term.text, "!"));

        include.chain(exclude).collect::<Vec<_>>().join(" & ")
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    pub all: Terms,
    pub author: Terms,
    pub title: Terms,
    pub content: Terms,
    pub tags: Terms,
}

impl Query {
    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
            && self.author.is_empty()
            && self.title.is_empty()
            && self.content.is_empty()
            && self.tags.is_empty()
    }

    fn terms(&mut self, field: Field) -> &mut Terms {
        match field {
            Field::All => &mut self.all,
            Field::Author => &mut self.author,
            Field::Title => &mut self.title,
            Field::Content => &mut self.content,
            Field::Tags => &mut self.tags,
        }
    }
}

#[derive(Clone, Copy)]
enum Field {
    All,
    Author,
    Title,
    Content,
    Tags,
}

const PREFIXES: [(&str, Field); 4] = [
    ("author:", Field::Author),
    ("title:", Field::Title),
    ("body:", Field::Content),
    ("tag:", Field::Tags),
];

pub fn parse(input: &str) -> Query {
    let mut query = Query::default();
    let mut rest = input.trim_start();
    let mut field = Field::All;
    let mut exclude = false;

    while !rest.is_empty() {
        if let Some(remaining) = rest.strip_prefix('-') {
            exclude = true;
            rest = remaining;
            continue;
        }

        if let Some(remaining) = rest.strip_prefix('+') {
            exclude = false;
            rest = remaining;
            continue;
        }

        if let Some((remaining, prefix_field)) = strip_field_prefix(rest) {
            field = prefix_field;
            rest = remaining.trim_start();
            continue;
        }

        let (text, phrase, remaining) = match rest.strip_prefix('"') {
            Some(quoted) => {
                let (text, remaining) = read_phrase(quoted);
                (text, true, remaining)
            }
            None => {
                let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
                (rest[..end].to_owned(), false, &rest[end..])
            }
        };

        let text = text.trim();

        if !text.is_empty() {
            let terms = query.terms(field);
            let list = if exclude {
                &mut terms.exclude
            } else {
                &mut terms.include
            };

            list.push(Term {
                text: text.to_owned(),
                phrase,
            });
        }

        rest = remaining.trim_start();
        field = Field::All;
        exclude = false;
    }

    query
}

fn strip_field_prefix(input: &str) -> Option<(&str, Field)> {
    PREFIXES
        .iter()
        .find_map(|(prefix, field)| input.strip_prefix(prefix).map(|remaining| (remaining, *field)))
}

fn read_phrase(input: &str) -> (String, &str) {
    let mut text = String::new();
    let mut chars = input.char_indices();

    while let Some((i, c)) = chars.next() {
        match c {
            '"' => return (text, &input[i + 1..]),
            '\\' if input[i + 1..].starts_with('"') => {
                text.push('"');
                chars.next();
            }
            c => text.push(c),
        }
    }

    (text, "")
}

fn ts_term(term: &str, prefix: &str) -> String {
    match term.strip_suffix('*').filter(|stem| !stem.is_empty()) {
        Some(stem) => format!("{prefix}{}:*", quote(stem)),
        None => format!("{prefix}{}", quote(term)),
    }
}

fn quote(term: &str) -> String {
    format!("'{}'", term.replace('\\', "\\\\").replace('\'', "''"))
}
