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

use cf_domains::paths as domain_paths;
use cf_domains::priv_messages::{Column, PrivMessage};

use crate::middlewares::context::Ctx;
use crate::paths;
use crate::views::message::markdown_config;
use crate::views::subnav::{NavLink, PageNav, Subnav};
use crate::views::users::SortHeader;

const COLUMNS: [(Column, &str); 3] = [
    (Column::Partner, "Partner"),
    (Column::Subject, "Betreff"),
    (Column::CreatedAt, "Erstellungszeitpunkt"),
];

pub fn sort_headers(ctx: &Ctx, partner: Option<&str>, current: Column, descending: bool) -> Vec<SortHeader> {
    let base_url = domain_paths::mails_url(&ctx.config);

    COLUMNS
        .iter()
        .map(|&(column, label)| {
            let active = column == current;
            let next = if active && descending { "asc" } else { "desc" };
            let url = paths::with_params(
                &base_url,
                &ctx.url_flags,
                &[
                    ("author", partner),
                    ("sort", Some(column.as_str())),
                    ("dir", Some(next)),
                ],
            );

            let (aria_sort, state) = match (active, descending) {
                (false, _) => (None, None),
                (true, false) => (Some("ascending"), Some("aufsteigend sortiert")),
                (true, true) => (Some("descending"), Some("absteigend sortiert")),
            };

            SortHeader {
                label,
                url,
                numeric: false,
                aria_sort,
                state,
            }
        })
        .collect()
}

pub fn subnav(ctx: &Ctx) -> Subnav {
    Subnav::build(
        ctx,
        PageNav {
            actions: vec![NavLink::new("neue private Nachricht", paths::new_mail_form_url(ctx))],
            forum_current: false,
            readmode_toggle: None,
            sort_links: Vec::new(),
            thread: None,
            view_all_base: None,
            archive: false,
            mark_all_read: None,
            read_toggle: None,
        },
    )
}

#[derive(Debug, Clone)]
pub struct MailView {
    pub mail: PrivMessage,
    pub body: String,
}

impl MailView {
    pub fn new(ctx: &Ctx, mail: PrivMessage) -> Self {
        let body = body_html(ctx, &mail.body, &format!("pm{}", mail.priv_message_id));
        Self { mail, body }
    }
}

pub fn body_html(ctx: &Ctx, body: &str, doc_id: &str) -> String {
    let config = cf_markdown::Config {
        header_start_index: 3,
        ..markdown_config(ctx)
    };

    cf_markdown::render(body, &config, Some(doc_id), &[])
}
