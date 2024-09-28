use askama::Template;
use pretty_assertions::assert_eq;

use super::Txt;

#[test]
fn txt_with_confirmation_link() {
    #[rustfmt::skip]
    let expected = "Hallo Regina!

Sie können Ihr Benutzerkonto über den Link unten bestätigen:

http://localhost:4000/register/confirm?token=abc

Freundliche Grüße,
  SELFHTML";

    let txt = Txt {
        username: "Regina",
        url: "http://localhost:4000/register/confirm?token=abc",
    }
    .render()
    .unwrap();

    assert_eq!(expected, txt.trim_end());
}
