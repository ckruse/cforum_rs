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

use jiff_sqlx::DateTime;
use pretty_assertions::assert_eq;

use super::*;

fn mail(owner_id: i64, sender_id: Option<i64>, recipient_id: Option<i64>) -> PrivMessage {
    PrivMessage {
        priv_message_id: 1,
        thread_id: 1,
        sender_name: "Alice".into(),
        sender_id,
        recipient_id,
        recipient_name: "Bob".into(),
        owner_id,
        is_read: false,
        subject: "Hallo".into(),
        body: "Text".into(),
        created_at: DateTime::from(jiff::civil::date(2025, 1, 1).at(0, 0, 0, 0)),
        updated_at: DateTime::from(jiff::civil::date(2025, 1, 1).at(0, 0, 0, 0)),
    }
}

#[test]
fn partner_of_received_mail_is_the_sender() {
    let received = mail(2, Some(1), Some(2));

    assert_eq!("Alice", received.partner_name());
    assert_eq!(Some(1), received.partner_id());
    assert!(received.answerable());
}

#[test]
fn partner_of_sent_mail_is_the_recipient() {
    let sent = mail(1, Some(1), Some(2));

    assert_eq!("Bob", sent.partner_name());
    assert_eq!(Some(2), sent.partner_id());
    assert!(!sent.answerable());
}

#[test]
fn mail_from_deleted_sender_is_not_answerable() {
    assert!(!mail(2, None, Some(2)).answerable());
}

#[test]
fn answer_subject_is_prefixed_once() {
    assert_eq!("RE: Hallo", answer_subject("Hallo"));
    assert_eq!("RE: Hallo", answer_subject("RE: Hallo"));
}
