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

use cf_core::config::Config;
use jiff::tz::TimeZone;
use percent_encoding::{AsciiSet, CONTROLS, NON_ALPHANUMERIC, utf8_percent_encode};

use crate::accounts::HasAvatar;
use crate::forums::Forum;
use crate::messages::Message;
use crate::tags::Tag;
use crate::tags::synonyms::Synonym;
use crate::threads::Thread;

mod assets;

#[cfg(test)]
mod tests;

pub use assets::{asset_version, load_asset_versions};

fn root_url_internal(config: &Config, capacity: usize) -> String {
    let url = config.base_url.as_str();
    let mut result = String::with_capacity(url.len() + 1 + capacity);

    result.push_str(url);

    if !url.ends_with('/') {
        result.push('/');
    }

    result
}

pub fn root_url(config: &Config) -> String {
    root_url_internal(config, 0)
}

pub fn help_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 4);
    url.push_str("help");

    url
}

pub fn search_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 6);
    url.push_str("search");

    url
}

pub fn admin_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 5);
    url.push_str("admin");

    url
}

pub fn login_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 5);
    url.push_str("login");

    url
}

pub fn logout_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 6);
    url.push_str("logout");

    url
}

pub fn reset_password_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 15);
    url.push_str("passwords/reset");

    url
}

pub fn confirm_password_reset_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 15);
    url.push_str("passwords/confirm");

    url
}

pub fn password_reset_mail_url(config: &Config, token: &str) -> String {
    let mut url = root_url_internal(config, 24);
    url.push_str("passwords/confirm?token=");
    url.extend(utf8_percent_encode(token, NON_ALPHANUMERIC));

    url
}

pub fn change_password_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 16);
    url.push_str("passwords/change");

    url
}

pub fn new_registration_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 12);
    url.push_str("register/new");

    url
}

pub fn registration_successful_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 16);
    url.push_str("register/success");

    url
}

pub fn confirm_registration_url(config: &Config, token: &str) -> String {
    let mut url = root_url_internal(config, 23 + token.len());
    url.push_str("register/confirm?token=");
    url.extend(utf8_percent_encode(token, NON_ALPHANUMERIC));

    url
}

pub fn confirm_registration_url_wo_token(config: &Config) -> String {
    let mut url = root_url_internal(config, 16);
    url.push_str("register/confirm");

    url
}

pub fn resend_confirmation_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 15);
    url.push_str("register/resend");

    url
}

pub fn asset_url(config: &Config, file: impl AsRef<str>) -> String {
    let file = file.as_ref().trim_start_matches('/');
    let (path, fragment) = match file.split_once('#') {
        Some((path, fragment)) => (path, Some(fragment)),
        None => (file, None),
    };

    let version = asset_version(config, path);
    let mut url = root_url_internal(config, 10 + file.len() + version.as_ref().map_or(0, String::len));

    url.push_str("assets/");
    url.push_str(path);

    if let Some(version) = version {
        url.push_str("?v=");
        url.push_str(&version);
    }

    if let Some(fragment) = fragment {
        url.push('#');
        url.push_str(fragment);
    }

    url
}

pub fn forum_url(config: &Config, forum: Option<&Forum>) -> String {
    let slug = forum.map(|f| f.slug.as_str()).unwrap_or("all");
    let mut url = root_url_internal(config, slug.len());
    url.push_str(slug);

    url
}

pub fn forum_unread_url(config: &Config, forum: Option<&Forum>) -> String {
    let mut url = forum_url(config, forum);
    url.push_str("?unread=yes");

    url
}

pub fn unanswered_url(config: &Config, forum: Option<&Forum>) -> String {
    let mut url = forum_url(config, forum);
    url.push_str("/unanswered");

    url
}

pub fn thread_entry_url(config: &Config, forum: Option<&Forum>, thread_id: impl std::fmt::Display) -> String {
    format!("{}/threads/{thread_id}/entry", forum_url(config, forum))
}

