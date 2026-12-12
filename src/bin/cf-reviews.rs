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

use cf_domains::AppState;
use cf_domains::reviews::store;
use clap::{Parser, Subcommand};
use sqlx::postgres::PgPoolOptions;

#[derive(Parser)]
struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    Regenerate {
        #[arg(long)]
        year: Option<i16>,
        #[arg(long)]
        user: Option<i64>,
        #[arg(long)]
        now: bool,
    },
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args = Args::parse();

    dotenvy::dotenv().ok();

    let config = cf_core::config::from_env()?;
    let pool = PgPoolOptions::new().max_connections(2).connect(&config.db_url).await?;

    match args.command {
        Command::Regenerate { year, user, now } => {
            let mut conn = pool.acquire().await?;
            store::mark_stale(year, user, &mut conn).await?;
            drop(conn);

            if now {
                let state = AppState::from_parts(pool, config).await?;
                store::refresh_stale(&state).await?;
                println!("Rückblicke neu berechnet");
            } else {
                println!("Rückblicke als veraltet markiert, der nächste stündliche Lauf berechnet sie neu");
            }
        }
    }

    Ok(())
}
