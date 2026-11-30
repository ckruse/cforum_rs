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

use cf_domains::settings::{self, ADMIN_KEYS, AdminInput, Options};

const YES_NO: &[(&str, &str)] = &[("yes", "ja"), ("no", "nein")];
const STANDARD_VIEWS: &[(&str, &str)] = &[
    ("thread-view", "Thread-Ansicht"),
    ("nested-view", "Verschachtelte Ansicht"),
];
const SORT_THREADS: &[(&str, &str)] = &[
    ("newest-first", "neueste Beiträge zuerst"),
    ("descending", "neueste Threads zuerst"),
    ("ascending", "älteste Threads zuerst"),
];
const ARCHIVE_BY: &[(&str, &str)] = &[
    ("oldest_message", "ältester Beitrag"),
    ("oldest_thread", "ältester Thread"),
];

const PATTERN_HELP: &str =
    "Ein regulärer Ausdruck pro Zeile, Groß- und Kleinschreibung werden ignoriert. Eine leere Liste sperrt nichts.";
const RESOURCE_HELP: &str = "Nur https.";
const DATE_HELP: &str = "strftime-Format, z. B. %d.%m.%Y %H:%M";
const EXCERPT_LENGTH: usize = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    YesNo,
    Choice(&'static [(&'static str, &'static str)]),
    Integer,
    Float,
    Text,
    Url,
    Lines,
    LongText,
}

#[derive(Debug)]
struct Field {
    key: &'static str,
    label: &'static str,
    kind: Kind,
    help: &'static str,
}

const fn field(key: &'static str, label: &'static str, kind: Kind, help: &'static str) -> Field {
    Field { key, label, kind, help }
}

#[derive(Debug)]
struct Section {
    id: &'static str,
    legend: &'static str,
    fields: &'static [Field],
}