pub fn atom_url(config: &Config, forum: Option<&Forum>) -> String {
    let mut url = forum_url(config, forum);
    url.push_str("/feeds/atom");

    url
}

pub fn rss_url(config: &Config, forum: Option<&Forum>) -> String {
    let mut url = forum_url(config, forum);
    url.push_str("/feeds/rss");

    url
}

pub fn thread_atom_url(config: &Config, forum: Option<&Forum>, thread: &Thread) -> String {
    format!("{}/{}", atom_url(config, forum), thread.thread_id)
}

pub fn thread_rss_url(config: &Config, forum: Option<&Forum>, thread: &Thread) -> String {
    format!("{}/{}", rss_url(config, forum), thread.thread_id)
}

pub fn forum_stats_url(config: &Config, forum: Option<&Forum>) -> String {
    let mut url = forum_url(config, forum);
    url.push_str("/stats");

    url
}

pub fn mark_all_read_url(config: &Config, forum: Option<&Forum>) -> String {
    let mut url = forum_url(config, forum);
    url.push_str("/mark-all-read");

    url
}

pub const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];

pub fn parse_year(value: &str) -> Option<i16> {
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }

    value.parse().ok()
}

pub fn parse_month(value: &str) -> Option<u8> {
    let index = MONTHS.iter().position(|m| *m == value)?;
    u8::try_from(index + 1).ok()
}

pub fn archive_url(config: &Config, forum: Option<&Forum>) -> String {
    let mut url = forum_url(config, forum);
    url.push_str("/archive");

    url
}

pub fn archive_year_url(config: &Config, forum: Option<&Forum>, year: i16) -> String {
    let mut url = forum_url(config, forum);
    url.push_str(&format!("/{year}"));

    url
}

pub fn archive_month_url(config: &Config, forum: Option<&Forum>, year: i16, month: u8) -> String {
    let mut url = archive_year_url(config, forum, year);

    match usize::from(month).checked_sub(1).and_then(|idx| MONTHS.get(idx)) {
        Some(name) => url.push_str(&format!("/{name}")),
        None => url.push_str(&format!("/{month}")),
    }

    url
}

pub fn thread_url(config: &Config, forum: Option<&Forum>, thread: &Thread) -> String {
    let mut url = forum_url(config, forum);
    url.push_str(&thread.slug);

    url
}

pub fn thread_action_url(config: &Config, forum: Option<&Forum>, thread: &Thread, action: &str) -> String {
    let mut url = thread_url(config, forum, thread);
    url.push('/');
    url.push_str(action);

    url
}

pub fn message_action_url(
    config: &Config,
    forum: Option<&Forum>,
    thread: &Thread,
    message_id: i64,
    action: &str,
) -> String {
    let mut url = thread_url(config, forum, thread);
    url.push_str(&format!("/{message_id}/{action}"));

    url
}

pub fn message_url(config: &Config, forum: Option<&Forum>, thread: &Thread, message_id: i64) -> String {
    message_url_for_slug(config, forum, &thread.slug, message_id)
}

pub fn message_url_for_slug(config: &Config, forum: Option<&Forum>, thread_slug: &str, message_id: i64) -> String {
    let mut url = forum_url(config, forum);
    url.push_str(thread_slug);
    url.push_str(&format!("/{message_id}#m{message_id}"));

    url
}

pub fn message_link(config: &Config, forum: Option<&Forum>, thread: &Thread, message: &Message) -> String {
    let blog_url = forum.and_then(|forum| match message.parent_id {
        None => blog_article_url(config, forum, thread),
        Some(_) => blog_comment_url(config, forum, thread, message.message_id),
    });

    blog_url.unwrap_or_else(|| message_url(config, forum, thread, message.message_id))
}

pub fn thumbnail_url(config: &Config, message: &Message) -> Option<String> {
    let file = message.thumbnail.as_deref().filter(|file| !file.is_empty())?;
    let file = utf8_percent_encode(file, PATH_SEGMENT);

    let mut url = root_url_internal(config, 0);
    url.push_str(&format!("uploads/thumbnails/{}/{file}", message.message_id));

    Some(url)
}

