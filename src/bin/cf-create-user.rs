use std::process::ExitCode;

use cf_core::CoreError;
use cf_domains::accounts::{self, AdminUserData};
use cf_domains::settings::{self, PreloadedSettings};
use clap::Parser;
use sqlx::postgres::PgPoolOptions;

/// Creates a confirmed forum user
#[derive(Parser)]
struct Args {
    username: String,
    email: String,

    /// Grant admin rights
    #[arg(long)]
    admin: bool,

    /// Create the user deactivated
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
