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

use axum::http::{StatusCode, header};
use cf_fixtures::{MessageBuilder, ThreadBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

use super::{App, public_forum};

const SLUG: &str = "/2024/nov/23/geteilt";

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn share_redirects_to_mastodon_instance(pool: PgPool) {
    let forum = public_forum(&pool, "self").await;
    let thread = ThreadBuilder::new().forum(&forum).slug(SLUG).create(&pool).await;
    let message = MessageBuilder::new().thread(&thread).create(&pool).await;
    let path = format!("/{}{SLUG}/{}/share", forum.slug, message.message_id);
    let app = App::new(pool).await;

    let response = cf_fixtures::get(&path).send(&app.router).await;
    let policy = response.headers()[header::CONTENT_SECURITY_POLICY].to_str().unwrap();

    assert!(
        policy
            .split("; ")
            .any(|d| d.starts_with("form-action ") && d.ends_with(" https:"))
    );

    let response = cf_fixtures::get(&format!("{path}?instance=mastodon.social"))
        .send(&app.router)
        .await;

    assert_eq!(StatusCode::SEE_OTHER, response.status());
    assert!(
        response.headers()[header::LOCATION]
            .to_str()
            .unwrap()
            .starts_with("https://mastodon.social/share?text=")
    );
}