pub fn blog_url(config: &Config, forum: &Forum) -> Option<String> {
    let host = forum.host.as_deref()?;
    let mut url = config.origin_for_host(host);
    url.push('/');

    Some(url)
}

fn blog_path_url(config: &Config, forum: &Forum, path: &str) -> Option<String> {
    let mut url = blog_url(config, forum)?;
    url.push_str(path.trim_start_matches('/'));

    Some(url)
}

pub fn blog_article_url(config: &Config, forum: &Forum, thread: &Thread) -> Option<String> {
    blog_path_url(config, forum, &thread.slug)
}

pub fn blog_new_article_url(config: &Config, forum: &Forum) -> Option<String> {
    blog_path_url(config, forum, "new")
}

pub fn blog_edit_article_url(config: &Config, forum: &Forum, thread: &Thread) -> Option<String> {
    blog_path_url(config, forum, &format!("{}/edit", thread.slug))
}

pub fn blog_comment_url(config: &Config, forum: &Forum, thread: &Thread, message_id: i64) -> Option<String> {
    let mut url = blog_article_url(config, forum, thread)?;
    url.push_str(&format!("#m{message_id}"));

    Some(url)
}

pub fn blog_message_action_url(
    config: &Config,
    forum: &Forum,
    thread: &Thread,
    message_id: i64,
    action: &str,
) -> Option<String> {
    blog_path_url(config, forum, &format!("{}/{message_id}/{action}", thread.slug))
}

pub fn blog_archive_url(config: &Config, forum: &Forum) -> Option<String> {
    blog_path_url(config, forum, "archive")
}

pub fn blog_archive_month_url(config: &Config, forum: &Forum, year: i16, month: u8) -> Option<String> {
    let month = match usize::from(month).checked_sub(1).and_then(|idx| MONTHS.get(idx)) {
        Some(name) => (*name).to_owned(),
        None => month.to_string(),
    };

    blog_path_url(config, forum, &format!("{year}/{month}"))
}

pub fn blog_tags_url(config: &Config, forum: &Forum) -> Option<String> {
    blog_path_url(config, forum, "tags")
}

pub fn blog_tag_url(config: &Config, forum: &Forum, slug: &str) -> Option<String> {
    blog_path_url(config, forum, &format!("tags/{slug}"))
}

pub fn blog_atom_url(config: &Config, forum: &Forum) -> Option<String> {
    blog_path_url(config, forum, "feed/atom")
}

pub fn blog_rss_url(config: &Config, forum: &Forum) -> Option<String> {
    blog_path_url(config, forum, "feed/rss")
}

const PATH_SEGMENT: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'%')
    .add(b'/')
    .add(b'<')
    .add(b'>')
    .add(b'?')
    .add(b'`')
    .add(b'{')
    .add(b'}');

pub fn avatar_url(config: &Config, user: Option<&impl HasAvatar>) -> Option<String> {
    avatar_style_url(config, user, "thumb")
}

pub fn medium_avatar_url(config: &Config, user: Option<&impl HasAvatar>) -> Option<String> {
    avatar_style_url(config, user, "medium")
}

fn avatar_style_url(config: &Config, user: Option<&impl HasAvatar>, style: &str) -> Option<String> {
    let user = user?;
    let user_id = user.user_id();

    let Some(file_name) = user.avatar_file_name() else {
        return Some(asset_url(config, format!("images/default_avatar/{style}/missing.png")));
    };

    let mut url = root_url_internal(config, 0);
    url.push_str(&format!(
        "uploads/users/avatars/{}/{style}/{}",
        id_partition(user_id),
        utf8_percent_encode(file_name, PATH_SEGMENT)
    ));

    if let Some(updated_at) = user.avatar_updated_at() {
        let updated_at = TimeZone::UTC.to_timestamp(updated_at.to_jiff()).ok()?;
        url.push_str(&format!("?{}", updated_at.as_second()));
    }

    Some(url)
}

