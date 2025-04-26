use cf_domains::badges::Badge;

use crate::middlewares::context::Ctx;
use crate::views::message::markdown_config;

pub fn description_html(ctx: &Ctx, badge: &Badge) -> Option<String> {
    let text = badge.description.as_deref().map(str::trim).unwrap_or_default();

    if text.is_empty() {
        return None;
    }

    let config = cf_markdown::Config {
        header_start_index: 2,
        ..markdown_config(ctx)
    };
    let doc_id = format!("b-{}", badge.badge_id);

    Some(cf_markdown::render(text, &config, Some(&doc_id), &[]))
}
