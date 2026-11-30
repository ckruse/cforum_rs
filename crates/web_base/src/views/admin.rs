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

use askama::Template;
use cf_core::config::Config;
use cf_domains::accounts::{AdminColumn, NewProfile};
use cf_domains::auditing::AuditEntry;
use cf_domains::events::{AdminEventColumn, Event};
use cf_domains::forums::ForumType;
use cf_domains::groups::PermissionType;
use cf_domains::paths as domain_paths;
use cf_domains::redirections::AdminRedirectionColumn;
use cf_domains::search::sections::SectionType;
use jiff_sqlx::DateTime;

use crate::middlewares::context::Ctx;
use crate::views::events::{TimeLabel, date_label};
use crate::views::users::SortHeader;
use crate::{helpers, paths};

pub mod settings;

#[derive(Debug)]
pub struct AdminNavItem {
    pub label: &'static str,
    pub url: String,
    pub current: bool,
}

#[derive(Template, Debug)]
#[template(path = "admin/_subnav.html.j2")]
pub struct AdminSubnav {
    items: Vec<AdminNavItem>,
    actions: Vec<AdminNavItem>,
}

impl AdminSubnav {
    pub fn new(ctx: &Ctx) -> Self {
        let items = nav_entries(&ctx.config)
            .into_iter()
            .map(|(label, url)| {
                let current = url_path(&url) == ctx.original_path;

                AdminNavItem { label, url, current }
            })
            .collect();

        Self {
            items,
            actions: Vec::new(),
        }
    }

    pub fn with_action(mut self, label: &'static str, url: String) -> Self {
        self.actions.push(AdminNavItem {
            label,
            url,
            current: false,
        });

        self
    }
}

fn nav_entries(config: &Config) -> [(&'static str, String); 14] {
    [
        ("Administration", domain_paths::admin_url(config)),
        ("Benutzer", domain_paths::admin_users_url(config)),
        ("Neue Profile", domain_paths::admin_new_profiles_url(config)),
        ("Einstellungen", domain_paths::admin_settings_url(config)),
        ("Foren", domain_paths::admin_forums_url(config)),
        ("Gruppen", domain_paths::admin_groups_url(config)),
        ("Medaillen", domain_paths::admin_badges_url(config)),
        ("Medaillen-Gruppen", domain_paths::admin_badge_groups_url(config)),
        ("Suchbereiche", domain_paths::admin_search_sections_url(config)),
        ("Bilder", domain_paths::admin_images_url(config)),
        ("Audit", domain_paths::admin_audit_url(config)),
        ("Weiterleitungen", domain_paths::admin_redirections_url(config)),
        ("Adventskalender", domain_paths::admin_advent_url(config)),
        ("Termine", domain_paths::admin_events_url(config)),
    ]
}

fn url_path(url: &str) -> &str {
    url.split_once("://")
        .and_then(|(_, rest)| rest.find('/').map(|idx| &rest[idx..]))
        .unwrap_or(url)
}

#[derive(Debug)]
pub struct Card {
    pub url: String,
    pub label: &'static str,
    pub figure: String,
    pub note: String,
}

impl Card {
    pub fn new(url: String, label: &'static str, figure: i64, note: impl Into<String>) -> Self {
        Self {
            url,
            label,
            figure: helpers::number(&figure),
            note: note.into(),
        }
    }
}

#[derive(Debug)]
pub struct AuditRow {
    pub act: String,
    pub actor: Actor,
    pub object: AuditObject,
    pub date: String,
    pub datetime: String,
}

#[derive(Debug)]
pub struct AuditObject {
    pub text: String,
    pub url: Option<String>,
    pub deleted: bool,
}

pub fn audit_rows(ctx: &Ctx, entries: &[AuditEntry]) -> Vec<AuditRow> {
    entries
        .iter()
        .map(|entry| AuditRow {
            act: act_label(&entry.relation, &entry.act),
            actor: actor(ctx, entry),
            object: audit_object(ctx, entry),
            date: helpers::posting_date_post(ctx, &entry.created_at),
            datetime: helpers::iso_datetime(&entry.created_at),
        })
        .collect()
}

pub fn permission_label(permission: PermissionType) -> &'static str {
    match permission {
        PermissionType::Private => "privat",
        PermissionType::Read => "lesen",
        PermissionType::Answer => "antworten",
        PermissionType::Write => "schreiben",
        PermissionType::KnownRead => "angemeldete Benutzer: lesen",
        PermissionType::KnownWrite => "angemeldete Benutzer: schreiben",
        PermissionType::Moderate => "moderieren",
    }
}

