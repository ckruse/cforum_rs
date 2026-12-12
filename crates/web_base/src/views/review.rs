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

use cf_domains::messages::MessageWithThread;
use cf_domains::paths;
use cf_domains::reviews::archetype::Archetype;
use cf_domains::reviews::code::CodeStats;
use jiff::civil::Date;

use crate::helpers::{self, MONTH_NAMES};
use crate::middlewares::context::Ctx;

const WIKI_ELEMENT_URL: &str = "https://wiki.selfhtml.org/wiki/HTML/Elemente/";

pub struct MessageLink {
    pub url: String,
    pub subject: String,
    pub author: String,
    pub avatar: Option<String>,
    pub datetime: String,
    pub date: String,
}

pub fn message_link(ctx: &Ctx, entry: &MessageWithThread) -> MessageLink {
    MessageLink {
        url: helpers::message_url(ctx, &entry.thread, &entry.message),
        subject: entry.message.subject.clone(),
        author: entry.message.author.clone(),
        avatar: paths::avatar_url(&ctx.config, entry.message.user.as_deref()),
        datetime: helpers::iso_datetime(&entry.message.created_at),
        date: helpers::format_date(&entry.message.created_at, Some("%d.%m.%Y, %H:%M Uhr")),
    }
}

pub struct Change {
    pub marker: String,
    pub text: String,
}

fn percent_change(current: i64, previous: i64) -> Option<i64> {
    if previous <= 0 {
        return None;
    }

    Some((current - previous) * 100 / previous)
}

pub fn delta(current: i64, previous: i64, previous_year: i16) -> Option<String> {
    let percent = percent_change(current, previous)?;

    Some(match percent {
        0 => format!("ungefähr so viele wie {previous_year}"),
        p if p > 0 => format!("{} % mehr als {previous_year}", helpers::number(&p)),
        p => format!("{} % weniger als {previous_year}", helpers::number(&-p)),
    })
}

pub fn change(current: i64, previous: i64, previous_year: i16) -> Option<Change> {
    let percent = percent_change(current, previous)?;

    let marker = match percent {
        0 => "± 0 %".to_owned(),
        p if p > 0 => format!("▲ {} %", helpers::number(&p)),
        p => format!("▼ {} %", helpers::number(&-p)),
    };

    Some(Change {
        marker,
        text: delta(current, previous, previous_year)?,
    })
}

pub fn percent(part: i64, total: i64) -> i64 {
    if total <= 0 { 0 } else { part * 100 / total }
}

pub fn duration(seconds: i64) -> String {
    let (value, one, many) = match seconds {
        s if s < 60 => (s, "Sekunde", "Sekunden"),
        s if s < 60 * 60 => (s / 60, "Minute", "Minuten"),
        s if s < 24 * 60 * 60 => (s / (60 * 60), "Stunde", "Stunden"),
        s => (s / (24 * 60 * 60), "Tag", "Tage"),
    };

    format!("{} {}", helpers::number(&value), if value == 1 { one } else { many })
}

pub fn long_date(date: Date) -> String {
    let month = usize::try_from(date.month() - 1)
        .ok()
        .and_then(|i| MONTH_NAMES.get(i))
        .copied()
        .unwrap_or_default();

    format!("{}. {month} {}", date.day(), date.year())
}

pub fn iso_date(date: Date) -> String {
    format!("{:04}-{:02}-{:02}", date.year(), date.month(), date.day())
}

pub struct ArchetypeView {
    pub title: &'static str,
    pub description: &'static str,
}

pub fn archetype(archetype: Archetype) -> ArchetypeView {
    let (title, description) = match archetype {
        Archetype::KnowledgeSource => ("Wissensquelle", "Viele Antworten wurden als Lösung akzeptiert."),
        Archetype::FireBrigade => {
            ("Feuerwehr", "Auf Fragen kam meist in weniger als einer halben Stunde eine Antwort.")
        }
        Archetype::CodeSmith => ("Codeschmiede", "In mindestens jedem dritten Beitrag steckte ein Codeblock."),
        Archetype::NightOwl => ("Nachteule", "Viele Beiträge entstanden zwischen 22 und 4 Uhr."),
        Archetype::EarlyBird => ("Lerche", "Viele Beiträge entstanden schon zwischen 5 und 8 Uhr morgens."),
        Archetype::Inquisitive => ("Neugiernase", "Mindestens jeder zweite Beitrag hat einen neuen Thread eröffnet."),
        Archetype::Allrounder => ("Allrounder", "Unterwegs in mindestens 15 verschiedenen Themen."),
        Archetype::Regular => ("Stammgast", "Regelmäßig dabei, ohne sich auf eine Rolle festlegen zu lassen."),
        Archetype::Insider => ("Geheimtipp", "Selten zu lesen, aber dafür umso wertvoller."),
    };

    ArchetypeView { title, description }
}

