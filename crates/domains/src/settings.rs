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
use std::sync::Arc;

use cf_core::CoreError;
use cf_core::validations::FieldErrors;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sqlx::{PgConnection, PgExecutor};

use crate::auditing::{self, Auditable};

mod admin;

pub use admin::{
    ADMIN_KEYS, AdminInput, EMPTY_ALLOWED_KEYS, EmptyMode, GLOBAL_ONLY_KEYS, ParsedOptions, admin_keys,
    parse_admin_options, save_admin_options,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArchiveBy {
    OldestMessage,
    OldestThread,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Autosubscribe {
    Yes,
    #[default]
    No,
    Own,
    Root,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Notify {
    No,
    Yes,
    Email,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuoteByDefault {
    Yes,
    No,
    Button,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "varchar", rename_all = "snake_case")]
pub enum OpenClose {
    Open,
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortOrder {
    Ascending,
    Descending,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SortThreads {
    Ascending,
    Descending,
    NewestFirst,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StandardView {
    NestedView,
    ThreadView,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Options {
    /*
     * user settings: profile
     */
    #[serde(default, with = "cf_core::serde_tools::option_string")]
    pub email: Option<String>,
    #[serde(default, with = "cf_core::serde_tools::option_string")]
    pub url: Option<String>,
    #[serde(default, with = "cf_core::serde_tools::option_yes_no")]
    pub norelnofollow: Option<bool>,
    #[serde(default, with = "cf_core::serde_tools::option_string")]
    pub description: Option<String>,
    #[serde(default, with = "cf_core::serde_tools::option_string")]
    pub jabber_id: Option<String>,
    #[serde(default, with = "cf_core::serde_tools::option_string")]
    pub twitter_handle: Option<String>,
    #[serde(default, with = "cf_core::serde_tools::option_string")]
    pub mastodon: Option<String>,

    /*
     * user settings: writing messages
     */
    #[serde(default, with = "cf_core::serde_tools::option_string")]
    pub greeting: Option<String>,
    #[serde(default, with = "cf_core::serde_tools::option_string")]
    pub farewell: Option<String>,
    #[serde(default, with = "cf_core::serde_tools::option_string")]
    pub signature: Option<String>,
    #[serde(default, with = "cf_core::serde_tools::option_yes_no")]
    pub quote_signature: Option<bool>,
    pub quote_by_default: Option<QuoteByDefault>,
    pub autosubscribe_on_post: Option<Autosubscribe>,

    /*
     * user settings: thread lists
     */
    pub standard_view: Option<StandardView>,
    pub sort_threads: Option<SortThreads>,
    pub sort_messages: Option<SortOrder>,
    #[serde(default, with = "cf_core::serde_tools::option_yes_no")]
    pub use_paging: Option<bool>,
    #[serde(default, with = "cf_core::serde_tools::option_string_number")]
    pub autorefresh: Option<i64>,
    #[serde(default, with = "cf_core::serde_tools::option_yes_no")]
    pub hide_read_threads: Option<bool>,
    #[serde(default, with = "cf_core::serde_tools::option_yes_no")]
    pub hide_subjects_unchanged: Option<bool>,
    #[serde(default, with = "cf_core::serde_tools::option_yes_no")]
    pub hide_repeating_tags: Option<bool>,
    #[serde(default, with = "cf_core::serde_tools::option_yes_no")]
    pub show_on_this_day: Option<bool>,
    pub open_close_default: Option<OpenClose>,
    #[serde(default, with = "cf_core::serde_tools::option_yes_no")]
    pub open_close_close_when_read: Option<bool>,

    /*
     * user settings: reading messages
     */
    #[serde(default, with = "cf_core::serde_tools::option_yes_no")]
    pub fold_read_nested: Option<bool>,
    #[serde(default, with = "cf_core::serde_tools::option_yes_no")]
    pub fold_quotes: Option<bool>,
    #[serde(default, with = "cf_core::serde_tools::option_yes_no")]
    pub mark_nested_read_via_js: Option<bool>,
    #[serde(default, with = "cf_core::serde_tools::option_yes_no")]
    pub mark_suspicious: Option<bool>,
    #[serde(default, with = "cf_core::serde_tools::option_yes_no")]
    pub highlight_self: Option<bool>,
    #[serde(default, with = "cf_core::serde_tools::string_list")]
    pub highlighted_users: Vec<String>,
    #[serde(default, with = "cf_core::serde_tools::option_yes_no")]
    pub target_blank_for_posting_links: Option<bool>,

    /*
     * user settings: date formats
     */
    #[serde(default, with = "cf_core::serde_tools::option_string")]
    pub date_format_default: Option<String>,
    #[serde(default, with = "cf_core::serde_tools::option_string")]
    pub date_format_index: Option<String>,
    #[serde(default, with = "cf_core::serde_tools::option_string")]
    pub date_format_post: Option<String>,

    /*
     * user settings: notifications
     */
    pub notify_on_new_thread: Option<Notify>,
    pub notify_on_abonement_activity: Option<Notify>,
    pub notify_on_mention: Option<Notify>,
    pub notify_on_flagged: Option<Notify>,
    pub notify_on_new_mail: Option<Notify>,
    pub notify_on_cite: Option<Notify>,
    pub notify_on_move: Option<Notify>,

    #[serde(default, with = "cf_core::serde_tools::option_yes_no")]
    pub delete_read_notifications: Option<bool>,

    #[serde(default, with = "cf_core::serde_tools::option_yes_no")]
    pub show_unread_notifications_in_title: Option<bool>,
    #[serde(default, with = "cf_core::serde_tools::option_yes_no")]
    pub show_unread_pms_in_title: Option<bool>,
    #[serde(default, with = "cf_core::serde_tools::option_yes_no")]
    pub show_new_messages_since_last_visit_in_title: Option<bool>,

    /*
     * user settings: private messages
     */
    pub mail_thread_sort: Option<SortOrder>,

    /*
     * user settings: customization
     */
    #[serde(default, with = "cf_core::serde_tools::option_string")]
    pub own_css: Option<String>,
    #[serde(default, with = "cf_core::serde_tools::option_string")]
    pub own_css_file: Option<String>,
    #[serde(default, with = "cf_core::serde_tools::option_string")]
    pub own_js: Option<String>,
    #[serde(default, with = "cf_core::serde_tools::option_string")]
    pub own_js_file: Option<String>,

    /*
     * system settings: forum
     */
    #[serde(default, with = "cf_core::serde_tools::option_yes_no")]
    pub locked: Option<bool>,
    #[serde(default, with = "cf_core::serde_tools::option_string_keep_empty")]
    pub css_ressource: Option<String>,
    #[serde(default, with = "cf_core::serde_tools::option_string_keep_empty")]
    pub js_ressource: Option<String>,
    #[serde(default, with = "cf_core::serde_tools::option_string_number")]
    pub pagination: Option<i64>,
    #[serde(default, with = "cf_core::serde_tools::option_string_keep_empty")]
    pub motd: Option<String>,

    /*
     * system settings: date formats
     */
    #[serde(default, with = "cf_core::serde_tools::option_string")]
    pub date_format_search: Option<String>,
    #[serde(default, with = "cf_core::serde_tools::option_string")]
    pub date_format_blog_index: Option<String>,

    /*
     * system settings: messages
     */
    #[serde(default, with = "cf_core::serde_tools::option_string_number")]
    pub min_message_length: Option<i64>,
    #[serde(default, with = "cf_core::serde_tools::option_string_number")]
    pub max_message_length: Option<i64>,
    #[serde(default, with = "cf_core::serde_tools::option_string_number")]
    pub min_tags_per_message: Option<i64>,
    #[serde(default, with = "cf_core::serde_tools::option_string_number")]
    pub max_tags_per_message: Option<i64>,
    #[serde(default, with = "cf_core::serde_tools::option_string_number")]
    pub max_image_filesize: Option<i64>,
    #[serde(default, with = "cf_core::serde_tools::option_yes_no")]
    pub editing_enabled: Option<bool>,
    #[serde(default, with = "cf_core::serde_tools::option_yes_no")]
    pub edit_until_has_answer: Option<bool>,
    #[serde(default, with = "cf_core::serde_tools::option_string_number")]
    pub max_editable_age: Option<i64>,

    /*
     * system settings: spam protection
     */
    #[serde(default, with = "cf_core::serde_tools::option_line_list")]
    pub nick_black_list: Option<Vec<String>>,
    #[serde(default, with = "cf_core::serde_tools::option_line_list")]
    pub subject_black_list: Option<Vec<String>>,
    #[serde(default, with = "cf_core::serde_tools::option_line_list")]
    pub content_black_list: Option<Vec<String>>,
    #[serde(default, with = "cf_core::serde_tools::option_line_list")]
    pub url_black_list: Option<Vec<String>>,
    #[serde(default, with = "cf_core::serde_tools::option_line_list")]
    pub links_white_list: Option<Vec<String>>,

    /*
     * system settings: scores
     */
    #[serde(default, with = "cf_core::serde_tools::option_string_number")]
    pub vote_up_value: Option<i32>,
    #[serde(default, with = "cf_core::serde_tools::option_string_number")]
    pub vote_down_value: Option<i32>,
    #[serde(default, with = "cf_core::serde_tools::option_string_number")]
    pub accept_value: Option<i32>,
    #[serde(default, with = "cf_core::serde_tools::option_string_number")]
    pub accept_self_value: Option<i32>,

    /*
     * system settings: archive
     */
    #[serde(default, with = "cf_core::serde_tools::option_yes_no")]
    pub archiver_active: Option<bool>,
    pub archive_by: Option<ArchiveBy>,
    #[serde(default, with = "cf_core::serde_tools::option_string_number")]
    pub max_threads: Option<i64>,
    #[serde(default, with = "cf_core::serde_tools::option_string_number")]
    pub max_messages_per_thread: Option<i64>,
    #[serde(default, with = "cf_core::serde_tools::option_string_number")]
    pub max_age_deleted: Option<i64>,
    #[serde(default, with = "cf_core::serde_tools::option_string_number")]
    pub max_age_no_archive: Option<i64>,
    #[serde(default, with = "cf_core::serde_tools::option_string_number")]
    pub cites_min_age_to_archive: Option<i64>,

    /*
     * system settings: search
     */
    #[serde(default, with = "cf_core::serde_tools::option_string_number")]
    pub search_forum_relevance: Option<f64>,
    #[serde(default, with = "cf_core::serde_tools::option_string_number")]
    pub search_cites_relevance: Option<f64>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            email: None,
            url: None,
            norelnofollow: Some(false),
            description: None,
            jabber_id: None,
            twitter_handle: None,
            mastodon: None,

            greeting: None,
            farewell: None,
            signature: None,
            quote_signature: Some(false),
            quote_by_default: Some(QuoteByDefault::Button),
            autosubscribe_on_post: Some(Autosubscribe::Yes),

            standard_view: Some(StandardView::NestedView),
            sort_threads: Some(SortThreads::NewestFirst),
            sort_messages: Some(SortOrder::Ascending),
            use_paging: Some(true),
            autorefresh: None,
            hide_read_threads: Some(false),
            hide_subjects_unchanged: Some(true),
            hide_repeating_tags: Some(true),
            show_on_this_day: Some(true),
            open_close_default: Some(OpenClose::Open),
            open_close_close_when_read: Some(false),

            fold_read_nested: Some(false),
            fold_quotes: Some(false),
            mark_nested_read_via_js: Some(false),
            mark_suspicious: Some(true),
            highlight_self: Some(true),
            highlighted_users: Vec::new(),
            target_blank_for_posting_links: Some(false),

            date_format_default: Some("%d.%m.%Y %H:%M".to_string()),
            date_format_index: Some("%d.%m.%Y %H:%M".to_string()),
            date_format_post: Some("%d.%m.%Y %H:%M".to_string()),

            notify_on_new_thread: Some(Notify::No),
            notify_on_abonement_activity: Some(Notify::No),
            notify_on_mention: Some(Notify::Yes),
            notify_on_flagged: Some(Notify::No),
            notify_on_new_mail: Some(Notify::No),
            notify_on_cite: Some(Notify::No),
            notify_on_move: Some(Notify::No),

            delete_read_notifications: Some(true),

            show_unread_notifications_in_title: Some(false),
            show_unread_pms_in_title: Some(false),
            show_new_messages_since_last_visit_in_title: Some(false),

            mail_thread_sort: Some(SortOrder::Ascending),

            own_css: None,
            own_css_file: None,
            own_js: None,
            own_js_file: None,

            locked: Some(false),
            css_ressource: None,
            js_ressource: None,
            pagination: Some(50),
            motd: None,

            date_format_search: Some("%d.%m.%Y".to_string()),
            date_format_blog_index: Some("%d. %B %Y".to_string()),

            min_message_length: Some(10),
            max_message_length: Some(12_288),
            min_tags_per_message: Some(1),
            max_tags_per_message: Some(3),
            max_image_filesize: Some(2),
            editing_enabled: Some(true),
            edit_until_has_answer: Some(true),
            max_editable_age: Some(10),

            nick_black_list: Some(Vec::new()),
            subject_black_list: Some(Vec::new()),
            content_black_list: Some(Vec::new()),
            url_black_list: Some(Vec::new()),
            links_white_list: Some(Vec::new()),

            vote_up_value: Some(10),
            vote_down_value: Some(-1),
            accept_value: Some(15),
            accept_self_value: Some(15),

            archiver_active: Some(true),
            archive_by: Some(ArchiveBy::OldestMessage),
            max_threads: Some(150),
            max_messages_per_thread: Some(50),
            max_age_deleted: Some(0),
            max_age_no_archive: Some(0),
            cites_min_age_to_archive: Some(2),

            search_forum_relevance: Some(1.0),
            search_cites_relevance: Some(0.9),
        }
    }
}

impl Options {
    pub fn or(&self, fallback: &Self) -> Self {
        Self {
            email: self.email.as_ref().or(fallback.email.as_ref()).cloned(),
            url: self.url.as_ref().or(fallback.url.as_ref()).cloned(),
            norelnofollow: self.norelnofollow.or(fallback.norelnofollow),
            description: self.description.as_ref().or(fallback.description.as_ref()).cloned(),
            jabber_id: self.jabber_id.as_ref().or(fallback.jabber_id.as_ref()).cloned(),
            twitter_handle: self
                .twitter_handle
                .as_ref()
                .or(fallback.twitter_handle.as_ref())
                .cloned(),
            mastodon: self.mastodon.as_ref().or(fallback.mastodon.as_ref()).cloned(),

            greeting: self.greeting.as_ref().or(fallback.greeting.as_ref()).cloned(),
            farewell: self.farewell.as_ref().or(fallback.farewell.as_ref()).cloned(),
            signature: self.signature.as_ref().or(fallback.signature.as_ref()).cloned(),
            quote_signature: self.quote_signature.or(fallback.quote_signature),
            quote_by_default: self.quote_by_default.or(fallback.quote_by_default),
            autosubscribe_on_post: self.autosubscribe_on_post.or(fallback.autosubscribe_on_post),

            standard_view: self.standard_view.or(fallback.standard_view),
            sort_threads: self.sort_threads.or(fallback.sort_threads),
            sort_messages: self.sort_messages.or(fallback.sort_messages),
            use_paging: self.use_paging.or(fallback.use_paging),
            autorefresh: self.autorefresh.or(fallback.autorefresh),
            hide_read_threads: self.hide_read_threads.or(fallback.hide_read_threads),
            hide_subjects_unchanged: self.hide_subjects_unchanged.or(fallback.hide_subjects_unchanged),
            hide_repeating_tags: self.hide_repeating_tags.or(fallback.hide_repeating_tags),
            show_on_this_day: self.show_on_this_day.or(fallback.show_on_this_day),
            open_close_default: self.open_close_default.or(fallback.open_close_default),
            open_close_close_when_read: self.open_close_close_when_read.or(fallback.open_close_close_when_read),

            fold_read_nested: self.fold_read_nested.or(fallback.fold_read_nested),
            fold_quotes: self.fold_quotes.or(fallback.fold_quotes),
            mark_nested_read_via_js: self.mark_nested_read_via_js.or(fallback.mark_nested_read_via_js),
            mark_suspicious: self.mark_suspicious.or(fallback.mark_suspicious),
            highlight_self: self.highlight_self.or(fallback.highlight_self),
            highlighted_users: if self.highlighted_users.is_empty() {
                fallback.highlighted_users.clone()
            } else {
                self.highlighted_users.clone()
            },
            target_blank_for_posting_links: self
                .target_blank_for_posting_links
                .or(fallback.target_blank_for_posting_links),

            date_format_default: self
                .date_format_default
                .as_ref()
                .or(fallback.date_format_default.as_ref())
                .cloned(),
            date_format_index: self
                .date_format_index
                .as_ref()
                .or(fallback.date_format_index.as_ref())
                .cloned(),
            date_format_post: self
                .date_format_post
                .as_ref()
                .or(fallback.date_format_post.as_ref())
                .cloned(),

            notify_on_new_thread: self.notify_on_new_thread.or(fallback.notify_on_new_thread),
            notify_on_abonement_activity: self
                .notify_on_abonement_activity
                .or(fallback.notify_on_abonement_activity),
            notify_on_mention: self.notify_on_mention.or(fallback.notify_on_mention),
            notify_on_flagged: self.notify_on_flagged.or(fallback.notify_on_flagged),
            notify_on_new_mail: self.notify_on_new_mail.or(fallback.notify_on_new_mail),
            notify_on_cite: self.notify_on_cite.or(fallback.notify_on_cite),
            notify_on_move: self.notify_on_move.or(fallback.notify_on_move),

            delete_read_notifications: self.delete_read_notifications.or(fallback.delete_read_notifications),

            show_unread_notifications_in_title: self
                .show_unread_notifications_in_title
                .or(fallback.show_unread_notifications_in_title),
            show_unread_pms_in_title: self.show_unread_pms_in_title.or(fallback.show_unread_pms_in_title),
            show_new_messages_since_last_visit_in_title: self
                .show_new_messages_since_last_visit_in_title
                .or(fallback.show_new_messages_since_last_visit_in_title),

            mail_thread_sort: self.mail_thread_sort.or(fallback.mail_thread_sort),

            own_css: self.own_css.as_ref().or(fallback.own_css.as_ref()).cloned(),
            own_css_file: self.own_css_file.as_ref().or(fallback.own_css_file.as_ref()).cloned(),
            own_js: self.own_js.as_ref().or(fallback.own_js.as_ref()).cloned(),
            own_js_file: self.own_js_file.as_ref().or(fallback.own_js_file.as_ref()).cloned(),

            locked: self.locked.or(fallback.locked),
            css_ressource: self.css_ressource.as_ref().or(fallback.css_ressource.as_ref()).cloned(),
            js_ressource: self.js_ressource.as_ref().or(fallback.js_ressource.as_ref()).cloned(),
            pagination: self.pagination.or(fallback.pagination),
            motd: self.motd.as_ref().or(fallback.motd.as_ref()).cloned(),

            date_format_search: self
                .date_format_search
                .as_ref()
                .or(fallback.date_format_search.as_ref())
                .cloned(),
            date_format_blog_index: self
                .date_format_blog_index
                .as_ref()
                .or(fallback.date_format_blog_index.as_ref())
                .cloned(),

            min_message_length: self.min_message_length.or(fallback.min_message_length),
            max_message_length: self.max_message_length.or(fallback.max_message_length),
            min_tags_per_message: self.min_tags_per_message.or(fallback.min_tags_per_message),
            max_tags_per_message: self.max_tags_per_message.or(fallback.max_tags_per_message),
            max_image_filesize: self.max_image_filesize.or(fallback.max_image_filesize),
            editing_enabled: self.editing_enabled.or(fallback.editing_enabled),
            edit_until_has_answer: self.edit_until_has_answer.or(fallback.edit_until_has_answer),
            max_editable_age: self.max_editable_age.or(fallback.max_editable_age),

            nick_black_list: self
                .nick_black_list
                .as_ref()
                .or(fallback.nick_black_list.as_ref())
                .cloned(),
            subject_black_list: self
                .subject_black_list
                .as_ref()
                .or(fallback.subject_black_list.as_ref())
                .cloned(),
            content_black_list: self
                .content_black_list
                .as_ref()
                .or(fallback.content_black_list.as_ref())
                .cloned(),
            url_black_list: self
                .url_black_list
                .as_ref()
                .or(fallback.url_black_list.as_ref())
                .cloned(),
            links_white_list: self
                .links_white_list
                .as_ref()
                .or(fallback.links_white_list.as_ref())
                .cloned(),

            vote_up_value: self.vote_up_value.or(fallback.vote_up_value),
            vote_down_value: self.vote_down_value.or(fallback.vote_down_value),
            accept_value: self.accept_value.or(fallback.accept_value),
            accept_self_value: self.accept_self_value.or(fallback.accept_self_value),

            archiver_active: self.archiver_active.or(fallback.archiver_active),
            archive_by: self.archive_by.or(fallback.archive_by),
            max_threads: self.max_threads.or(fallback.max_threads),
            max_messages_per_thread: self.max_messages_per_thread.or(fallback.max_messages_per_thread),
            max_age_deleted: self.max_age_deleted.or(fallback.max_age_deleted),
            max_age_no_archive: self.max_age_no_archive.or(fallback.max_age_no_archive),
            cites_min_age_to_archive: self.cites_min_age_to_archive.or(fallback.cites_min_age_to_archive),

            search_forum_relevance: self.search_forum_relevance.or(fallback.search_forum_relevance),
            search_cites_relevance: self.search_cites_relevance.or(fallback.search_cites_relevance),
        }
    }

    pub fn user_settings(self) -> Self {
        Self {
            email: self.email,
            url: self.url,
            norelnofollow: self.norelnofollow,
            description: self.description,
            jabber_id: self.jabber_id,
            twitter_handle: self.twitter_handle,
            mastodon: self.mastodon,

            greeting: self.greeting,
            farewell: self.farewell,
            signature: self.signature,
            quote_signature: self.quote_signature,
            quote_by_default: self.quote_by_default,
            autosubscribe_on_post: self.autosubscribe_on_post,

            standard_view: self.standard_view,
            sort_threads: self.sort_threads,
            sort_messages: self.sort_messages,
            use_paging: self.use_paging,
            autorefresh: self.autorefresh,
            hide_read_threads: self.hide_read_threads,
            hide_subjects_unchanged: self.hide_subjects_unchanged,
            hide_repeating_tags: self.hide_repeating_tags,
            show_on_this_day: self.show_on_this_day,
            open_close_default: self.open_close_default,
            open_close_close_when_read: self.open_close_close_when_read,

            fold_read_nested: self.fold_read_nested,
            fold_quotes: self.fold_quotes,
            mark_nested_read_via_js: self.mark_nested_read_via_js,
            mark_suspicious: self.mark_suspicious,
            highlight_self: self.highlight_self,
            highlighted_users: self.highlighted_users,
            target_blank_for_posting_links: self.target_blank_for_posting_links,

            date_format_default: self.date_format_default,
            date_format_index: self.date_format_index,
            date_format_post: self.date_format_post,

            notify_on_new_thread: self.notify_on_new_thread,
            notify_on_abonement_activity: self.notify_on_abonement_activity,
            notify_on_mention: self.notify_on_mention,
            notify_on_flagged: self.notify_on_flagged,
            notify_on_new_mail: self.notify_on_new_mail,
            notify_on_cite: self.notify_on_cite,
            notify_on_move: self.notify_on_move,

            delete_read_notifications: self.delete_read_notifications,

            show_unread_notifications_in_title: self.show_unread_notifications_in_title,
            show_unread_pms_in_title: self.show_unread_pms_in_title,
            show_new_messages_since_last_visit_in_title: self.show_new_messages_since_last_visit_in_title,

            mail_thread_sort: self.mail_thread_sort,

            own_css: self.own_css,
            own_css_file: self.own_css_file,
            own_js: self.own_js,
            own_js_file: self.own_js_file,

            locked: None,
            css_ressource: None,
            js_ressource: None,
            pagination: None,
            motd: None,

            date_format_search: None,
            date_format_blog_index: None,

            min_message_length: None,
            max_message_length: None,
            min_tags_per_message: None,
            max_tags_per_message: None,
            max_image_filesize: None,
            editing_enabled: None,
            edit_until_has_answer: None,
            max_editable_age: None,

            nick_black_list: None,
            subject_black_list: None,
            content_black_list: None,
            url_black_list: None,
            links_white_list: None,

            vote_up_value: None,
            vote_down_value: None,
            accept_value: None,
            accept_self_value: None,

            archiver_active: None,
            archive_by: None,
            max_threads: None,
            max_messages_per_thread: None,
            max_age_deleted: None,
            max_age_no_archive: None,
            cites_min_age_to_archive: None,

            search_forum_relevance: None,
            search_cites_relevance: None,
        }
    }

    pub fn without_global_only(self) -> Self {
        Self {
            max_image_filesize: None,
            links_white_list: None,
            cites_min_age_to_archive: None,
            search_forum_relevance: None,
            search_cites_relevance: None,
            ..self
        }
    }
}

#[derive(Debug)]
pub struct PreloadedSettings {
    global: Arc<Options>,
    forums: HashMap<i64, Arc<Options>>,
}

impl PreloadedSettings {
    pub fn new(settings: Vec<Settings>) -> Self {
        let mut global = None;
        let mut forums = Vec::new();

        for setting in settings {
            match setting.forum_id {
                None => global = Some(setting.options.0),
                Some(forum_id) => forums.push((forum_id, setting.options.0)),
            }
        }

        let defaults = Options::default();
        let global = match global {
            Some(global) => global.or(&defaults),
            None => defaults,
        };

        let forums = forums
            .into_iter()
            .map(|(forum_id, options)| (forum_id, Arc::new(options.without_global_only().or(&global))))
            .collect();

        Self {
            global: Arc::new(global),
            forums,
        }
    }

    pub fn get(&self, forum_id: Option<i64>) -> Arc<Options> {
        forum_id
            .and_then(|forum_id| self.forums.get(&forum_id))
            .unwrap_or(&self.global)
            .clone()
    }
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Settings {
    pub setting_id: i64,
    pub forum_id: Option<i64>,
    pub user_id: Option<i64>,
    pub options: sqlx::types::Json<Options>,
}

impl Auditable for Settings {
    const RELATION: &'static str = "settings";

    fn audit_id(&self) -> i64 {
        self.setting_id
    }

    async fn serialize(&self, _db: &mut PgConnection) -> Result<Value, CoreError> {
        Ok(serde_json::json!({
            "setting_id": self.setting_id,
            "forum_id": self.forum_id,
            "user_id": self.user_id,
            "options": auditing::to_json(&self.options.0)?,
        }))
    }
}

pub async fn load_forum_settings(forum_id: i64, db: impl PgExecutor<'_>) -> Result<Option<Settings>, CoreError> {
    sqlx::query_as!(Settings, "SELECT * FROM settings WHERE forum_id = $1", forum_id)
        .fetch_optional(db)
        .await
        .map_err(CoreError::from)
}

pub async fn load_user_settings(user_id: i64, db: impl PgExecutor<'_>) -> Result<Option<Settings>, CoreError> {
    sqlx::query_as!(Settings, "SELECT * FROM settings WHERE user_id = $1", user_id)
        .fetch_optional(db)
        .await
        .map_err(CoreError::from)
}

pub async fn load_global_settings(db: impl PgExecutor<'_>) -> Result<Option<Settings>, CoreError> {
    sqlx::query_as!(Settings, "SELECT * FROM settings WHERE user_id IS NULL AND forum_id IS NULL")
        .fetch_optional(db)
        .await
        .map_err(CoreError::from)
}

pub async fn load_settings(db: impl PgExecutor<'_>) -> Result<Vec<Settings>, CoreError> {
    sqlx::query_as!(Settings, "SELECT * FROM settings WHERE user_id IS NULL")
        .fetch_all(db)
        .await
        .map_err(CoreError::from)
}

pub const USER_KEYS: &[&str] = &[
    "email",
    "url",
    "norelnofollow",
    "description",
    "jabber_id",
    "twitter_handle",
    "mastodon",
    "greeting",
    "farewell",
    "signature",
    "quote_signature",
    "quote_by_default",
    "autosubscribe_on_post",
    "standard_view",
    "sort_threads",
    "sort_messages",
    "use_paging",
    "autorefresh",
    "hide_read_threads",
    "hide_subjects_unchanged",
    "hide_repeating_tags",
    "show_on_this_day",
    "open_close_default",
    "open_close_close_when_read",
    "fold_read_nested",
    "fold_quotes",
    "mark_nested_read_via_js",
    "mark_suspicious",
    "highlight_self",
    "highlighted_users",
    "target_blank_for_posting_links",
    "date_format_default",
    "date_format_index",
    "date_format_post",
    "notify_on_new_thread",
    "notify_on_abonement_activity",
    "notify_on_mention",
    "notify_on_flagged",
    "notify_on_new_mail",
    "notify_on_cite",
    "notify_on_move",
    "delete_read_notifications",
    "show_unread_notifications_in_title",
    "show_unread_pms_in_title",
    "show_new_messages_since_last_visit_in_title",
    "mail_thread_sort",
    "own_css",
    "own_css_file",
    "own_js",
    "own_js_file",
];

pub fn parse_user_options(values: &HashMap<String, String>, errors: &mut FieldErrors) -> Options {
    let mut valid = Map::new();

    for (key, value) in values {
        if !USER_KEYS.contains(&key.as_str()) {
            continue;
        }

        let entry = Map::from_iter([(key.clone(), Value::String(value.clone()))]);

        if serde_json::from_value::<Options>(Value::Object(entry)).is_ok() {
            valid.insert(key.clone(), Value::String(value.clone()));
        } else {
            errors.add(key, "Der Wert ist ungültig!");
        }
    }

    serde_json::from_value(Value::Object(valid)).unwrap_or_default()
}

pub fn option_values(options: &Options, keys: &[&str]) -> HashMap<String, String> {
    let Ok(Value::Object(map)) = serde_json::to_value(options) else {
        return HashMap::new();
    };

    map.into_iter()
        .filter(|(key, _)| keys.contains(&key.as_str()))
        .filter_map(|(key, value)| {
            let value = match value {
                Value::Null => return None,
                Value::String(value) => value,
                value => value.to_string(),
            };

            Some((key, value))
        })
        .collect()
}

pub(crate) fn https_url(errors: &mut FieldErrors, field: &str, value: Option<&str>) {
    let Some(value) = value else {
        return;
    };

    let valid = url::Url::parse(value.trim()).is_ok_and(|url| url.scheme() == "https" && url.host().is_some());

    if !valid {
        errors.add(field, "Die Adresse muss mit https:// beginnen!");
    }
}

pub(crate) fn date_format(errors: &mut FieldErrors, field: &str, value: Option<&str>) {
    let Some(value) = value else {
        return;
    };

    let now = jiff::ZonedDateTime::now();

    if jiff::fmt::strtime::format(value, &now).is_err() {
        errors.add(field, "Das Datumsformat ist ungültig!");
    }
}

#[derive(Debug, Clone, Copy)]
enum Owner {
    Global,
    Forum(i64),
    User(i64),
}

impl Owner {
    fn ids(self) -> (Option<i64>, Option<i64>) {
        match self {
            Owner::Global => (None, None),
            Owner::Forum(forum_id) => (Some(forum_id), None),
            Owner::User(user_id) => (None, Some(user_id)),
        }
    }
}

async fn upsert_options(
    owner: Owner,
    removed: &[String],
    set: Value,
    db: &mut PgConnection,
) -> Result<(Settings, bool), CoreError> {
    let (forum_id, user_id) = owner.ids();

    let row = sqlx::query!(
        r#"
        INSERT INTO settings (forum_id, user_id, options) VALUES ($1, $2, $4)
        ON CONFLICT (forum_id, user_id) DO UPDATE
        SET options = (settings.options - $3::text[]) || EXCLUDED.options
        RETURNING setting_id, forum_id, user_id, options AS "options: sqlx::types::Json<Options>", (xmax = 0) AS "created!"
        "#,
        forum_id,
        user_id,
        removed,
        set
    )
    .fetch_one(db)
    .await?;

    let settings = Settings {
        setting_id: row.setting_id,
        forum_id: row.forum_id,
        user_id: row.user_id,
        options: row.options,
    };

    Ok((settings, row.created))
}

pub async fn save_user_options(
    user_id: i64,
    options: &Options,
    keys: &[&str],
    defaults: &Options,
    db: &mut PgConnection,
) -> Result<(), CoreError> {
    let (Ok(Value::Object(values)), Ok(Value::Object(defaults))) =
        (serde_json::to_value(options), serde_json::to_value(defaults))
    else {
        return Err(CoreError::General("options must serialize to a map".to_owned()));
    };

    let mut removed = Vec::new();
    let mut set = Map::new();

    for key in keys.iter().filter(|key| USER_KEYS.contains(key)) {
        let value = values.get(*key).unwrap_or(&Value::Null);
        let forum_can_override = ADMIN_KEYS.contains(key);
        let is_default = defaults.get(*key) == Some(value);

        if value.is_null() || (is_default && !forum_can_override) {
            removed.push((*key).to_owned());
        } else {
            set.insert((*key).to_owned(), value.clone());
        }
    }

    upsert_options(Owner::User(user_id), &removed, Value::Object(set), db).await?;

    Ok(())
}
