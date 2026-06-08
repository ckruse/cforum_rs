use super::*;

fn account(handle: &str, url: &str) -> Option<MastodonAccount> {
    Some(MastodonAccount {
        handle: handle.to_owned(),
        url: url.to_owned(),
    })
}

#[test]
fn parses_handles() {
    let expected = account("@rudi@mastodon.social", "https://mastodon.social/@rudi");

    assert_eq!(expected, parse_mastodon("@rudi@mastodon.social"));
    assert_eq!(expected, parse_mastodon("rudi@mastodon.social"));
    assert_eq!(expected, parse_mastodon("  @rudi@Mastodon.Social "));
}

#[test]
fn parses_profile_urls() {
    let expected = account("@rudi@mastodon.social", "https://mastodon.social/@rudi");

    assert_eq!(expected, parse_mastodon("https://mastodon.social/@rudi"));
    assert_eq!(expected, parse_mastodon("https://mastodon.social/@rudi/"));
    assert_eq!(expected, parse_mastodon("http://mastodon.social/@rudi"));
}

#[test]
fn keeps_dots_and_dashes_in_names() {
    assert_eq!(
        account("@rudi.r_2-x@chaos.social", "https://chaos.social/@rudi.r_2-x"),
        parse_mastodon("@rudi.r_2-x@chaos.social")
    );
}

#[test]
fn rejects_invalid_input() {
    for input in [
        "",
        "rudi",
        "@rudi",
        "@rudi@",
        "@@mastodon.social",
        "@rudi@localhost",
        "@rudi@127.0.0.1",
        "@rudi@a@b.social",
        "@ru di@mastodon.social",
        "@rudi@masto/don.social",
        "@\"><script>@mastodon.social",
        "https://mastodon.social/",
        "https://mastodon.social/rudi",
        "https://mastodon.social/users/rudi",
        "https://mastodon.social/@rudi/123",
        "https://mastodon.social/@rudi?x=1",
        "https://mastodon.social/@rudi#top",
        "https://mastodon.social:8443/@rudi",
        "https://user@mastodon.social/@rudi",
        "ftp://mastodon.social/@rudi",
        "javascript:alert(1)",
    ] {
        assert_eq!(None, parse_mastodon(input), "{input}");
    }
}
