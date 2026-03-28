use cf_domains::messages::rendering::settings_markdown_config;

use crate::middlewares::context::Ctx;

pub fn motds_html(ctx: &Ctx) -> Vec<String> {
    let mut config = settings_markdown_config(&ctx.config, &ctx.settings);
    config.header_start_index = 2;

    ctx.motds
        .iter()
        .enumerate()
        .map(|(i, motd)| cf_markdown::render(motd, &config, Some(&format!("motd-{i}")), &[]))
        .collect()
}
