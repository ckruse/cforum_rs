use cf_domains::accounts;
use cf_fixtures::UserBuilder;
use pretty_assertions::assert_eq;
use sqlx::PgPool;

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn get_user_by_email_is_case_insensitive(db: PgPool) {
    let user = UserBuilder::new().email("leia@example.org").create(&db).await;

    let found = accounts::get_user_by_email("Leia@Example.org", &db)
        .await
        .unwrap()
        .unwrap();

    assert_eq!(user.user_id, found.user_id);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn get_user_by_email_ignores_inactive_users_and_users_in_deletion(db: PgPool) {
    UserBuilder::new()
        .email("luke@example.org")
        .active(false)
        .create(&db)
        .await;
    UserBuilder::new()
        .email("leia@example.org")
        .in_deletion(true)
        .create(&db)
        .await;

    for email in ["luke@example.org", "leia@example.org"] {
        assert!(accounts::get_user_by_email(email, &db).await.unwrap().is_none(), "{email}");
    }
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn get_active_user_ignores_inactive_users_and_users_in_deletion(db: PgPool) {
    let active = UserBuilder::new().create(&db).await;
    let inactive = UserBuilder::new().active(false).create(&db).await;
    let in_deletion = UserBuilder::new().in_deletion(true).create(&db).await;

    assert!(accounts::get_active_user(active.user_id, &db).await.unwrap().is_some());
    assert!(
        accounts::get_active_user(inactive.user_id, &db)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        accounts::get_active_user(in_deletion.user_id, &db)
            .await
            .unwrap()
            .is_none()
    );
}
