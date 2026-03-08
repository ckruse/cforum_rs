use cf_domains::accounts::User;
use cf_domains::mail::Mail;
use cf_domains::moderation_queue::{self, ReportInput};
use cf_domains::settings::Notify;
use cf_fixtures::{ForumBuilder, MessageBuilder, OptionsBuilder, SettingsBuilder, ThreadBuilder, UserBuilder};
use cf_jobs::{WorkerError, WorkerJob};
use cf_web::jobs::SendMailJob;
use cf_web::jobs::maintenance::DatabaseMaintenanceMailerJob;
use cf_web::jobs::messages::ModerationMailerJob;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

fn mail(to_email: &str) -> Mail {
    Mail {
        to_name: "Luke".to_owned(),
        to_email: to_email.to_owned(),
        bcc_sender: false,
        subject: "Hallo".to_owned(),
        text: "plain body".to_owned(),
        html: "<p>html body</p>".to_owned(),
    }
}

async fn queued_recipients(pool: &PgPool) -> Vec<String> {
    let payloads: Vec<serde_json::Value> =
        sqlx::query_scalar("SELECT payload FROM jobs WHERE job_name = 'SendMailJob' ORDER BY id")
            .fetch_all(pool)
            .await
            .unwrap();

    payloads
        .into_iter()
        .map(|payload| serde_json::from_value::<SendMailJob>(payload).unwrap().mail.to_email)
        .collect()
}

async fn admin(pool: &PgPool, username: &str, email: Option<&str>) -> User {
    let builder = UserBuilder::new().username(username).admin(true);

    match email {
        Some(email) => builder.email(email).create(pool).await,
        None => builder.create(pool).await,
    }
}

#[sqlx::test(migrations = "../../migrations")]
async fn invalid_addresses_fail_permanently(pool: PgPool) {
    let state = cf_fixtures::app_state(pool).await;

    let result = SendMailJob { mail: mail("kaputt") }
        .execute(state.clone(), &cf_fixtures::job_model::<SendMailJob>())
        .await;

    assert!(matches!(result, Err(WorkerError::Permanent(_))), "{result:?}");
    assert!(state.outbox.sent().is_empty());
}

#[sqlx::test(migrations = "../../migrations")]
async fn moderation_mailer_enqueues_one_mail_per_moderator(pool: PgPool) {
    let forum = ForumBuilder::new().slug("self").create(&pool).await;
    let thread = ThreadBuilder::new().forum(&forum).create(&pool).await;
    let message = MessageBuilder::new().thread(&thread).create(&pool).await;

    for username in ["leia", "luke", "han"] {
        let user = admin(&pool, username, Some(&format!("{username}@example.org"))).await;
        let mut options = OptionsBuilder::new().build();
        options.notify_on_flagged = Some(if username == "han" { Notify::No } else { Notify::Email });

        SettingsBuilder::new()
            .user_id(user.user_id)
            .options(options)
            .create(&pool)
            .await;
    }

    let input = ReportInput {
        reason: "spam".to_owned(),
        ..ReportInput::default()
    };
    let mut conn = pool.acquire().await.unwrap();
    let entry = moderation_queue::report(&message, &input, &mut conn)
        .await
        .unwrap()
        .expect("entry should be created");
    drop(conn);

    let state = cf_fixtures::app_state(pool.clone()).await;

    ModerationMailerJob {
        entry_id: entry.moderation_queue_entry_id,
    }
    .execute(state.clone(), &cf_fixtures::job_model::<ModerationMailerJob>())
    .await
    .expect("mails should be enqueued");

    assert_eq!(vec!["leia@example.org", "luke@example.org"], queued_recipients(&pool).await);
    assert!(state.outbox.sent().is_empty());
}

#[sqlx::test(migrations = "../../migrations")]
async fn database_maintenance_mailer_enqueues_one_mail_per_admin(pool: PgPool) {
    admin(&pool, "leia", Some("leia@example.org")).await;
    admin(&pool, "luke", Some("luke@example.org")).await;
    admin(&pool, "han", None).await;
    let state = cf_fixtures::app_state(pool.clone()).await;

    DatabaseMaintenanceMailerJob {
        error: Some("vacuum failed".to_owned()),
        invalid_indexes: Vec::new(),
    }
    .execute(state.clone(), &cf_fixtures::job_model::<DatabaseMaintenanceMailerJob>())
    .await
    .expect("mails should be enqueued");

    assert_eq!(vec!["leia@example.org", "luke@example.org"], queued_recipients(&pool).await);
    assert!(state.outbox.sent().is_empty());
}
