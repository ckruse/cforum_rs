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

use lettre::Address;
use pretty_assertions::assert_eq;

use super::*;

const SENDER: &str = "forum@example.org";

fn mail(to_email: &str, bcc_sender: bool) -> Mail {
    Mail {
        to_name: "Luke".to_owned(),
        to_email: to_email.to_owned(),
        bcc_sender,
        subject: "Hallo".to_owned(),
        text: "plain body".to_owned(),
        html: "<p>html body</p>".to_owned(),
    }
}

fn address(addr: &str) -> Address {
    addr.parse().unwrap()
}

#[test]
fn compose_builds_multipart_mail() {
    let cases = [
        (false, vec![address("luke@example.org")]),
        (true, vec![address("luke@example.org"), address(SENDER)]),
    ];

    for (bcc_sender, recipients) in cases {
        let message = compose(SENDER, &mail("luke@example.org", bcc_sender)).unwrap();
        let formatted = String::from_utf8(message.formatted()).unwrap();

        assert_eq!(Some(&address(SENDER)), message.envelope().from());
        assert_eq!(recipients.as_slice(), message.envelope().to(), "bcc_sender: {bcc_sender}");

        for expected in [
            "From: \"SELFHTML Forum\" <forum@example.org>",
            "To: Luke <luke@example.org>",
            "Subject: Hallo",
            "multipart/alternative",
            "plain body",
            "<p>html body</p>",
        ] {
            assert!(formatted.contains(expected), "missing {expected:?} in:\n{formatted}");
        }
    }
}

#[test]
fn compose_rejects_invalid_addresses() {
    assert!(compose("not an address", &mail("luke@example.org", false)).is_err());
    assert!(compose(SENDER, &mail("not an address", false)).is_err());
}

#[test]
fn invalid_addresses_are_permanent_errors() {
    let error = compose(SENDER, &mail("not an address", false)).unwrap_err();

    assert!(error.is_permanent(), "{error}");
}

#[tokio::test]
async fn memory_outbox_collects_sent_mails() {
    let outbox = Outbox::new(&MailConfig {
        sender: SENDER.to_owned(),
        transport: MailTransport::Memory,
    })
    .unwrap();

    outbox.send(mail("luke@example.org", false)).await.unwrap();
    assert!(outbox.send(mail("not an address", false)).await.is_err());

    assert_eq!(vec![mail("luke@example.org", false)], outbox.sent());
}
