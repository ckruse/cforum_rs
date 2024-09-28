use askama::Template;
use pretty_assertions::assert_eq;

use super::Txt;

const CONFIRM_URL: &str = "http://localhost:4000/register/confirm?token=abc";
const RESET_URL: &str = "http://localhost:4000/passwords/reset";

fn render(url: Option<&str>, rogue: bool) -> String {
    Txt {
        username: "Regina",
        url,
        rogue,
        reset_url: RESET_URL,
    }
    .render()
    .unwrap()
}

#[test]
fn txt_with_confirmation_link() {
    #[rustfmt::skip]
    let expected = "Hallo Regina!

Sie können Ihr Benutzerkonto über den Link unten bestätigen:

http://localhost:4000/register/confirm?token=abc

Freundliche Grüße,
  SELFHTML";

    assert_eq!(expected, render(Some(CONFIRM_URL), false).trim_end());
}

#[test]
fn txt_for_already_confirmed_account() {
    #[rustfmt::skip]
    let expected = "Hallo Regina!

Ihr Konto ist bereits bestätigt. Wenn Sie das Passwort vergessen haben, können Sie es über den Link unten zurücksetzen:

http://localhost:4000/passwords/reset

Freundliche Grüße,
  SELFHTML";

    assert_eq!(expected, render(None, false).trim_end());
}

#[test]
fn txt_rogue_with_confirmation_link() {
    #[rustfmt::skip]
    let expected = "Hallo Regina!

Jemand hat versucht, ein Benutzerkonto für das SELFHTML Forum mit dieser Email-Adresse zu erstellen.

Wenn Sie das waren, können Sie Ihren existierenden Account über den Link unten bestätigen:

http://localhost:4000/register/confirm?token=abc

Wenn Sie diese Email nicht ausgelöst haben, können Sie sie einfach ignorieren.

Freundliche Grüße,
  SELFHTML";

    assert_eq!(expected, render(Some(CONFIRM_URL), true).trim_end());
}

#[test]
fn txt_rogue_for_confirmed_account() {
    #[rustfmt::skip]
    let expected = "Hallo Regina!

Jemand hat versucht, ein Benutzerkonto für das SELFHTML Forum mit dieser Email-Adresse zu erstellen.

Wenn Sie das Passwort vergessen haben, können Sie es über den Link unten zurücksetzen:

http://localhost:4000/passwords/reset

Wenn Sie diese Email nicht ausgelöst haben, können Sie sie einfach ignorieren.

Freundliche Grüße,
  SELFHTML";

    assert_eq!(expected, render(None, true).trim_end());
}