pub(crate) fn id_partition(id: i64) -> String {
    let padded = format!("{id:09}");
    format!("{}/{}/{}", &padded[0..3], &padded[3..6], &padded[6..])
}

pub fn notifications_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 13);
    url.push_str("notifications");

    url
}

pub fn notifications_batch_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 19);
    url.push_str("notifications/batch");

    url
}

pub fn notification_url(config: &Config, notification_id: i64) -> String {
    let notification_id = notification_id.to_string();

    let mut url = root_url_internal(config, 14 + notification_id.len());
    url.push_str("notifications/");
    url.push_str(notification_id.as_str());

    url
}

pub fn notification_action_url(config: &Config, notification_id: i64, action: &str) -> String {
    let mut url = notification_url(config, notification_id);
    url.push('/');
    url.push_str(action);

    url
}

pub fn push_subscriptions_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 18);
    url.push_str("push/subscriptions");

    url
}

pub fn push_unsubscribe_url(config: &Config) -> String {
    let mut url = push_subscriptions_url(config);
    url.push_str("/unsubscribe");

    url
}

pub fn push_reactivate_url(config: &Config) -> String {
    let mut url = push_subscriptions_url(config);
    url.push_str("/reactivate");

    url
}

pub fn delete_push_subscription_url(config: &Config, push_subscription_id: i64) -> String {
    let mut url = push_subscriptions_url(config);
    url.push('/');
    url.push_str(&push_subscription_id.to_string());
    url.push_str("/delete");

    url
}

pub fn mails_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 5);
    url.push_str("mails");

    url
}

pub fn new_mail_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 9);
    url.push_str("mails/new");

    url
}

pub fn mail_thread_url(config: &Config, thread_id: i64) -> String {
    let thread_id = thread_id.to_string();

    let mut url = root_url_internal(config, 6 + thread_id.len());
    url.push_str("mails/");
    url.push_str(thread_id.as_str());

    url
}

pub fn mail_url(config: &Config, thread_id: i64, priv_message_id: i64) -> String {
    format!("{}#pm{priv_message_id}", mail_thread_url(config, thread_id))
}

pub fn mail_thread_action_url(config: &Config, thread_id: i64, action: &str) -> String {
    let mut url = mail_thread_url(config, thread_id);
    url.push('/');
    url.push_str(action);

    url
}

pub fn mail_action_url(config: &Config, thread_id: i64, priv_message_id: i64, action: &str) -> String {
    format!("{}/{priv_message_id}/{action}", mail_thread_url(config, thread_id))
}

pub fn interesting_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 11);
    url.push_str("interesting");

    url
}

pub fn subscriptions_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 13);
    url.push_str("subscriptions");

    url
}

pub fn invisible_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 9);
    url.push_str("invisible");

    url
}

pub fn watched_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 7);
    url.push_str("watched");

    url
}

pub fn view_options_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 12);
    url.push_str("view-options");

    url
}

pub fn users_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 5);
    url.push_str("users");

    url
}

pub fn user_url(config: &Config, user_id: i64) -> String {
    let user_id = user_id.to_string();

    let mut url = root_url_internal(config, 6 + user_id.len());
    url.push_str("users/");
    url.push_str(user_id.as_str());

    url
}

pub fn edit_user_url(config: &Config, user_id: i64) -> String {
    let user_id = user_id.to_string();

    let mut url = root_url_internal(config, 11 + user_id.len());
    url.push_str("users/");
    url.push_str(user_id.as_str());
    url.push_str("/edit");

    url
}

pub fn user_avatar_url(config: &Config, user_id: i64) -> String {
    user_sub_url(config, user_id, "avatar")
}

pub fn delete_user_avatar_url(config: &Config, user_id: i64) -> String {
    user_sub_url(config, user_id, "avatar/delete")
}

pub fn discard_email_change_url(config: &Config, user_id: i64) -> String {
    user_sub_url(config, user_id, "email-change/discard")
}

