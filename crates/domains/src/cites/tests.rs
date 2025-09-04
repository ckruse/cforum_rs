use cf_core::config::Config;
use pretty_assertions::assert_eq;

use super::*;

fn config() -> Config {
    Config {
        base_url: "https://forum.example.org/".to_owned(),
        ..cf_fixtures::config()
    }
}

#[test]
fn message_id_from_url_recognizes_message_urls_of_this_forum_only() {
    let config = config();

    assert_eq!(
        message_id_from_url(&config, "https://forum.example.org/html/2024/nov/23/ein-thread/4711#m4711"),
        Some(4711)
    );
    assert_eq!(message_id_from_url(&config, "https://forum.example.org/html/2024/nov/23/ein-thread"), None);
    assert_eq!(message_id_from_url(&config, "https://example.org/html/2024/nov/23/ein-thread/4711"), None);
}
