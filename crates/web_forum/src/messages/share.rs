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

use axum::debug_handler;
use axum::extract::Query;
use axum::response::Response;
use cf_domains::paths as domain_paths;
use cf_web_base::message_targets::ShareTarget;
use cf_web_base::share::{self, SharePage, ShareQuery};

use crate::error::WebError;

fn permalink(target: &ShareTarget) -> String {
    let config = &target.ctx.config;

    let blog = if !target.ctx.is_blog {
        None
    } else if target.message().parent_id.is_none() {
        domain_paths::blog_article_url(config, &target.forum, &target.thread)
    } else {
        domain_paths::blog_comment_url(config, &target.forum, &target.thread, target.mid)
    };

    blog.unwrap_or_else(|| domain_paths::message_url(config, Some(&target.forum), &target.thread, target.mid))
}

#[debug_handler(state = cf_domains::AppState)]
pub async fn share(target: ShareTarget, Query(query): Query<ShareQuery>) -> Result<Response, WebError> {
    let message = target.message();

    let page = SharePage {
        title: format!("Beitrag „{}“ von {} teilen", message.subject, message.author),
        subject: message.subject.clone(),
        permalink: permalink(&target),
        share_url: target.action_url("share"),
        back_url: target.message_url(),
        back_label: "zurück zum Beitrag",
    };

    share::render(&target.ctx, page, query)
}