pub fn confirm_email_url(config: &Config, token: &str) -> String {
    let mut url = root_url_internal(config, 26 + token.len());
    url.push_str("users/confirm-email?token=");
    url.extend(utf8_percent_encode(token, NON_ALPHANUMERIC));

    url
}

pub fn confirm_email_url_wo_token(config: &Config) -> String {
    let mut url = root_url_internal(config, 19);
    url.push_str("users/confirm-email");

    url
}

pub fn deletion_started_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 22);
    url.push_str("users/deletion-started");

    url
}

pub fn user_messages_url(config: &Config, user_id: i64) -> String {
    user_sub_url(config, user_id, "messages")
}

pub fn user_scores_url(config: &Config, user_id: i64) -> String {
    user_sub_url(config, user_id, "scores")
}

pub fn user_votes_url(config: &Config, user_id: i64) -> String {
    user_sub_url(config, user_id, "votes")
}

pub fn delete_user_url(config: &Config, user_id: i64) -> String {
    user_sub_url(config, user_id, "delete")
}

pub fn user_export_url(config: &Config, user_id: i64) -> String {
    user_sub_url(config, user_id, "export")
}

pub fn user_export_download_url(config: &Config, user_id: i64) -> String {
    user_sub_url(config, user_id, "export/download")
}

fn user_sub_url(config: &Config, user_id: i64, action: &str) -> String {
    let mut url = user_url(config, user_id);
    url.push('/');
    url.push_str(action);

    url
}

pub fn badges_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 6);
    url.push_str("badges");

    url
}

pub fn badge_url(config: &Config, badge_slug: &str) -> String {
    let mut url = root_url_internal(config, 7 + badge_slug.len());
    url.push_str("badges/");
    url.push_str(badge_slug);

    url
}

pub fn advent_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 6);
    url.push_str("advent");

    url
}

pub fn advent_year_url(config: &Config, year: i16) -> String {
    let year = year.to_string();
    let mut url = root_url_internal(config, 7 + year.len());
    url.push_str("advent/");
    url.push_str(&year);

    url
}

pub fn review_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 6);
    url.push_str("review");

    url
}

pub fn review_year_url(config: &Config, year: i16) -> String {
    let year = year.to_string();
    let mut url = root_url_internal(config, 7 + year.len());
    url.push_str("review/");
    url.push_str(&year);

    url
}

pub fn review_share_url(config: &Config, year: i16) -> String {
    let mut url = review_year_url(config, year);
    url.push_str("/share");

    url
}

pub fn user_review_url(config: &Config, user_id: i64, year: i16) -> String {
    user_sub_url(config, user_id, &format!("review/{year}"))
}

pub fn user_review_share_url(config: &Config, user_id: i64, year: i16) -> String {
    user_sub_url(config, user_id, &format!("review/{year}/share"))
}

pub fn cites_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 5);
    url.push_str("cites");

    url
}

pub fn cites_voting_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 12);
    url.push_str("cites/voting");

    url
}

pub fn new_cite_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 9);
    url.push_str("cites/new");

    url
}

pub fn edit_cite_url(config: &Config, cite_id: i64) -> String {
    let mut url = cite_url(config, cite_id);
    url.push_str("/edit");

    url
}

pub fn delete_cite_url(config: &Config, cite_id: i64) -> String {
    let mut url = cite_url(config, cite_id);
    url.push_str("/delete");

    url
}

pub fn cite_vote_url(config: &Config, cite_id: i64) -> String {
    let mut url = cite_url(config, cite_id);
    url.push_str("/vote");

    url
}

pub fn cite_url(config: &Config, cite_id: i64) -> String {
    let cite_id = cite_id.to_string();

    let mut url = root_url_internal(config, 6 + cite_id.len());
    url.push_str("cites/");
    url.push_str(cite_id.as_str());

    url
}

pub fn moderation_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 10);
    url.push_str("moderation");

    url
}

pub fn moderation_open_url(config: &Config) -> String {
    let mut url = moderation_url(config);
    url.push_str("/open");

    url
}

