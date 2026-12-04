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

use pretty_assertions::assert_eq;

use super::*;

fn viewer(user_id: Option<i64>) -> Viewer {
    Viewer {
        user_id,
        forum_ids: vec![1, 2],
        counts_unread: false,
    }
}

fn subs(user: Option<i64>, forum: Option<Topic>, threads: Vec<i64>) -> Subscriptions {
    Subscriptions { user, forum, threads }
}

fn message_created(forum_id: i64) -> LiveEvent {
    LiveEvent::MessageCreated {
        forum_id,
        thread_id: 10,
        message_id: 100,
        new_thread: false,
    }
}

fn message_new(topic: &str) -> Action {
    Action::Send(Frame::MessageNew {
        topic: topic.to_owned(),
        thread_id: 10,
        message_id: 100,
        new_thread: false,
    })
}

#[test]
fn user_events_only_reach_their_recipient() {
    let event = LiveEvent::CountsChanged(vec![1, 3].into());

    assert_eq!(actions(&viewer(Some(1)), &subs(Some(1), None, vec![]), &event), vec![Action::Counts]);
    assert_eq!(actions(&viewer(Some(2)), &subs(Some(2), None, vec![]), &event), vec![]);
}

#[test]
fn bundled_notifications_reach_only_their_recipients() {
    let notification = |user_id| cf_domains::live::UserNotification {
        user_id,
        subject: format!("s{user_id}"),
        path: format!("/n/{user_id}"),
    };
    let event = LiveEvent::NotificationsCreated(vec![notification(1), notification(2)].into());

    assert_eq!(
        actions(&viewer(Some(2)), &subs(Some(2), None, vec![]), &event),
        vec![
            Action::Send(Frame::NotificationNew {
                topic: "user:2".to_owned(),
                subject: "s2".to_owned(),
                path: "/n/2".to_owned(),
            }),
            Action::Counts,
        ]
    );
    assert_eq!(actions(&viewer(Some(3)), &subs(Some(3), None, vec![]), &event), vec![]);
    assert_eq!(actions(&viewer(None), &subs(None, None, vec![]), &event), vec![]);
}

#[test]
fn new_messages_only_refresh_unread_counts() {
    let viewer = Viewer {
        counts_unread: true,
        ..viewer(Some(1))
    };

    assert_eq!(actions(&viewer, &subs(Some(1), None, vec![]), &message_created(1)), vec![Action::Unread]);
    assert_eq!(actions(&viewer, &subs(Some(1), None, vec![]), &message_created(3)), vec![]);
    assert_eq!(actions(&viewer, &subs(None, None, vec![]), &message_created(1)), vec![]);
}

#[test]
fn unread_changes_refresh_unread_counts_of_forum_readers() {
    let counting = Viewer {
        counts_unread: true,
        ..viewer(Some(1))
    };

    let event = |forum_id| LiveEvent::UnreadChanged { forum_id };

    assert_eq!(actions(&counting, &subs(Some(1), None, vec![]), &event(1)), vec![Action::Unread]);
    assert_eq!(actions(&counting, &subs(Some(1), None, vec![]), &event(3)), vec![]);
    assert_eq!(actions(&counting, &subs(None, None, vec![]), &event(1)), vec![]);
    assert_eq!(actions(&viewer(Some(1)), &subs(Some(1), None, vec![]), &event(1)), vec![]);
}

#[test]
fn pending_counts_keep_deadline_and_merge_flags() {
    let now = Instant::now();
    let delay = Duration::from_secs(3);

    let first = merge_pending(None, now, delay, false, true);
    assert_eq!(
        first,
        PendingCounts {
            deadline: now + delay,
            infos: false,
            unread: true
        }
    );

    let merged = merge_pending(Some(first), now + Duration::from_secs(2), delay, true, false);
    assert_eq!(
        merged,
        PendingCounts {
            deadline: now + delay,
            infos: true,
            unread: true
        }
    );
}

#[test]
fn forum_topics_only_receive_visible_forums() {
    let all = subs(None, Some(Topic::AllForums), vec![]);
    let single = subs(None, Some(Topic::Forum(2)), vec![]);

    assert_eq!(actions(&viewer(None), &all, &message_created(1)), vec![message_new("forum:all")]);
    assert_eq!(actions(&viewer(None), &all, &message_created(3)), vec![]);
    assert_eq!(actions(&viewer(None), &single, &message_created(2)), vec![message_new("forum:2")]);
    assert_eq!(actions(&viewer(None), &single, &message_created(1)), vec![]);
}

#[test]
fn scores_reach_forum_and_thread_topics() {
    let event = LiveEvent::MessageScored {
        forum_id: 1,
        thread_id: 10,
        message_id: 100,
        upvotes: 3,
        downvotes: 1,
    };

    let topics = actions(&viewer(None), &subs(None, Some(Topic::Forum(1)), vec![10]), &event)
        .into_iter()
        .map(|action| match action {
            Action::Send(Frame::MessageScored { topic, score, .. }) => (topic, score),
            other => panic!("unexpected action {other:?}"),
        })
        .collect::<Vec<_>>();

    assert_eq!(
        topics,
        vec![
            ("forum:1".to_owned(), "+2".to_owned()),
            ("thread:10".to_owned(), "+2".to_owned())
        ]
    );
}

#[test]
fn access_changes_close_affected_connections_only() {
    let users = LiveEvent::AccessChanged {
        affected: Affected::Users(vec![1]),
        generation: 1,
    };
    let everyone = LiveEvent::AccessChanged {
        affected: Affected::Everyone,
        generation: 2,
    };
    let none = Subscriptions::default();

    assert_eq!(actions(&viewer(Some(1)), &none, &users), vec![Action::Close]);
    assert_eq!(actions(&viewer(Some(2)), &none, &users), vec![]);
    assert_eq!(actions(&viewer(None), &none, &users), vec![]);
    assert_eq!(actions(&viewer(None), &none, &everyone), vec![Action::Close]);
}

#[test]
fn lag_resyncs_unless_access_changed_meanwhile() {
    assert_eq!(lag_action(3, 3), LagAction::Resync);
    assert_eq!(lag_action(3, 4), LagAction::Close);
}

#[test]
fn thread_changes_revalidate_subscribed_threads_only() {
    let changed = |thread_id, revalidate| LiveEvent::ThreadChanged {
        forum_id: 1,
        thread_id,
        revalidate,
    };
    let subscribed = subs(None, None, vec![10]);

    assert_eq!(revalidated_thread(&subscribed, &changed(10, true)), Some(10));
    assert_eq!(revalidated_thread(&subscribed, &changed(10, false)), None);
    assert_eq!(revalidated_thread(&subscribed, &changed(11, true)), None);
    assert_eq!(revalidated_thread(&subscribed, &message_created(1)), None);
}

#[test]
fn read_threads_reach_only_the_readers_forum_topic() {
    let event = LiveEvent::ThreadRead {
        user_id: 1,
        forum_id: 1,
        thread_id: 10,
    };
    let read = Action::Send(Frame::ThreadRead {
        topic: "forum:all".to_owned(),
        thread_id: 10,
    });

    assert_eq!(actions(&viewer(Some(1)), &subs(Some(1), Some(Topic::AllForums), vec![10]), &event), vec![read]);
    assert_eq!(actions(&viewer(Some(2)), &subs(Some(2), Some(Topic::AllForums), vec![]), &event), vec![]);
}