const SECTIONS: &[Section] = &[
    Section {
        id: "general",
        legend: "Allgemein",
        fields: &[
            field(
                "locked",
                "Gesperrt",
                Kind::YesNo,
                "Eine Sperre gilt für alle außer Admins, auf jeder Seite des Forums oder der Instanz.",
            ),
            field("css_ressource", "Zusätzliche CSS-Datei", Kind::Url, RESOURCE_HELP),
            field("js_ressource", "Zusätzliche JavaScript-Datei", Kind::Url, RESOURCE_HELP),
            field("motd", "Mitteilung des Tages", Kind::LongText, ""),
            field("standard_view", "Standardansicht", Kind::Choice(STANDARD_VIEWS), ""),
            field("sort_threads", "Thread-Sortierung", Kind::Choice(SORT_THREADS), ""),
            field("pagination", "Threads pro Seite", Kind::Integer, ""),
        ],
    },
    Section {
        id: "messages",
        legend: "Beiträge",
        fields: &[
            field("min_message_length", "Minimale Beitragslänge", Kind::Integer, ""),
            field("max_message_length", "Maximale Beitragslänge", Kind::Integer, ""),
            field("min_tags_per_message", "Minimale Anzahl Tags je Beitrag", Kind::Integer, ""),
            field("max_tags_per_message", "Maximale Anzahl Tags je Beitrag", Kind::Integer, ""),
            field("max_image_filesize", "Maximale Bildgröße in MB", Kind::Integer, ""),
        ],
    },
    Section {
        id: "editing",
        legend: "Bearbeiten",
        fields: &[
            field(
                "editing_enabled",
                "Bearbeiten erlaubt",
                Kind::YesNo,
                "Bei „nein“ bearbeiten nur noch Moderatoren und Admins.",
            ),
            field("max_editable_age", "Bearbeitungsfenster in Minuten", Kind::Integer, ""),
            field(
                "edit_until_has_answer",
                "Nur bis zur ersten Antwort",
                Kind::YesNo,
                "Moderatoren und Admins sind davon nicht betroffen.",
            ),
        ],
    },
    Section {
        id: "archiver",
        legend: "Archivierung",
        fields: &[
            field("archiver_active", "Archivierung aktiv", Kind::YesNo, ""),
            field("archive_by", "Archivierungs-Reihenfolge", Kind::Choice(ARCHIVE_BY), ""),
            field("max_threads", "Maximale Anzahl Threads", Kind::Integer, "0 schaltet die Begrenzung ab."),
            field(
                "max_messages_per_thread",
                "Maximale Anzahl Beiträge je Thread",
                Kind::Integer,
                "0 schaltet die Begrenzung ab.",
            ),
            field(
                "max_age_deleted",
                "Höchstalter gelöschter Threads in Tagen",
                Kind::Integer,
                "0 archiviert sie nicht nach Alter.",
            ),
            field(
                "max_age_no_archive",
                "Höchstalter von Threads mit „nicht archivieren“ in Tagen",
                Kind::Integer,
                "0 löscht sie nicht nach Alter.",
            ),
            field(
                "cites_min_age_to_archive",
                "Mindestalter von Zitaten vor der Archivierung in Wochen",
                Kind::Integer,
                "",
            ),
        ],
    },
    Section {
        id: "dates",
        legend: "Datumsformate",
        fields: &[
            field("date_format_index", "Übersicht und Thread-Baum", Kind::Text, DATE_HELP),
            field("date_format_post", "Beiträge", Kind::Text, DATE_HELP),
            field("date_format_search", "Suchergebnisse", Kind::Text, DATE_HELP),
            field("date_format_blog_index", "Blog-Übersicht", Kind::Text, DATE_HELP),
            field("date_format_default", "Standard", Kind::Text, DATE_HELP),
        ],
    },
    Section {
        id: "scoring",
        legend: "Punkte",
        fields: &[
            field("vote_up_value", "Punkte für eine positive Bewertung", Kind::Integer, ""),
            field("vote_down_value", "Punkte für eine negative Bewertung", Kind::Integer, ""),
            field("accept_value", "Punkte für eine akzeptierte Antwort", Kind::Integer, ""),
            field(
                "accept_self_value",
                "Punkte für eine akzeptierte eigene Antwort",
                Kind::Integer,
                "Wenn Frage und Antwort vom selben Benutzer stammen.",
            ),
        ],
    },
    Section {
        id: "spam",
        legend: "Spam-Schutz",
        fields: &[
            field("subject_black_list", "Gesperrte Betreffe", Kind::Lines, PATTERN_HELP),
            field("url_black_list", "Gesperrte URLs", Kind::Lines, PATTERN_HELP),
            field("content_black_list", "Gesperrte Inhalte", Kind::Lines, PATTERN_HELP),
            field("nick_black_list", "Gesperrte Benutzernamen", Kind::Lines, PATTERN_HELP),
            field("links_white_list", "Links ohne rel=nofollow", Kind::Lines, "Ein regulärer Ausdruck pro Zeile."),
        ],
    },
    Section {
        id: "search",
        legend: "Suche",
        fields: &[
            field("search_forum_relevance", "Gewichtung von Forenbeiträgen", Kind::Float, ""),
            field("search_cites_relevance", "Gewichtung von Zitaten", Kind::Float, ""),
        ],
    },
];

#[derive(Debug)]
pub struct Choice {
    pub value: &'static str,
    pub label: &'static str,
}

#[derive(Debug)]
pub struct FieldView {
    pub key: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    pub control: &'static str,
    pub input_type: &'static str,
    pub attributes: &'static str,
    pub choices: Vec<Choice>,
    pub placeholder: String,
    pub value: String,
    pub note: String,
    pub removable: bool,
}

#[derive(Debug)]
pub struct SectionView {
    pub id: &'static str,
    pub legend: &'static str,
    pub fields: Vec<FieldView>,
}

#[derive(Debug)]
pub struct AddChoice {
    pub key: &'static str,
    pub label: String,
}

#[derive(Debug)]
pub struct AddGroup {
    pub legend: &'static str,
    pub choices: Vec<AddChoice>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Global,
    Forum,
}

impl Scope {
    pub fn keys(self) -> Vec<&'static str> {
        settings::admin_keys(self == Scope::Forum)
    }

    fn note_prefix(self) -> &'static str {
        match self {
            Scope::Global => "Standard",
            Scope::Forum => "global",
        }
    }
}

#[derive(Debug)]
pub struct FormState {
    pub scope: Scope,
    pub values: HashMap<String, String>,
    pub keys: Vec<&'static str>,
}

impl FormState {
    pub fn stored(scope: Scope, options: Option<&Options>) -> Self {
        let values = options
            .map(|options| settings::option_values(options, &scope.keys()))
            .unwrap_or_default();

        Self::new(scope, values)
    }

    pub fn submitted(scope: Scope, input: AdminInput) -> Self {
        Self::new(scope, input.values)
    }