pub fn moderation_entry_url(config: &Config, entry_id: i64) -> String {
    let entry_id = entry_id.to_string();

    let mut url = root_url_internal(config, 11 + entry_id.len());
    url.push_str("moderation/");
    url.push_str(entry_id.as_str());

    url
}

pub fn events_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 6);
    url.push_str("events");

    url
}

pub fn event_url(config: &Config, event_id: i64) -> String {
    let event_id = event_id.to_string();

    let mut url = root_url_internal(config, 7 + event_id.len());
    url.push_str("events/");
    url.push_str(event_id.as_str());

    url
}

pub fn attendees_url(config: &Config, event_id: i64) -> String {
    let mut url = event_url(config, event_id);
    url.push_str("/attendees");

    url
}

pub fn new_attendee_url(config: &Config, event_id: i64) -> String {
    let mut url = attendees_url(config, event_id);
    url.push_str("/new");

    url
}

pub fn attendee_url(config: &Config, event_id: i64, attendee_id: i64) -> String {
    let mut url = attendees_url(config, event_id);
    url.push('/');
    url.push_str(attendee_id.to_string().as_str());

    url
}

pub fn edit_attendee_url(config: &Config, event_id: i64, attendee_id: i64) -> String {
    let mut url = attendee_url(config, event_id, attendee_id);
    url.push_str("/edit");

    url
}

pub fn delete_attendee_url(config: &Config, event_id: i64, attendee_id: i64) -> String {
    let mut url = attendee_url(config, event_id, attendee_id);
    url.push_str("/delete");

    url
}

pub fn new_thread_url(config: &Config, forum: Option<&Forum>) -> String {
    let slug = forum.map(|f| f.slug.as_str()).unwrap_or("all");
    let mut url = root_url_internal(config, 4 + slug.len());
    url.push_str(slug);
    url.push_str("/new");

    url
}

pub fn image_url(config: &Config, filename: &str) -> String {
    let mut url = root_url_internal(config, 7 + filename.len());
    url.push_str("images/");
    url.push_str(filename);

    url
}

pub fn tags_path(config: &Config) -> String {
    let mut url = root_url_internal(config, 4);
    url.push_str("tags");

    url
}

pub fn show_tag_path(config: &Config, tag: &Tag) -> String {
    tag_slug_path(config, &tag.slug)
}

pub fn tag_slug_path(config: &Config, slug: &str) -> String {
    let mut url = root_url_internal(config, 5 + slug.len());
    url.push_str("tags/");
    url.push_str(slug);

    url
}

pub fn new_tag_path(config: &Config) -> String {
    let mut url = root_url_internal(config, 8);
    url.push_str("tags/new");

    url
}

pub fn edit_tag_path(config: &Config, tag: &Tag) -> String {
    tag_action_path(config, tag, "/edit")
}

pub fn merge_tag_path(config: &Config, tag: &Tag) -> String {
    tag_action_path(config, tag, "/merge")
}

pub fn delete_tag_path(config: &Config, tag: &Tag) -> String {
    tag_action_path(config, tag, "/delete")
}

pub fn tag_feed_path(config: &Config, tag: &Tag) -> String {
    tag_action_path(config, tag, "/feed.atom")
}

pub fn new_synonym_path(config: &Config, tag: &Tag) -> String {
    tag_action_path(config, tag, "/synonyms/new")
}

pub fn edit_synonym_path(config: &Config, tag: &Tag, synonym: &Synonym) -> String {
    tag_action_path(config, tag, &format!("/synonyms/{}/edit", synonym.tag_synonym_id))
}

pub fn delete_synonym_path(config: &Config, tag: &Tag, synonym: &Synonym) -> String {
    tag_action_path(config, tag, &format!("/synonyms/{}/delete", synonym.tag_synonym_id))
}

fn tag_action_path(config: &Config, tag: &Tag, action: &str) -> String {
    let mut url = root_url_internal(config, 5 + tag.slug.len() + action.len());
    url.push_str("tags/");
    url.push_str(&tag.slug);
    url.push_str(action);

    url
}

