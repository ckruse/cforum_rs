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

use std::process::ExitCode;

use cf_core::CoreError;
use cf_domains::accounts::{self, AdminUserData};
use cf_domains::settings::{self, PreloadedSettings};
use clap::Parser;
use sqlx::postgres::PgPoolOptions;

#[derive(Parser)]
struct Args {
    username: String,
    email: String,
    #[arg(long)]
    admin: bool,
    #[arg(long)]
    inactive: bool,
}

const FIELDS: &[&str] = &["username", "email", "password", "password_confirmation"];

#[tokio::main]
async fn main() -> anyhow::Result<ExitCode> {
    let args = Args::parse();

    dotenvy::dotenv().ok();

    let config = cf_core::config::from_env()?;
    let pool = PgPoolOptions::new().max_connections(1).connect(&config.db_url).await?;

    let settings = PreloadedSettings::new(settings::load_settings(&pool).await?).get(None);
    let nick_denylist = settings.nick_black_list.as_deref().unwrap_or_default();

    let password = rpassword::prompt_password("Passwort: ")?;
    let password_confirmation = rpassword::prompt_password("Passwort bestätigen: ")?;

    let data = AdminUserData {
        username: args.username,
        email: args.email,
        admin: args.admin,
        active: !args.inactive,
        password,
        password_confirmation,
    };

    let mut conn = pool.acquire().await?;

    match accounts::create_admin_user(&data, nick_denylist, None, &mut conn).await {
        Ok(user) => {
            println!("User {} angelegt (ID {})", user.username, user.user_id);
            Ok(ExitCode::SUCCESS)
        }

        Err(CoreError::Validation(errors)) => {
            for field in FIELDS {
                for message in errors.get(field) {
                    eprintln!("{field}: {message}");
                }
            }

            Ok(ExitCode::FAILURE)
        }

        Err(err) => Err(err.into()),
    }
}
