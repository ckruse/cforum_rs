use cf_core::CoreError;
use cf_domains::search::sections::{self, SectionData, SectionType};
use cf_fixtures::{ForumBuilder, SearchDocumentBuilder, SearchSectionBuilder, UserBuilder};
use pretty_assertions::assert_eq;
use sqlx::PgPool;

fn forum_data(name: &str, forum_id: i64) -> SectionData {
    SectionData {
        name: name.to_owned(),
        position: "3".to_owned(),
        section_type: "forum".to_owned(),
        forum_id: forum_id.to_string(),
        active_by_default: true,
    }
}

fn cites_data(name: &str) -> SectionData {
    SectionData {
        name: name.to_owned(),
        position: "1".to_owned(),
        section_type: "cites".to_owned(),
        forum_id: String::new(),
        active_by_default: false,
    }
}

fn field_errors(err: CoreError, field: &str) -> Vec<String> {
    let CoreError::Validation(errors) = err else {
        panic!("expected validation error, got {err:?}");
    };

    errors.get(field).into_iter().map(str::to_owned).collect()
}

async fn audit_acts(db: &PgPool, search_section_id: i32) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT act FROM auditing WHERE relation = 'search_sections' AND relid = $1 ORDER BY auditing_id",
    )
    .bind(i64::from(search_section_id))
    .fetch_all(db)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn create_section_stores_values_and_audits(db: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&db).await;
    let forum = ForumBuilder::new().create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    let section = sections::create_section(&forum_data(" SELFHTML ", forum.forum_id), admin.user_id, &mut conn)
        .await
        .unwrap();

    assert_eq!("SELFHTML", section.name);
    assert_eq!(3, section.position);
    assert_eq!(SectionType::Forum, section.section_type);
    assert_eq!(Some(forum.forum_id), section.forum_id);
    assert!(section.active_by_default);
    assert_eq!(vec!["create".to_owned()], audit_acts(&db, section.search_section_id).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn create_section_validates_name_position_and_type(db: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&db).await;
    SearchSectionBuilder::new().name("Vergeben").create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    let input = SectionData {
        name: "vergeben".to_owned(),
        position: "eins".to_owned(),
        section_type: "blog".to_owned(),
        ..SectionData::default()
    };

    let CoreError::Validation(errors) = sections::create_section(&input, admin.user_id, &mut conn)
        .await
        .unwrap_err()
    else {
        panic!("expected validation error");
    };

    assert_eq!(vec!["Es gibt bereits einen Suchbereich mit diesem Namen!"], errors.get("name"));
    assert_eq!(vec!["Bitte geben Sie eine ganze Zahl als Position an!"], errors.get("position"));
    assert_eq!(vec!["Bitte wählen Sie eine gültige Art aus!"], errors.get("section_type"));
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn forum_sections_need_a_free_existing_forum(db: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&db).await;
    let forum = ForumBuilder::new().create(&db).await;
    let deleting = ForumBuilder::new().in_deletion(true).create(&db).await;
    SearchSectionBuilder::new().forum(&forum).create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    let mut missing = forum_data("Ohne", 0);
    missing.forum_id = String::new();

    let err = sections::create_section(&missing, admin.user_id, &mut conn)
        .await
        .unwrap_err();
    assert_eq!(vec!["Bitte wählen Sie ein Forum aus!".to_owned()], field_errors(err, "forum_id"));

    let err = sections::create_section(&forum_data("Weg", deleting.forum_id), admin.user_id, &mut conn)
        .await
        .unwrap_err();
    assert_eq!(vec!["Bitte wählen Sie ein gültiges Forum aus!".to_owned()], field_errors(err, "forum_id"));

    let err = sections::create_section(&forum_data("Doppelt", forum.forum_id), admin.user_id, &mut conn)
        .await
        .unwrap_err();
    assert_eq!(
        vec!["Für dieses Forum gibt es bereits einen Suchbereich!".to_owned()],
        field_errors(err, "forum_id")
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn cites_sections_ignore_the_forum_and_are_unique(db: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&db).await;
    let forum = ForumBuilder::new().create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    let mut input = cites_data("Zitate");
    input.forum_id = forum.forum_id.to_string();

    let section = sections::create_section(&input, admin.user_id, &mut conn)
        .await
        .unwrap();

    assert_eq!(SectionType::Cites, section.section_type);
    assert_eq!(None, section.forum_id);

    let err = sections::create_section(&cites_data("Noch mehr Zitate"), admin.user_id, &mut conn)
        .await
        .unwrap_err();
    assert_eq!(
        vec!["Es gibt bereits einen Suchbereich für Zitate!".to_owned()],
        field_errors(err, "section_type")
    );
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn update_section_changes_values_and_audits(db: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&db).await;
    let old = ForumBuilder::new().create(&db).await;
    let new = ForumBuilder::new().create(&db).await;
    let section = SearchSectionBuilder::new().forum(&old).name("Alt").create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    let updated = sections::update_section(
        section.search_section_id,
        &forum_data("Neu", new.forum_id),
        admin.user_id,
        &mut conn,
    )
    .await
    .unwrap()
    .unwrap();

    assert_eq!("Neu", updated.name);
    assert_eq!(Some(new.forum_id), updated.forum_id);
    assert!(updated.active_by_default);
    assert_eq!(vec!["update".to_owned()], audit_acts(&db, section.search_section_id).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn update_section_keeps_type_and_forum_once_documents_exist(db: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&db).await;
    let old = ForumBuilder::new().create(&db).await;
    let section = SearchSectionBuilder::new().forum(&old).name("Alt").create(&db).await;
    SearchDocumentBuilder::new().section(&section).create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    let updated = sections::update_section(section.search_section_id, &cites_data("Neu"), admin.user_id, &mut conn)
        .await
        .unwrap()
        .unwrap();

    assert_eq!("Neu", updated.name);
    assert_eq!(1, updated.position);
    assert_eq!(SectionType::Forum, updated.section_type);
    assert_eq!(Some(old.forum_id), updated.forum_id);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn delete_section_removes_documents_and_audits(db: PgPool) {
    let admin = UserBuilder::new().admin(true).create(&db).await;
    let section = SearchSectionBuilder::new().create(&db).await;
    let other = SearchSectionBuilder::new().create(&db).await;
    SearchDocumentBuilder::new().section(&section).create(&db).await;
    SearchDocumentBuilder::new().section(&other).create(&db).await;
    let mut conn = db.acquire().await.unwrap();

    sections::delete_section(section.search_section_id, admin.user_id, &mut conn)
        .await
        .unwrap()
        .unwrap();

    assert!(sections::get_section(section.search_section_id, &db).await.unwrap().is_none());
    assert_eq!(0, sections::section_document_count(section.search_section_id, &db).await.unwrap());
    assert_eq!(1, sections::section_document_count(other.search_section_id, &db).await.unwrap());
    assert_eq!(vec!["destroy".to_owned()], audit_acts(&db, section.search_section_id).await);
}

#[sqlx::test(migrator = "cf_fixtures::MIGRATOR")]
async fn list_admin_sections_orders_by_position_with_counts(db: PgPool) {
    let forum = ForumBuilder::new().name("SELFHTML").create(&db).await;
    let second = SearchSectionBuilder::new().forum(&forum).position(2).create(&db).await;
    let first = SearchSectionBuilder::new().cites().position(1).create(&db).await;
    SearchDocumentBuilder::new().section(&second).create(&db).await;

    let listed = sections::list_admin_sections(&db).await.unwrap();
    let rows = listed
        .iter()
        .map(|section| (section.search_section_id, section.forum_name.clone(), section.documents))
        .collect::<Vec<_>>();

    assert_eq!(
        vec![
            (first.search_section_id, None, 0),
            (second.search_section_id, Some("SELFHTML".to_owned()), 1),
        ],
        rows
    );
    assert_eq!(3, sections::next_position(&db).await.unwrap());
}
