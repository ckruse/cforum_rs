use askama::Template;
use cf_core::config::Config;
use cf_domains::admin::AuditEntry;
use cf_domains::paths as domain_paths;

use crate::middlewares::context::Ctx;
use crate::{helpers, paths};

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

        Self { items }
    }
}

fn nav_entries(config: &Config) -> [(&'static str, String); 13] {
    [
        ("Administration", domain_paths::admin_url(config)),
        ("Benutzer", domain_paths::admin_users_url(config)),
        ("Neue Profile", domain_paths::admin_new_profiles_url(config)),
        ("Einstellungen", domain_paths::admin_settings_url(config)),
        ("Foren", domain_paths::admin_forums_url(config)),
        ("Gruppen", domain_paths::admin_groups_url(config)),
        ("Medaillen", domain_paths::admin_badges_url(config)),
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

fn audit_object(ctx: &Ctx, entry: &AuditEntry) -> AuditObject {
    let text = entry
        .subject
        .as_ref()
        .filter(|subject| !subject.is_empty())
        .cloned()
        .unwrap_or_else(|| format!("{} #{}", relation_label(&entry.relation), entry.relid));

    AuditObject {
        text,
        url: object_url(ctx, entry),
        deleted: entry.relation != "moderation_queue" && entry.link_deleted == Some(true),
    }
}

fn object_url(ctx: &Ctx, entry: &AuditEntry) -> Option<String> {
    let thread_slug = entry.link_thread_slug.as_deref()?;

    if entry.relation == "moderation_queue" {
        return Some(domain_paths::moderation_entry_url(&ctx.config, entry.relid));
    }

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
    let present = |value: &Option<String>| value.as_ref().filter(|value| !value.is_empty()).cloned();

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