    fn new(scope: Scope, values: HashMap<String, String>) -> Self {
        let keys = scope
            .keys()
            .into_iter()
            .filter(|key| scope == Scope::Global || values.contains_key(*key))
            .collect();

        Self { scope, values, keys }
    }

    pub fn add(&mut self, key: &str) {
        let Some(key) = self.scope.keys().into_iter().find(|candidate| *candidate == key) else {
            return;
        };

        if !self.keys.contains(&key) {
            self.keys.push(key);
            self.values.insert(key.to_owned(), String::new());
        }
    }

    fn shows(&self, key: &str) -> bool {
        self.keys.contains(&key)
    }
}

pub fn sections(state: &FormState, fallback: &Options) -> Vec<SectionView> {
    let defaults = settings::option_values(fallback, ADMIN_KEYS);

    SECTIONS
        .iter()
        .map(|section| SectionView {
            id: section.id,
            legend: section.legend,
            fields: section
                .fields
                .iter()
                .filter(|field| state.shows(field.key))
                .map(|field| field_view(field, state, &defaults))
                .collect(),
        })
        .filter(|section| !section.fields.is_empty())
        .collect()
}

pub fn addable(state: &FormState, fallback: &Options) -> Vec<AddGroup> {
    if state.scope != Scope::Forum {
        return Vec::new();
    }

    let defaults = settings::option_values(fallback, ADMIN_KEYS);
    let keys = state.scope.keys();

    SECTIONS
        .iter()
        .map(|section| AddGroup {
            legend: section.legend,
            choices: section
                .fields
                .iter()
                .filter(|field| keys.contains(&field.key) && !state.shows(field.key))
                .map(|field| AddChoice {
                    key: field.key,
                    label: format!("{} ({})", field.label, note(state.scope, field, &defaults)),
                })
                .collect(),
        })
        .filter(|group| !group.choices.is_empty())
        .collect()
}

fn note(scope: Scope, field: &Field, defaults: &HashMap<String, String>) -> String {
    let default = defaults.get(field.key).map(String::as_str).unwrap_or_default();

    format!("{}: {}", scope.note_prefix(), display(field.kind, default))
}

fn field_view(field: &Field, state: &FormState, defaults: &HashMap<String, String>) -> FieldView {
    let (control, input_type, attributes) = match field.kind {
        Kind::YesNo | Kind::Choice(_) => ("select", "", ""),
        Kind::Integer => ("input", "number", "step=\"1\" inputmode=\"numeric\""),
        Kind::Float => ("input", "number", "step=\"any\" inputmode=\"decimal\""),
        Kind::Text => ("input", "text", "spellcheck=\"false\""),
        Kind::Url => ("input", "url", "placeholder=\"https://\""),
        Kind::Lines => ("textarea", "", "class=\"code\" rows=\"4\" spellcheck=\"false\""),
        Kind::LongText => ("textarea", "", "rows=\"3\""),
    };

    let choices = choices(field.kind)
        .iter()
        .map(|(value, label)| Choice { value, label })
        .collect();

    let default = defaults.get(field.key).map(String::as_str).unwrap_or_default();

    let placeholder = match state.scope {
        Scope::Global => format!("Standard ({})", display(field.kind, default)),
        Scope::Forum => "– bitte wählen –".to_owned(),
    };

    FieldView {
        key: field.key,
        label: field.label,
        help: field.help,
        control,
        input_type,
        attributes,
        choices,
        placeholder,
        value: state.values.get(field.key).cloned().unwrap_or_default(),
        note: note(state.scope, field, defaults),
        removable: state.scope == Scope::Forum,
    }
}

fn choices(kind: Kind) -> &'static [(&'static str, &'static str)] {
    match kind {
        Kind::YesNo => YES_NO,
        Kind::Choice(choices) => choices,
        _ => &[],
    }
}

fn display(kind: Kind, value: &str) -> String {
    if value.trim().is_empty() {
        return "leer".to_owned();
    }

    if let Some((_, label)) = choices(kind).iter().find(|(choice, _)| *choice == value) {
        return format!("„{label}“");
    }

    let joined = value
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(", ");

    if joined.chars().count() <= EXCERPT_LENGTH {
        return format!("„{joined}“");
    }

    format!("„{} …“", joined.chars().take(EXCERPT_LENGTH).collect::<String>())
}

#[cfg(test)]
mod tests;
