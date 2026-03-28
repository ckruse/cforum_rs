use cf_core::config::Config;
use url::Url;

use crate::messages::Message;
use crate::settings::Options;

pub fn mail_html(config: &Config, settings: &Options, message: &Message) -> String {
    let mentions = message
        .flags
        .mentions
        .iter()
        .map(|(name, user_id, _)| cf_markdown::Mention {
            name,
            user_id: *user_id,
            classes: "",
            status: "",
        })
        .collect::<Vec<_>>();

    cf_markdown::render(&message.content, &settings_markdown_config(config, settings), Some("mail"), &mentions)
}

pub fn settings_markdown_config(config: &Config, settings: &Options) -> cf_markdown::Config {
    let base = Url::parse(&config.base_url).unwrap_or_else(|_| Url::parse("http://localhost/").unwrap());

    cf_markdown::Config {
        follow_allowlist: cf_markdown::allowlist(settings.links_white_list.as_deref().unwrap_or_default()),
        link_target_blank: settings.target_blank_for_posting_links == Some(true),
        base,
        html: false,
        header_start_index: 3,
    }
}