pub fn forum_type_label(kind: ForumType) -> &'static str {
    match kind {
        ForumType::Forum => "Forum",
        ForumType::Blog => "Blog",
    }
}

pub fn section_type_label(kind: SectionType) -> &'static str {
    match kind {
        SectionType::Forum => "Forum",
        SectionType::Cites => "Zitate",
    }
}

pub const AUDIT_OBJECTS: [(&str, &str); 22] = [
    ("threads", "Threads"),
    ("messages", "Beiträge"),
    ("message_versions", "Beitragsversionen"),
    ("moderation_queue", "Moderation"),
    ("cites", "Zitate"),
    ("users", "Benutzer"),
    ("scores", "Punkte"),
    ("tags", "Tags"),
    ("tag_synonyms", "Tag-Synonyme"),
    ("close_votes", "Sperr-Abstimmungen"),
    ("media", "Medien"),
    ("events", "Termine"),
    ("attendees", "Teilnehmer"),
    ("settings", "Einstellungen"),
    ("forums", "Foren"),
    ("groups", "Gruppen"),
    ("badges", "Medaillen"),
    ("badge_groups", "Medaillen-Gruppen"),
    ("badges_users", "Medaillen-Vergaben"),
    ("search_sections", "Suchbereiche"),
    ("redirections", "Weiterleitungen"),
    ("advent_calendar_days", "Adventskalender"),
];

const EXCERPT_LENGTH: usize = 80;
const DESCRIPTION_EXCERPT_LENGTH: usize = 300;

fn audit_object(ctx: &Ctx, entry: &AuditEntry) -> AuditObject {
    let text = object_text(entry).unwrap_or_else(|| format!("{} #{}", relation_label(&entry.relation), entry.relid));

    AuditObject {
        text,
        url: object_url(ctx, entry),
        deleted: entry.relation != "moderation_queue" && entry.link_deleted == Some(true),
    }
}

fn present(value: &Option<String>) -> Option<String> {
    value.as_ref().filter(|value| !value.is_empty()).cloned()
}

fn joined(first: Option<String>, second: Option<String>, separator: &str) -> Option<String> {
    match (first, second) {
        (Some(first), Some(second)) => Some(format!("{first}{separator}{second}")),
        (first, second) => first.or(second),
    }
}

fn excerpt(value: String, length: usize) -> String {
    if value.chars().count() <= length {
        return value;
    }

    format!("{} …", value.chars().take(length).collect::<String>())
}

fn object_text(entry: &AuditEntry) -> Option<String> {
    let label = present(&entry.label);
    let extra = present(&entry.label_extra);

    match entry.relation.as_str() {
        "redirections" => joined(label, extra, " ⇒ "),
        "tag_synonyms" => joined(label, extra, ": "),
        "advent_calendar_days" => joined(extra, label, ": "),
        "cites" => joined(label, extra.map(|extra| excerpt(extra, EXCERPT_LENGTH)), ": "),
        "scores" => label.map(|value| format!("{value} Punkte")),
        "settings" => Some(settings_text(entry, label, extra)),
        _ => label,
    }
}

fn settings_text(entry: &AuditEntry, forum: Option<String>, user: Option<String>) -> String {
    if let Some(forum) = forum {
        return format!("Forum „{forum}“");
    }

    if let Some(forum_id) = entry.target_id {
        return format!("Forum #{forum_id}");
    }

    if let Some(user) = user.or_else(|| present(&entry.target_key)) {
        return format!("Benutzer {user}");
    }

    "globale Einstellungen".to_owned()
}

