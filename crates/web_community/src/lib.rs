use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::routing::{get, post};
use cf_domains::AppState;
use cf_web_base::{
    assets, error, helpers, message_input, middlewares, page_cache, paths, return_url, search_filter, spam,
    thread_queries, view_options, views,
};

mod api;
mod badges;
mod cites;
mod help;
mod images;
mod mails;
mod notifications;
mod portal;
mod search;
mod tags;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(portal::index))
        .route("/notifications", get(notifications::index))
        .route("/notifications/batch", post(notifications::batch))
        .route("/notifications/{id}", get(notifications::show))
        .route("/notifications/{id}/unread", post(notifications::unread))
        .route("/notifications/{id}/delete", post(notifications::delete))
        .nest(
            "/api",
            Router::new()
                .route("/users", get(api::users))
                .route("/preview", post(api::preview))
                .route("/tags", get(api::tags))
                .route("/cites/{id}/vote", post(api::vote_cite))
                .route("/images", post(api::upload_image).layer(DefaultBodyLimit::max(cf_domains::media::BODY_LIMIT))),
        )
        .route("/images", get(images::index))
        .route("/images/{filename}", get(images::show))
        .route("/images/{id}/details", get(images::details))
        .route("/images/{id}/delete", get(images::delete_confirm).post(images::delete))
        .route("/mails", get(mails::index).post(mails::create))
        .route("/mails/new", get(mails::new))
        .route("/mails/{thread_id}", get(mails::show))
        .route("/mails/{thread_id}/delete", post(mails::delete_thread))
        .route("/mails/{thread_id}/{id}/unread", post(mails::unread))
        .route("/mails/{thread_id}/{id}/delete", post(mails::delete))
        .route("/help", get(help::index))
        .route("/search", get(search::index))
        .route("/badges", get(badges::index))
        .route("/badges/{slug}", get(badges::show))
        .nest(
            "/tags",
            Router::new()
                .route("/", get(tags::index).post(tags::create))
                .route("/new", get(tags::new))
                .route("/{name}", get(tags::show))
                .route("/{name}/delete", post(tags::delete))
                .route("/{name}/merge", get(tags::edit_merge).post(tags::merge))
                .route("/{name}/edit", get(tags::edit).post(tags::update))
                .route("/{name}/feed.atom", get(tags::feed))
                .route("/{name}/synonyms/new", get(tags::new_synonym).post(tags::create_synonym))
                .route("/{name}/synonyms/{id}/edit", get(tags::edit_synonym).post(tags::update_synonym))
                .route("/{name}/synonyms/{id}/delete", post(tags::delete_synonym)),
        )
        .nest(
            "/cites",
            Router::new()
                .route("/", get(cites::index).post(cites::create))
                .route("/new", get(cites::new))
                .route("/voting", get(cites::index_voting))
                .route("/{id}", get(cites::show).post(cites::update))
                .route("/{id}/edit", get(cites::edit))
                .route("/{id}/vote", post(cites::vote))
                .route("/{id}/delete", get(cites::delete_confirm).post(cites::delete)),
        )
}
