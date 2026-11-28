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
use url::Url;

use crate::messages::Message;
use crate::settings::Options;

pub fn mail_html(config: &Config, settings: &Options, message: &Message) -> String {
    let mentions = message
        .flags
        .mentions
        .iter()
        .map(|(name, user_id, _)| cf_markdown::Mention {
            name,
            user_id: *user_id,
            classes: "",
            status: "",
        })
        .collect::<Vec<_>>();

    cf_markdown::render(&message.content, &settings_markdown_config(config, settings), Some("mail"), &mentions)
}

pub fn settings_markdown_config(config: &Config, settings: &Options) -> cf_markdown::Config {
    let base = Url::parse(&config.base_url).unwrap_or_else(|_| Url::parse("http://localhost/").unwrap());

    cf_markdown::Config {
        follow_allowlist: cf_markdown::allowlist(settings.links_white_list.as_deref().unwrap_or_default()),
        link_target_blank: settings.target_blank_for_posting_links == Some(true),
        base,
        html: false,
        header_start_index: 3,
    }
}