fn admin_section_url(config: &Config, section: &str) -> String {
    let mut url = root_url_internal(config, 6 + section.len());
    url.push_str("admin/");
    url.push_str(section);

    url
}

fn admin_edit_url(config: &Config, section: &str, id: i64) -> String {
    format!("{}/{id}/edit", admin_section_url(config, section))
}

pub fn admin_edit_forum_url(config: &Config, forum_id: i64) -> String {
    admin_edit_url(config, "forums", forum_id)
}

pub fn admin_new_forum_url(config: &Config) -> String {
    format!("{}/new", admin_section_url(config, "forums"))
}

pub fn admin_delete_forum_url(config: &Config, forum_id: i64) -> String {
    format!("{}/{forum_id}/delete", admin_section_url(config, "forums"))
}

pub fn admin_forum_settings_url(config: &Config, forum_id: i64) -> String {
    format!("{}/{forum_id}/settings", admin_section_url(config, "forums"))
}

pub fn admin_edit_group_url(config: &Config, group_id: i64) -> String {
    admin_edit_url(config, "groups", group_id)
}

pub fn admin_new_group_url(config: &Config) -> String {
    format!("{}/new", admin_section_url(config, "groups"))
}

pub fn admin_delete_group_url(config: &Config, group_id: i64) -> String {
    format!("{}/{group_id}/delete", admin_section_url(config, "groups"))
}

pub fn admin_edit_badge_url(config: &Config, badge_id: i64) -> String {
    admin_edit_url(config, "badges", badge_id)
}

pub fn admin_new_badge_url(config: &Config) -> String {
    format!("{}/new", admin_section_url(config, "badges"))
}

pub fn admin_delete_badge_url(config: &Config, badge_id: i64) -> String {
    format!("{}/{badge_id}/delete", admin_section_url(config, "badges"))
}

pub fn admin_edit_badge_group_url(config: &Config, badge_group_id: i64) -> String {
    admin_edit_url(config, "badge-groups", badge_group_id)
}

pub fn admin_new_badge_group_url(config: &Config) -> String {
    format!("{}/new", admin_section_url(config, "badge-groups"))
}

pub fn admin_delete_badge_group_url(config: &Config, badge_group_id: i64) -> String {
    format!("{}/{badge_group_id}/delete", admin_section_url(config, "badge-groups"))
}

pub fn admin_edit_search_section_url(config: &Config, section_id: i64) -> String {
    admin_edit_url(config, "search-sections", section_id)
}

pub fn admin_new_search_section_url(config: &Config) -> String {
    format!("{}/new", admin_section_url(config, "search-sections"))
}

pub fn admin_delete_search_section_url(config: &Config, section_id: i64) -> String {
    format!("{}/{section_id}/delete", admin_section_url(config, "search-sections"))
}

pub fn admin_edit_redirection_url(config: &Config, redirection_id: i64) -> String {
    admin_edit_url(config, "redirections", redirection_id)
}

pub fn admin_new_redirection_url(config: &Config) -> String {
    format!("{}/new", admin_section_url(config, "redirections"))
}

pub fn admin_delete_redirection_url(config: &Config, redirection_id: i64) -> String {
    format!("{}/{redirection_id}/delete", admin_section_url(config, "redirections"))
}

pub fn admin_new_event_url(config: &Config) -> String {
    format!("{}/new", admin_section_url(config, "events"))
}

pub fn admin_edit_event_url(config: &Config, event_id: i64) -> String {
    admin_edit_url(config, "events", event_id)
}

pub fn admin_delete_event_url(config: &Config, event_id: i64) -> String {
    format!("{}/{event_id}/delete", admin_section_url(config, "events"))
}

pub fn admin_edit_advent_day_url(config: &Config, year: &str, day_id: i64) -> String {
    format!("{}/{year}/{day_id}/edit", admin_section_url(config, "advent-calendars"))
}