pub struct CodeView {
    pub blocks: String,
    pub language: Option<(String, String)>,
    pub color: Option<ColorView>,
    pub element: Option<ElementView>,
}

pub struct ColorView {
    pub hex: String,
    pub name: Option<&'static str>,
    pub count: String,
}

pub struct ElementView {
    pub name: String,
    pub url: String,
    pub count: String,
}

pub fn code(stats: &CodeStats) -> Option<CodeView> {
    if stats.blocks == 0 {
        return None;
    }

    Some(CodeView {
        blocks: helpers::number(&stats.blocks),
        language: stats
            .language()
            .map(|(lang, count)| (language_label(&lang), helpers::number(&count))),
        color: stats.color().map(|(color, count)| ColorView {
            hex: color.hex(),
            name: color.name(),
            count: helpers::number(&count),
        }),
        element: stats.element().map(|(name, count)| ElementView {
            url: format!("{WIKI_ELEMENT_URL}{name}"),
            name,
            count: helpers::number(&count),
        }),
    })
}

fn language_label(lang: &str) -> String {
    match lang {
        "javascript" => "JavaScript",
        "typescript" => "TypeScript",
        "html" => "HTML",
        "css" => "CSS",
        "scss" => "SCSS",
        "php" => "PHP",
        "sql" => "SQL",
        "json" => "JSON",
        "xml" => "XML",
        "svg" => "SVG",
        "yaml" => "YAML",
        "python" => "Python",
        "bash" => "Bash",
        "markdown" => "Markdown",
        "apache" => "Apache",
        "nginx" => "nginx",
        "cpp" => "C++",
        "c" => "C",
        "java" => "Java",
        "ruby" => "Ruby",
        "rust" => "Rust",
        "perl" => "Perl",
        other => other,
    }
    .to_owned()
}

pub struct Hour {
    pub hour: usize,
    pub value: i64,
    pub label: String,
    pub count: String,
    pub percent: i64,
}

pub fn hours(hours: &[i64; 24]) -> Vec<Hour> {
    let max = hours.iter().copied().max().unwrap_or(0);

    hours
        .iter()
        .enumerate()
        .map(|(hour, count)| Hour {
            hour,
            value: *count,
            label: format!("{hour} bis {} Uhr", (hour + 1) % 24),
            count: helpers::number(count),
            percent: percent(*count, max),
        })
        .collect()
}

pub fn hours_summary(hours: &[i64; 24]) -> String {
    let total = hours.iter().sum::<i64>();
    let night = hours
        .iter()
        .enumerate()
        .filter(|(hour, _)| *hour >= 22 || *hour < 4)
        .map(|(_, count)| count)
        .sum::<i64>();
    let peak = hours
        .iter()
        .enumerate()
        .max_by(|(a_hour, a), (b_hour, b)| a.cmp(b).then_with(|| b_hour.cmp(a_hour)))
        .map_or(0, |(hour, _)| hour);

    format!(
        "Die meisten Beiträge entstanden zwischen {peak} und {} Uhr, {} % zwischen 22 und 4 Uhr.",
        (peak + 1) % 24,
        percent(night, total)
    )
}

pub struct ReviewYear {
    pub year: i16,
    pub count: i64,
    pub url: String,
    pub level: i64,
}

impl ReviewYear {
    pub fn digit(&self) -> i16 {
        self.year.rem_euclid(10)
    }
}

pub struct ReviewDecade {
    pub decade: i16,
    pub years: Vec<ReviewYear>,
}

pub fn review_decades(mut years: Vec<ReviewYear>) -> Vec<ReviewDecade> {
    let max = years.iter().map(|year| year.count).max().unwrap_or(0);

    for year in &mut years {
        year.level = (1..4).find(|level| year.count * 16 <= max * level * level).unwrap_or(4);
    }

    let mut decades: Vec<ReviewDecade> = Vec::new();

    for year in years {
        let decade = year.year - year.digit();

        match decades.last_mut() {
            Some(last) if last.decade == decade => last.years.push(year),
            _ => decades.push(ReviewDecade {
                decade,
                years: vec![year],
            }),
        }
    }

    for decade in &mut decades {
        decade.years.reverse();
    }

    decades.reverse();
    decades
}
