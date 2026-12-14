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

use cf_domains::settings::{Notify, Options, Settings, StandardView};
use cf_query_builder::InsertStatement;
use sqlx::error::BoxDynError;
use sqlx::{Acquire, Postgres};

#[derive(Debug, Default)]
pub struct SettingsBuilder {
    forum_id: Option<i64>,
    user_id: Option<i64>,
    options: Option<Options>,
    raw_options: Option<serde_json::Value>,
}

impl SettingsBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn forum_id(mut self, forum_id: i64) -> Self {
        self.forum_id = Some(forum_id);
        self
    }

    pub fn user_id(mut self, user_id: i64) -> Self {
        self.user_id = Some(user_id);
        self
    }

    pub fn options(mut self, options: Options) -> Self {
        self.options = Some(options);
        self
    }

    pub fn raw_options(mut self, options: serde_json::Value) -> Self {
        self.raw_options = Some(options);
        self
    }

    pub async fn create<'a, A>(self, db: A) -> Settings
    where
        A: Acquire<'a, Database = Postgres>,
    {
        let mut conn = db.acquire().await.expect("failed to acquire connection");

        self.into_query()
            .expect("failed to build settings fixture")
            .into_query_as::<Settings>()
            .fetch_one(&mut *conn)
            .await
            .expect("failed to insert settings fixture")
    }

    fn into_query(self) -> Result<InsertStatement, BoxDynError> {
        let options = match self.raw_options {
            Some(raw) => raw,
            None => serde_json::to_value(self.options.unwrap_or_default())?,
        };

        let q = cf_query_builder::insert()
            .table("settings")
            .set("forum_id", self.forum_id)?
            .set("user_id", self.user_id)?
            .set("options", sqlx::types::Json(options))?
            .returning("*");

        Ok(q)
    }
}

#[derive(Debug, Default)]
pub struct OptionsBuilder {
    options: Options,
}

impl OptionsBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn url(mut self, url: Option<String>) -> Self {
        self.options.url = url;
        self
    }

    pub fn mastodon(mut self, mastodon: Option<String>) -> Self {
        self.options.mastodon = mastodon;
        self
    }

    pub fn description(mut self, description: Option<String>) -> Self {
        self.options.description = description;
        self
    }

    pub fn jabber_id(mut self, jabber_id: Option<String>) -> Self {
        self.options.jabber_id = jabber_id;
        self
    }

    pub fn twitter_handle(mut self, twitter_handle: Option<String>) -> Self {
        self.options.twitter_handle = twitter_handle;
        self
    }

    pub fn standard_view(mut self, standard_view: Option<StandardView>) -> Self {
        self.options.standard_view = standard_view;
        self
    }

    pub fn fold_read_nested(mut self, fold_read_nested: Option<bool>) -> Self {
        self.options.fold_read_nested = fold_read_nested;
        self
    }

    pub fn mark_nested_read_via_js(mut self, mark_nested_read_via_js: Option<bool>) -> Self {
        self.options.mark_nested_read_via_js = mark_nested_read_via_js;
        self
    }

    pub fn hide_read_threads(mut self, hide_read_threads: Option<bool>) -> Self {
        self.options.hide_read_threads = hide_read_threads;
        self
    }

    pub fn show_on_this_day(mut self, show_on_this_day: Option<bool>) -> Self {
        self.options.show_on_this_day = show_on_this_day;
        self
    }

    pub fn open_close_close_when_read(mut self, open_close_close_when_read: Option<bool>) -> Self {
        self.options.open_close_close_when_read = open_close_close_when_read;
        self
    }

    pub fn highlighted_users(mut self, highlighted_users: Vec<String>) -> Self {
        self.options.highlighted_users = highlighted_users;
        self
    }

    pub fn notify_on_new_thread(mut self, notify_on_new_thread: Option<Notify>) -> Self {
        self.options.notify_on_new_thread = notify_on_new_thread;
        self
    }

    pub fn notify_on_new_mail(mut self, notify_on_new_mail: Option<Notify>) -> Self {
        self.options.notify_on_new_mail = notify_on_new_mail;
        self
    }

    pub fn notify_on_cite(mut self, notify_on_cite: Option<Notify>) -> Self {
        self.options.notify_on_cite = notify_on_cite;
        self
    }

    pub fn notify_on_move(mut self, notify_on_move: Option<Notify>) -> Self {
        self.options.notify_on_move = notify_on_move;
        self
    }

    pub fn delete_read_notifications(mut self, delete_read_notifications: Option<bool>) -> Self {
        self.options.delete_read_notifications = delete_read_notifications;
        self
    }

    pub fn pagination(mut self, pagination: Option<i64>) -> Self {
        self.options.pagination = pagination;
        self
    }

    pub fn max_message_length(mut self, max_message_length: Option<i64>) -> Self {
        self.options.max_message_length = max_message_length;
        self
    }

    pub fn min_tags_per_message(mut self, min_tags_per_message: Option<i64>) -> Self {
        self.options.min_tags_per_message = min_tags_per_message;
        self
    }

    pub fn content_black_list(mut self, content_black_list: Option<Vec<String>>) -> Self {
        self.options.content_black_list = content_black_list;
        self
    }

    pub fn archiver_active(mut self, archiver_active: Option<bool>) -> Self {
        self.options.archiver_active = archiver_active;
        self
    }

    pub fn max_threads(mut self, max_threads: Option<i64>) -> Self {
        self.options.max_threads = max_threads;
        self
    }

    pub fn max_age_deleted(mut self, max_age_deleted: Option<i64>) -> Self {
        self.options.max_age_deleted = max_age_deleted;
        self
    }

    pub fn max_age_no_archive(mut self, max_age_no_archive: Option<i64>) -> Self {
        self.options.max_age_no_archive = max_age_no_archive;
        self
    }

    pub fn accept_self_value(mut self, accept_self_value: Option<i32>) -> Self {
        self.options.accept_self_value = accept_self_value;
        self
    }

    pub fn show_unread_notifications_in_title(mut self, show: Option<bool>) -> Self {
        self.options.show_unread_notifications_in_title = show;
        self
    }

    pub fn show_unread_pms_in_title(mut self, show: Option<bool>) -> Self {
        self.options.show_unread_pms_in_title = show;
        self
    }

    pub fn show_new_messages_since_last_visit_in_title(mut self, show: Option<bool>) -> Self {
        self.options.show_new_messages_since_last_visit_in_title = show;
        self
    }

    pub fn locked(mut self, locked: Option<bool>) -> Self {
        self.options.locked = locked;
        self
    }

    pub fn motd(mut self, motd: Option<String>) -> Self {
        self.options.motd = motd;
        self
    }

    pub fn own_css(mut self, own_css: Option<String>) -> Self {
        self.options.own_css = own_css;
        self
    }

    pub fn own_js(mut self, own_js: Option<String>) -> Self {
        self.options.own_js = own_js;
        self
    }

    pub fn own_js_file(mut self, own_js_file: Option<String>) -> Self {
        self.options.own_js_file = own_js_file;
        self
    }

    pub fn css_ressource(mut self, css_ressource: Option<String>) -> Self {
        self.options.css_ressource = css_ressource;
        self
    }

    pub fn js_ressource(mut self, js_ressource: Option<String>) -> Self {
        self.options.js_ressource = js_ressource;
        self
    }

    pub fn build(self) -> Options {
        self.options
    }
}
