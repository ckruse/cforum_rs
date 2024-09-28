use pretty_assertions::assert_eq;

use super::*;

fn config(base_url: &str) -> Config {
    Config {
        base_url: base_url.to_owned(),
        ..cf_fixtures::config()
    }
}

#[test]
fn password_reset_mail_url_builds_confirm_link() {
    let cases = [
        ("http://localhost:4001", "http://localhost:4001/passwords/confirm?token=abc"),
        ("http://localhost:4001/", "http://localhost:4001/passwords/confirm?token=abc"),
        ("https://host/forum", "https://host/forum/passwords/confirm?token=abc"),
        ("https://host/forum/", "https://host/forum/passwords/confirm?token=abc"),
    ];

    for (base_url, expected) in cases {
        assert_eq!(expected, password_reset_mail_url(&config(base_url), "abc"), "{base_url}");
    }
}

#[test]
fn password_reset_mail_url_encodes_token() {
    assert_eq!(
        "http://localhost:4001/passwords/confirm?token=a%2Bb%2Fc%3D%26d",
        password_reset_mail_url(&config("http://localhost:4001"), "a+b/c=&d")
    );
}

#[test]
fn confirm_registration_url_builds_confirm_link() {
    let cases = [
        ("http://localhost:4001", "http://localhost:4001/register/confirm?token=abc"),
        ("http://localhost:4001/", "http://localhost:4001/register/confirm?token=abc"),
        ("https://host/forum", "https://host/forum/register/confirm?token=abc"),
        ("https://host/forum/", "https://host/forum/register/confirm?token=abc"),
    ];

    for (base_url, expected) in cases {
        assert_eq!(expected, confirm_registration_url(&config(base_url), "abc"), "{base_url}");
    }
}

#[test]
fn confirm_registration_url_encodes_token() {
    assert_eq!(
        "http://localhost:4001/register/confirm?token=a%2Bb%2Fc%3D%26d",
        confirm_registration_url(&config("http://localhost:4001"), "a+b/c=&d")
    );
}
