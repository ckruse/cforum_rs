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

use cf_core::config::PushConfig;
use jiff::SignedDuration;
use pretty_assertions::assert_eq;

use super::*;

const P256DH: &str = "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4";
const AUTH: &str = "BTBZMqHH6r4Tts7J_aSIgg";

#[test]
fn maps_push_service_status_codes() {
    assert_eq!(Outcome::Delivered, outcome(201, None));
    assert_eq!(Outcome::Gone, outcome(404, None));
    assert_eq!(Outcome::Gone, outcome(410, None));
    assert_eq!(Outcome::Rejected, outcome(400, None));
    assert_eq!(Outcome::Rejected, outcome(403, None));
    assert_eq!(Outcome::Rejected, outcome(413, None));
    assert_eq!(Outcome::Retry, outcome(500, None));
    assert_eq!(Outcome::Retry, outcome(429, Some("soon")));
    assert_eq!(Outcome::RetryIn(SignedDuration::from_secs(120)), outcome(429, Some("120")));
    assert_eq!(Outcome::RetryIn(SignedDuration::from_secs(30)), outcome(503, Some(" 30 ")));
}

#[test]
fn validates_subscriptions() {
    let endpoint = "https://fcm.googleapis.com/fcm/send/abc";

    assert_eq!(Ok(()), validate(endpoint, P256DH, AUTH));
    assert_eq!(Ok(()), validate(endpoint, P256DH, &format!("{AUTH}==")));
    assert_eq!(Err(InvalidSubscription::Endpoint), validate("http://fcm.googleapis.com/x", P256DH, AUTH));
    assert_eq!(Err(InvalidSubscription::Endpoint), validate("kein url", P256DH, AUTH));
    assert_eq!(Err(InvalidSubscription::Keys), validate(endpoint, AUTH, AUTH));
    assert_eq!(Err(InvalidSubscription::Keys), validate(endpoint, P256DH, "!!"));
}

#[test]
fn accepts_only_known_push_services() {
    let accepted = [
        "https://fcm.googleapis.com/fcm/send/abc",
        "https://updates.push.services.mozilla.com/wpush/v2/abc",
        "https://web.push.apple.com/abc",
        "https://wns2-par02p.notify.windows.com/w/?token=abc",
        "https://FCM.googleapis.com/fcm/send/abc",
    ];

    for endpoint in accepted {
        assert_eq!(Ok(()), validate(endpoint, P256DH, AUTH), "{endpoint}");
    }

    let rejected = [
        "https://push.example.org/send/abc",
        "https://xfcm.googleapis.com/fcm/send/abc",
        "https://fcm.googleapis.com.attacker.org/abc",
        "https://evilpush.apple.com/abc",
        "https://push.apple.com/abc",
        "https://fcm.googleapis.com:8443/fcm/send/abc",
        "https://user:pw@fcm.googleapis.com/fcm/send/abc",
        "https://127.0.0.1/abc",
        "https://[::1]/abc",
    ];

    for endpoint in rejected {
        assert_eq!(Err(InvalidSubscription::Endpoint), validate(endpoint, P256DH, AUTH), "{endpoint}");
    }
}

#[test]
fn generated_keys_round_trip() {
    let keys = generate_keys();

    let push = Push::from_config(&PushConfig {
        vapid_private_key: keys.private_key,
        vapid_subject: "mailto:forum@example.org".to_owned(),
    });

    assert_eq!(Some(keys.public_key.as_str()), push.as_ref().ok().map(Push::public_key));
    assert_eq!(87, keys.public_key.len());
}