fn object_url(ctx: &Ctx, entry: &AuditEntry) -> Option<String> {
    match entry.relation.as_str() {
        "messages" | "threads" | "message_versions" | "scores" | "close_votes" | "close_votes_voters" => {
            message_url(ctx, entry)
        }
        "moderation_queue" => entry
            .link_thread_slug
            .as_ref()
            .map(|_| domain_paths::moderation_entry_url(&ctx.config, entry.relid)),
        _ if matches!(entry.act.as_str(), "destroy" | "autodestroy" | "archive-del") => None,
        _ => target_url(ctx, entry),
    }
}

fn message_url(ctx: &Ctx, entry: &AuditEntry) -> Option<String> {
    let thread_slug = entry.link_thread_slug.as_deref()?;
    let message_id = entry.link_message_id?;
    let forum_id = entry.link_forum_id?;
    let forum = ctx.visible_forums.iter().find(|forum| forum.forum_id == forum_id)?;
    let url = domain_paths::message_url_for_slug(&ctx.config, Some(forum), thread_slug, message_id);

    if entry.link_deleted == Some(true) {
        Some(paths::with_params(&url, &ctx.url_flags, &[("view_all", Some("yes"))]))
    } else {
        Some(url)
    }
}

fn target_url(ctx: &Ctx, entry: &AuditEntry) -> Option<String> {
    let config = &ctx.config;
    let id = entry.target_id;
    let key = entry.target_key.as_deref().filter(|key| !key.is_empty());

    match entry.relation.as_str() {
        "users" => id.map(|id| paths::user_url(ctx, id)),
        "forums" => id.map(|id| domain_paths::admin_edit_forum_url(config, id)),
        "groups" => id.map(|id| domain_paths::admin_edit_group_url(config, id)),
        "badges" | "badges_users" => id.map(|id| domain_paths::admin_edit_badge_url(config, id)),
        "badge_groups" => id.map(|id| domain_paths::admin_edit_badge_group_url(config, id)),
        "search_sections" => id.map(|id| domain_paths::admin_edit_search_section_url(config, id)),
        "redirections" => id.map(|id| domain_paths::admin_edit_redirection_url(config, id)),
        "events" | "attendees" => id.map(|id| domain_paths::admin_edit_event_url(config, id)),
        "advent_calendar_days" => Some(domain_paths::admin_edit_advent_day_url(config, key?, id?)),
        "cites" => id.map(|id| domain_paths::cite_url(config, id)),
        "media" => key.map(|key| domain_paths::image_url(config, key)),
        "tags" => key.map(|key| domain_paths::tag_slug_path(config, key)),
        _ => None,
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Actor {
    User { name: String, url: String },
    Named(String),
    System,
    Unknown,
}

fn actor(ctx: &Ctx, entry: &AuditEntry) -> Actor {
    if let (Some(user_id), Some(username)) = (entry.user_id, entry.username.as_ref()) {
        return Actor::User {
            name: username.clone(),
            url: paths::user_url(ctx, user_id),
        };
    }

    if let Some(name) = contents_name(entry) {
        return Actor::Named(name);
    }

    match (entry.relation.as_str(), entry.act.as_str()) {
        ("users", "autodestroy") | ("cites", "archive" | "archive-del") => Actor::System,
        _ => Actor::Unknown,
    }
}

fn contents_name(entry: &AuditEntry) -> Option<String> {
    match (entry.relation.as_str(), entry.act.as_str()) {
        ("messages", "update" | "retag") => present(&entry.edit_author).or_else(|| present(&entry.author)),
        ("messages" | "message_versions", _) => present(&entry.author),
        ("users", "create") => present(&entry.contents_username),
        _ => None,
    }
}

pub fn relation_label(relation: &str) -> &str {
    match relation {
        "threads" => "Thread",
        "messages" => "Beitrag",
        "message_versions" => "Beitragsversion",
        "moderation_queue" => "Moderations-Eintrag",
        "cites" => "Zitat",
        "users" => "Benutzer",
        "scores" => "Punkte",
        "tags" => "Tag",
        "tag_synonyms" => "Tag-Synonym",
        "close_votes" => "Sperr-Abstimmung",
        "media" => "Medium",
        "events" => "Termin",
        "attendees" => "Teilnehmer",
        "settings" => "Einstellungen",
        "forums" => "Forum",
        "groups" => "Gruppe",
        "badges" => "Medaille",
        "badge_groups" => "Medaillen-Gruppe",
        "badges_users" => "Medaillen-Vergabe",
        "search_sections" => "Suchbereich",
        "redirections" => "Weiterleitung",
        "advent_calendar_days" => "Adventskalender-Tag",
        other => other,
    }
}

pub fn act_label(relation: &str, act: &str) -> String {
    let label = match (relation, act) {
        ("users", "create") => "Benutzer erstellt",
        ("users", "update") => "Benutzer geändert",
        ("users", "destroy") => "Benutzer gelöscht",
        ("users", "autodestroy") => "Benutzer automatisch gelöscht",
        ("users", "confirm") => "Benutzer bestätigt",
        ("users", "reset_password") => "Passwort zurückgesetzt",
        ("users", "badge-gained") => "Benutzer hat Badge erhalten",
        ("scores", "accepted-score") => "Akzeptieren-Punkte vergeben",
        ("scores" | "messages", "accepted-no-unscore") => "Akzeptieren-Punkte zurückgenommen",
        ("tags", "create") => "Tag erstellt",
        ("tags", "update") => "Tag geändert",
        ("tags", "destroy") => "Tag gelöscht",
        ("tags", "merge") => "Tags zusammengeführt",
        ("tag_synonyms", "create") => "Tag-Synonym erstellt",
        ("tag_synonyms", "update") => "Tag-Synonym geändert",
        ("tag_synonyms", "destroy") => "Tag-Synonym gelöscht",
        ("close_votes", "create") => "Sperr-/Entsperr-Abstimmung erstellt",
        ("close_votes", "finished") => "Sperr-/Entsperr-Abstimmung beendet",
        ("close_votes_voters", "vote") => "für Sperr-/Entsperr-Abstimmung gestimmt",
        ("close_votes_voters", "unvote") => "Stimme für Sperr-/Entsperr-Abstimmung zurückgenommen",
        ("media", "create") => "Medium erstellt",
        ("media", "destroy") => "Medium gelöscht",
        ("cites", "create") => "Zitat erstellt",
        ("cites", "update") => "Zitat geändert",
        ("cites", "destroy") => "Zitat gelöscht",
        ("cites", "archive") => "Zitat archiviert",
        ("cites", "archive-del") => "Zitat wegen Archivierung gelöscht",
        ("events", "create") => "Termin erstellt",
        ("events", "update") => "Termin geändert",
        ("events", "destroy") => "Termin gelöscht",
        ("attendees", "create") => "Teilnehmer erstellt",
        ("attendees", "update") => "Teilnehmer geändert",
        ("attendees", "destroy") => "Teilnehmer gelöscht",
        ("settings", "create") => "Einstellungen erstellt",
        ("settings", "update") => "Einstellungen geändert",
        ("settings", "destroy") => "Einstellungen gelöscht",
        ("forums", "create") => "Forum erstellt",
        ("forums", "update") => "Forum geändert",
        ("forums", "destroy") => "Forum gelöscht",
        ("groups", "create") => "Gruppe erstellt",
        ("groups", "update") => "Gruppe geändert",
        ("groups", "destroy") => "Gruppe gelöscht",
        ("badges", "create") => "Medaille erstellt",
        ("badges", "update") => "Medaille geändert",
        ("badges", "destroy") => "Medaille gelöscht",
        ("badge_groups", "create") => "Medaillen-Gruppe erstellt",
        ("badge_groups", "update") => "Medaillen-Gruppe geändert",
        ("badge_groups", "destroy") => "Medaillen-Gruppe gelöscht",
        ("badges", "yearlings-recalculated") => "Jahres-Medaillen neu berechnet",
        ("badges_users", "badge-gained") => "Medaille gewonnen",
        ("badges_users", "badge-removed") => "Medaille entfernt",
        ("badges_users", "badge-activated") => "Medaille aktiviert",
        ("badges_users", "badge-deactivated") => "Medaille deaktiviert",
        ("redirections", "create") => "Weiterleitung erstellt",
        ("redirections", "update") => "Weiterleitung geändert",
        ("redirections", "destroy") => "Weiterleitung gelöscht",
        ("advent_calendar_days", "create") => "Adventskalender-Tag erstellt",
        ("advent_calendar_days", "update") => "Adventskalender-Tag geändert",
        ("advent_calendar_days", "destroy") => "Adventskalender-Tag gelöscht",
        ("search_sections", "create") => "Suchbereich erstellt",
        ("search_sections", "update") => "Suchbereich geändert",
        ("search_sections", "destroy") => "Suchbereich gelöscht",
        ("threads", "create") => "Thread erstellt",
        ("threads", "destroy") => "Thread endgültig gelöscht",
        ("threads", "archive") => "Thread archiviert",
        ("threads", "move") => "Thread verschoben",
        ("threads", "split") => "Thread wurde geteilt",
        ("threads", "sticky") => "Thread ist angepinnt",
        ("threads", "unsticky") => "Thread nicht länger angepinnt",
        ("threads", "no-archive-yes") => "Thread wird nicht archiviert",
        ("threads", "no-archive-no") => "Thread wird archiviert",
        ("messages", "create") => "Beitrag erstellt",
        ("messages", "update") => "Beitrag geändert",
        ("messages", "retag") => "Tags neu vergeben",
        ("messages", "delete" | "destroy") => "Beitrag gelöscht",
        ("messages", "restore") => "Beitrag wiederhergestellt",
        ("messages", "move") => "Beitrag verschoben",
        ("messages", "unflagged") => "Beitrag nicht länger gemeldet",
        ("messages", "del_versions") => "alte Versionen des Beitrags gelöscht",
        ("messages", "accepted-yes") => "Beitrag akzeptiert",
        ("messages", "accepted-no") => "Beitrag nicht länger akzeptiert",
        ("messages", "flagged-off-topic") => "Beitrag gemeldet: Off-Topic",
        ("messages", "flagged-not-constructive") => "Beitrag gemeldet: unkonstruktiv oder provokativ",
        ("messages", "flagged-duplicate") => "Beitrag gemeldet: Doppelposting",
        ("messages", "flagged-spam") => "Beitrag gemeldet: Spam",
        ("messages", "flagged-custom") => "Beitrag gemeldet: sonstiger Grund",
        ("messages", "no-answer-admin-yes") => "Beitrag geschlossen (Admin)",
        ("messages", "no-answer-admin-no") => "Beitrag nicht länger geschlossen (Admin)",
        ("messages", "no-answer") => "Beitrag geschlossen",
        ("messages", "no-answer-no") => "Beitrag nicht länger geschlossen",
        ("messages", "flag-no-answer") => "„antworten verboten“-Markierung gesetzt",
        ("messages", "unflag-no-answer") => "„antworten verboten“-Markierung entfernt",
        ("message_versions", "destroy") => "Version des Beitrags gelöscht",
        ("moderation_queue", "update") => "Moderations-Eintrag geklärt",
        ("moderation_queue", "reopen") => "Moderations-Eintrag wieder geöffnet",
        _ => return format!("{relation}: {act}"),
    };

    label.to_owned()
}

const USER_COLUMNS: [(AdminColumn, &str, bool); 8] = [
    (AdminColumn::Username, "Benutzername", false),
    (AdminColumn::Email, "E-Mail-Adresse", false),
    (AdminColumn::Score, "Punkte", true),
    (AdminColumn::Activity, "Aktivität (30 Tage)", true),
    (AdminColumn::CreatedAt, "Registriert", false),
    (AdminColumn::ConfirmedAt, "Bestätigt", false),
    (AdminColumn::Active, "Aktiv", false),
    (AdminColumn::LastVisit, "Letzter Besuch", false),
];

fn sort_header(
    ctx: &Ctx,
    base_url: &str,
    term: Option<&str>,
    column: (&'static str, &'static str, bool),
    active: bool,
    descending: bool,
) -> SortHeader {
    let (key, label, numeric) = column;
    let next = if active && !descending { "desc" } else { "asc" };
    let url = paths::with_params(base_url, &ctx.url_flags, &[("s", term), ("sort", Some(key)), ("dir", Some(next))]);

    let (aria_sort, state) = match (active, descending) {
        (false, _) => (None, None),
        (true, false) => (Some("ascending"), Some("aufsteigend sortiert")),
        (true, true) => (Some("descending"), Some("absteigend sortiert")),
    };

    SortHeader {
        label,
        url,
        numeric,
        aria_sort,
        state,
    }
}

pub fn user_sort_headers(ctx: &Ctx, term: &str, current: AdminColumn, descending: bool) -> Vec<SortHeader> {
    let base_url = domain_paths::admin_users_url(&ctx.config);
    let term = if term.is_empty() { None } else { Some(term) };

    USER_COLUMNS
        .iter()
        .map(|&(column, label, numeric)| {
            sort_header(ctx, &base_url, term, (column.as_str(), label, numeric), column == current, descending)
        })
        .collect()
}

pub const REDIRECTION_COLUMNS: [(AdminRedirectionColumn, &str, bool); 3] = [
    (AdminRedirectionColumn::Path, "Pfad", false),
    (AdminRedirectionColumn::Destination, "Ziel", false),
    (AdminRedirectionColumn::HttpStatus, "Status", true),
];

pub fn redirection_sort_headers(
    ctx: &Ctx,
    term: &str,
    current: AdminRedirectionColumn,
    descending: bool,
) -> Vec<SortHeader> {
    let base_url = domain_paths::admin_redirections_url(&ctx.config);
    let term = if term.is_empty() { None } else { Some(term) };

    REDIRECTION_COLUMNS
        .iter()
        .map(|&(column, label, numeric)| {
            sort_header(ctx, &base_url, term, (column.as_str(), label, numeric), column == current, descending)
        })
        .collect()
}

pub const EVENT_COLUMNS: [(AdminEventColumn, &str, bool); 5] = [
    (AdminEventColumn::Name, "Name", false),
    (AdminEventColumn::Location, "Ort", false),
    (AdminEventColumn::StartDate, "Start-Datum", false),
    (AdminEventColumn::EndDate, "End-Datum", false),
    (AdminEventColumn::Visible, "Sichtbar", false),
];

pub fn event_sort_headers(ctx: &Ctx, term: &str, current: AdminEventColumn, descending: bool) -> Vec<SortHeader> {
    let base_url = domain_paths::admin_events_url(&ctx.config);
    let term = if term.is_empty() { None } else { Some(term) };

    EVENT_COLUMNS
        .iter()
        .map(|&(column, label, numeric)| {
            sort_header(ctx, &base_url, term, (column.as_str(), label, numeric), column == current, descending)
        })
        .collect()
}

#[derive(Debug)]
pub struct AdminEventRow {
    pub name: String,
    pub url: String,
    pub edit_url: String,
    pub delete_url: String,
    pub location: Option<String>,
    pub start: TimeLabel,
    pub end: TimeLabel,
    pub visible: bool,
}

pub fn admin_event_row(ctx: &Ctx, event: Event) -> AdminEventRow {
    let config = &ctx.config;

    AdminEventRow {
        url: domain_paths::event_url(config, event.event_id),
        edit_url: domain_paths::admin_edit_event_url(config, event.event_id),
        delete_url: domain_paths::admin_delete_event_url(config, event.event_id),
        start: date_label(event.start_date.to_jiff()),
        end: date_label(event.end_date.to_jiff()),
        name: event.name,
        location: event.location.filter(|location| !location.trim().is_empty()),
        visible: event.visible,
    }
}

#[derive(Debug)]
pub struct NewProfileRow {
    pub user_id: i64,
    pub username: String,
    pub created_at: DateTime,
    pub url: Option<String>,
    pub contacts: Option<String>,
    pub description: Option<String>,
}

fn contacts(profile: &NewProfile) -> Option<String> {
    let contacts = [&profile.jabber_id, &profile.twitter_handle, &profile.mastodon]
        .into_iter()
        .filter_map(present)
        .collect::<Vec<_>>();

    if contacts.is_empty() {
        return None;
    }

    Some(contacts.join(", "))
}

pub fn new_profile_rows(profiles: Vec<NewProfile>) -> Vec<NewProfileRow> {
    profiles
        .into_iter()
        .map(|profile| NewProfileRow {
            url: present(&profile.url),
            contacts: contacts(&profile),
            description: present(&profile.description).map(|text| excerpt(text, DESCRIPTION_EXCERPT_LENGTH)),
            user_id: profile.user_id,
            username: profile.username,
            created_at: profile.created_at,
        })
        .collect()
}
