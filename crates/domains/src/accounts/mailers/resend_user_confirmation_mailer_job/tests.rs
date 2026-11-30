/* Copyright 2026 Christian Kruse
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU Affero General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU Affero General Public License for more details.
 *
 * You should have received a copy of the GNU Affero General Public License
 * along with this program.  If not, see <https://www.gnu.org/licenses/>.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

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

Jemand hat versucht, ein Benutzerkonto für das SELFHTML-Forum mit dieser E-Mail-Adresse zu erstellen.

Wenn Sie das waren, können Sie Ihren existierenden Account über den Link unten bestätigen:

http://localhost:4000/register/confirm?token=abc

Wenn Sie diese E-Mail nicht ausgelöst haben, können Sie sie einfach ignorieren.

Freundliche Grüße,
  SELFHTML";

    assert_eq!(expected, render(Some(CONFIRM_URL), true).trim_end());
}
