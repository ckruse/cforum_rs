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

use super::*;

#[test]
fn new_effects_are_empty() {
    assert!(Effects::new().is_empty());
    assert!(!Effects::new().counts_changed(1).is_empty());
}

#[test]
fn users_counts_pages_and_events_are_deduplicated() {
    let event = LiveEvent::UnreadChanged { forum_id: 9 };
    let effects = Effects::new()
        .user_changed(1)
        .user_changed(1)
        .counts_changed_for([2, 3, 2])
        .page(Site::Forum, "/tags")
        .page(Site::Forum, "/tags")
        .notify(event.clone())
        .notify(event.clone());

    assert_eq!(effects.users, vec![1]);
    assert_eq!(effects.counts, vec![2, 3]);
    assert_eq!(effects.pages, vec![(Site::Forum, "/tags".to_owned())]);
    assert_eq!(effects.events, vec![event]);
}

#[test]
fn notifications_are_collected_and_merged() {
    let effects = Effects::new()
        .notification(1, "a", "/n/1")
        .merge(Effects::new().notification(2, "b", "/n/2"));

    let user_ids = effects.notifications.iter().map(|n| n.user_id).collect::<Vec<_>>();
    assert_eq!(user_ids, vec![1, 2]);
    assert!(!Effects::new().notification(1, "a", "/n/1").is_empty());
}

#[test]
fn access_merges_users_and_everyone_wins() {
    let users = Effects::new()
        .access_changed(Affected::Users(vec![1, 2]))
        .access_changed(Affected::Users(vec![2, 3]));

    assert_eq!(users.access, Some(Affected::Users(vec![1, 2, 3])));

    let everyone = users.access_changed(Affected::Everyone);
    assert_eq!(everyone.access, Some(Affected::Everyone));

    let still_everyone = everyone.access_changed(Affected::Users(vec![4]));
    assert_eq!(still_everyone.access, Some(Affected::Everyone));
}

#[test]
fn merge_combines_both_sides() {
    let a = Effects::new().counts_changed(1).page(Site::Forum, "/a");
    let b = Effects::new()
        .counts_changed(1)
        .counts_changed(2)
        .all_pages()
        .access_changed(Affected::Users(vec![5]));

    let merged = a.merge(b);

    assert_eq!(merged.counts, vec![1, 2]);
    assert_eq!(merged.pages, vec![(Site::Forum, "/a".to_owned())]);
    assert!(merged.all_pages);
    assert_eq!(merged.access, Some(Affected::Users(vec![5])));
}