pub fn admin_delete_advent_day_url(config: &Config, year: i16, day_id: i64) -> String {
    format!("{}/{year}/{day_id}/delete", admin_section_url(config, "advent-calendars"))
}

pub fn admin_advent_year_url(config: &Config, year: i16) -> String {
    format!("{}/{year}", admin_section_url(config, "advent-calendars"))
}

pub fn admin_new_advent_day_url(config: &Config, date: Option<jiff::civil::Date>) -> String {
    let url = format!("{}/new", admin_section_url(config, "advent-calendars"));

    match date {
        Some(date) => format!("{url}?date={date}"),
        None => url,
    }
}

pub fn admin_users_url(config: &Config) -> String {
    admin_section_url(config, "users")
}

pub fn admin_new_user_url(config: &Config) -> String {
    format!("{}/new", admin_section_url(config, "users"))
}

pub fn admin_edit_user_url(config: &Config, user_id: i64) -> String {
    admin_edit_url(config, "users", user_id)
}

pub fn admin_delete_user_url(config: &Config, user_id: i64) -> String {
    format!("{}/{user_id}/delete", admin_section_url(config, "users"))
}

pub fn admin_user_badges_url(config: &Config, user_id: i64) -> String {
    format!("{}/{user_id}/badges", admin_section_url(config, "users"))
}

pub fn admin_user_badge_url(config: &Config, user_id: i64, badge_user_id: i64, action: &str) -> String {
    format!("{}/{badge_user_id}/{action}", admin_user_badges_url(config, user_id))
}

pub fn admin_new_profiles_url(config: &Config) -> String {
    admin_section_url(config, "new-profiles")
}

pub fn admin_settings_url(config: &Config) -> String {
    admin_section_url(config, "settings")
}

pub fn admin_forums_url(config: &Config) -> String {
    admin_section_url(config, "forums")
}

pub fn admin_groups_url(config: &Config) -> String {
    admin_section_url(config, "groups")
}

pub fn admin_badges_url(config: &Config) -> String {
    admin_section_url(config, "badges")
}

pub fn admin_badge_groups_url(config: &Config) -> String {
    admin_section_url(config, "badge-groups")
}

pub fn admin_search_sections_url(config: &Config) -> String {
    admin_section_url(config, "search-sections")
}

pub fn admin_images_url(config: &Config) -> String {
    admin_section_url(config, "images")
}

pub fn admin_image_url(config: &Config, medium_id: i64) -> String {
    format!("{}/{medium_id}", admin_section_url(config, "images"))
}

pub fn admin_delete_image_url(config: &Config, medium_id: i64) -> String {
    format!("{}/{medium_id}/delete", admin_section_url(config, "images"))
}

pub fn admin_audit_url(config: &Config) -> String {
    admin_section_url(config, "audit")
}

pub fn admin_redirections_url(config: &Config) -> String {
    admin_section_url(config, "redirections")
}

pub fn admin_advent_url(config: &Config) -> String {
    admin_section_url(config, "advent-calendars")
}

pub fn admin_events_url(config: &Config) -> String {
    admin_section_url(config, "events")
}

pub fn admin_database_url(config: &Config) -> String {
    admin_section_url(config, "database")
}

pub fn admin_database_tables_url(config: &Config) -> String {
    admin_section_url(config, "database/tables")
}

pub fn admin_database_table_url(config: &Config, name: &str) -> String {
    format!("{}/{}", admin_database_tables_url(config), utf8_percent_encode(name, PATH_SEGMENT))
}

pub fn admin_database_indexes_url(config: &Config) -> String {
    admin_section_url(config, "database/indexes")
}

pub fn admin_database_queries_url(config: &Config) -> String {
    admin_section_url(config, "database/queries")
}

pub fn admin_database_activity_url(config: &Config) -> String {
    admin_section_url(config, "database/activity")
}

pub fn admin_page_cache_url(config: &Config) -> String {
    admin_section_url(config, "page-cache")
}
