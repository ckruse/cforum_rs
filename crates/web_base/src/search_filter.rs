use std::sync::Arc;

use cf_domains::AppState;
use cf_domains::search::finder::Filter;
use cf_domains::search::query;
use cf_domains::search::sections::{self, SearchSection};
use serde::Deserialize;

use crate::middlewares::context::Ctx;

pub const TERM: &str = "search[term]";

#[derive(Debug, Default, Deserialize)]
pub struct ListSearchParams {
    #[serde(rename = "search[term]", default)]
    pub term: String,
}

pub fn visible_sections(state: &AppState, ctx: &Ctx) -> Vec<Arc<SearchSection>> {
    sections::visible_sections(&state.search_sections(), &ctx.visible_forums)
}

pub fn list_filter(state: &AppState, ctx: &Ctx, term: &str) -> Option<Filter> {
    let term = term.trim();

    if term.is_empty() {
        return None;
    }

    Some(Filter {
        query: query::parse(term),
        sections: sections::forum_section_ids(&visible_sections(state, ctx)),
        start: None,
        end: None,
    })
}
