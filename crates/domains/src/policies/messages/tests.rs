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

use cf_core::CoreError;
use jiff::Timestamp;
use jiff::civil::date;
use jiff::tz::TimeZone;
use jiff_sqlx::ToSqlx;

use super::*;
use crate::accounts::SessionUser;
use crate::groups::AccessLevel;
use crate::messages::{Flags, MessageFormat};
use crate::threads;

const OWNER: i64 = 1;
const OTHER: i64 = 2;
const UUID: &str = "2a4b5c6d-0000-4000-8000-000000000001";

fn now() -> Timestamp {
    "2024-01-01T12:05:00Z".parse().unwrap()
}

fn forum() -> Forum {
    let ts = now().to_zoned_datetime(TimeZone::UTC).datetime().to_sqlx();

    Forum {
        forum_id: 1,
        slug: "self".to_owned(),
        short_name: "self".to_owned(),
        name: "SELFHTML".to_owned(),
        description: None,
        keywords: None,
        guest_access: AccessLevel::Write,
        user_access: AccessLevel::Write,
        position: 0,
        active: true,
        visible: true,
        r#type: ForumType::Forum,
        created_at: ts,
        updated_at: ts,
        in_deletion: false,
        host: None,
    }
}

fn message(message_id: i64, parent_id: Option<i64>, user_id: Option<i64>) -> Message {
    let created_at = date(2024, 1, 1).at(12, 0, 0, 0).into();

    Message {
        message_id,
        thread_id: 1,
        forum_id: 1,
        parent_id,
        user_id,
        mid: None,
        upvotes: 0,
        downvotes: 0,
        draft: false,
        deleted: false,
        format: MessageFormat::Markdown,
        flags: sqlx::types::Json(Flags::default()),
        created_at,
        updated_at: created_at,
        author: "Author".to_owned(),
        uuid: None,
        ip: None,
        email: None,
        homepage: None,
        problematic_site: None,
        subject: "Subject".to_owned(),
        content: String::new(),
        editor_id: None,
        edit_author: None,
        thumbnail: None,
        thumbnail_alt: None,
        excerpt: None,
        is_read: false,
        is_subscribed: false,
        is_interesting: false,
        own_vote: None,
        user: None,
        tags: vec![],
    }
}

fn thread(messages: Vec<Message>) -> Thread {
    let ts = now().to_zoned_datetime(TimeZone::UTC).datetime().to_sqlx();

    Thread {
        thread_id: 1,
        forum_id: 1,
        tid: None,
        message_id: 1,
        slug: "/2024/jan/1/subject".to_owned(),
        archived: false,
        deleted: false,
        sticky: false,
        flags: sqlx::types::Json(threads::Flags::default()),
        created_at: ts,
        updated_at: ts,
        latest_message: ts,
        open_state: None,
        is_invisible: false,
        messages,
    }
}

fn discussion() -> Thread {
    thread(vec![message(1, None, Some(OWNER)), message(2, Some(1), Some(OTHER))])
}

fn user(user_id: i64, badges: &[BadgeType]) -> SessionUser {
    let ts = now().to_zoned_datetime(TimeZone::UTC).datetime().to_sqlx();

    SessionUser {
        user_id,
        username: format!("user{user_id}"),
        email: None,
        admin: false,
        active: true,
        created_at: ts,
        updated_at: ts,
        avatar_file_name: None,
        avatar_content_type: None,
        avatar_file_size: None,
        avatar_updated_at: None,
        score: 10,
        activity: 0,
        last_visit: None,
        session_version: 1,
        unconfirmed: false,
        badges: badges.to_vec(),
        global_moderator: badges.contains(&BadgeType::ModeratorTools),
        permissions: Vec::new(),
        settings: None,
    }
}

fn admin() -> SessionUser {
    SessionUser {
        admin: true,
        ..user(99, &[])
    }
}

fn signed_in(user: &SessionUser) -> Actor<'_> {
    Actor::new(Some(user), None)
}

fn may_edit(actor: Actor<'_>, forum: &Forum, thread: &Thread, message_id: i64, settings: &Options) -> bool {
    let message = thread.messages.iter().find(|m| m.message_id == message_id).unwrap();

    EditMessage::new(actor, forum, thread, message, settings)
        .now(now())
        .allowed()
}

fn may_edit_article(actor: Actor<'_>, forum: &Forum, thread: &Thread, message_id: i64) -> bool {
    let message = thread.messages.iter().find(|m| m.message_id == message_id).unwrap();

    EditArticle::new(actor, forum, thread, message).allowed()
}

fn may_vote(actor: Actor<'_>, thread: &Thread, message_id: i64, vote_type: VoteType) -> bool {
    let message = thread.messages.iter().find(|m| m.message_id == message_id).unwrap();

    VoteMessage::new(actor, &forum(), thread, message, vote_type).allowed()
}

fn may_retag(actor: Actor<'_>, thread: &Thread, message_id: i64) -> bool {
    let message = thread.messages.iter().find(|m| m.message_id == message_id).unwrap();

    RetagMessage::new(actor, &forum(), thread, message, &Options::default())
        .now(now())
        .allowed()
}

fn may_accept(actor: Actor<'_>, thread: &Thread, message_id: i64) -> bool {
    let message = thread.messages.iter().find(|m| m.message_id == message_id).unwrap();

    AcceptMessage::new(actor, &forum(), thread, message).allowed()
}

#[test]
fn is_open_is_false_for_deleted_and_closed_messages() {
    let mut deleted = message(1, None, None);
    deleted.deleted = true;

    let mut closed = message(1, None, None);
    closed.flags.no_answer = true;

    let mut reopened = message(1, None, None);
    reopened.flags.no_answer = true;
    reopened.flags.no_answer_admin = Some(false);

    assert!(message(1, None, None).is_open());
    assert!(!deleted.is_open());
    assert!(!closed.is_open());
    assert!(reopened.is_open());
}

#[test]
fn anonymous_users_answer_in_writable_forums() {
    let forum = forum();
    let thread = discussion();

    assert!(AnswerMessage::new(Actor::default(), &forum, &thread, &thread.messages[0]).allowed());
}

#[test]
fn nobody_answers_closed_archived_or_inactive() {
    let user = admin();
    let actor = signed_in(&user);
    let forum = forum();

    let mut closed = discussion();
    closed.messages[0].flags.no_answer = true;
    assert!(!AnswerMessage::new(actor, &forum, &closed, &closed.messages[0]).allowed());

    let mut archived = discussion();
    archived.archived = true;
    assert!(!AnswerMessage::new(actor, &forum, &archived, &archived.messages[0]).allowed());

    let inactive = Forum {
        active: false,
        ..forum.clone()
    };
    let thread = discussion();
    assert!(!AnswerMessage::new(actor, &inactive, &thread, &thread.messages[0]).allowed());
}

#[test]
fn answering_needs_answer_access() {
    let forum = Forum {
        guest_access: AccessLevel::Read,
        user_access: AccessLevel::Read,
        ..forum()
    };
    let thread = discussion();

    assert!(!AnswerMessage::new(Actor::default(), &forum, &thread, &thread.messages[0]).allowed());
}

#[test]
fn owners_edit_young_unanswered_messages() {
    let owner = user(OTHER, &[]);
    let stranger = user(3, &[]);
    let thread = discussion();
    let settings = Options::default();

    assert!(may_edit(signed_in(&owner), &forum(), &thread, 2, &settings));
    assert!(!may_edit(signed_in(&stranger), &forum(), &thread, 2, &settings));
    assert!(!may_edit(Actor::default(), &forum(), &thread, 2, &settings));
}

#[test]
fn anonymous_owners_edit_by_uuid() {
    let mut thread = discussion();
    thread.messages[1].user_id = None;
    thread.messages[1].uuid = Some(UUID.to_owned());
    let settings = Options::default();

    assert!(may_edit(Actor::new(None, Some(UUID)), &forum(), &thread, 2, &settings));
    assert!(!may_edit(Actor::new(None, Some("other")), &forum(), &thread, 2, &settings));
}

#[test]
fn empty_uuids_own_nothing() {
    let mut message = message(1, None, None);
    message.uuid = Some(String::new());

    assert!(!Actor::new(None, Some("")).owns(&message));
}

#[test]
fn editing_ends_with_age_answers_or_closing() {
    let owner = user(OWNER, &[]);
    let settings = Options::default();

    let mut old = thread(vec![message(1, None, Some(OWNER))]);
    old.messages[0].created_at = date(2024, 1, 1).at(11, 50, 0, 0).into();
    assert!(!may_edit(signed_in(&owner), &forum(), &old, 1, &settings));

    let answered = discussion();
    assert!(!may_edit(signed_in(&owner), &forum(), &answered, 1, &settings));

    let mut closed = thread(vec![message(1, None, Some(OWNER))]);
    closed.messages[0].flags.no_answer = true;
    assert!(!may_edit(signed_in(&owner), &forum(), &closed, 1, &settings));
}

#[test]
fn editing_settings_are_respected() {
    let owner = user(OWNER, &[]);
    let answered = discussion();

    let until_answer_off = Options {
        edit_until_has_answer: Some(false),
        ..Options::default()
    };
    assert!(may_edit(signed_in(&owner), &forum(), &answered, 1, &until_answer_off));

    let disabled = Options {
        editing_enabled: Some(false),
        ..Options::default()
    };
    let single = thread(vec![message(1, None, Some(OWNER))]);
    assert!(!may_edit(signed_in(&owner), &forum(), &single, 1, &disabled));

    let longer = Options {
        max_editable_age: Some(3),
        ..Options::default()
    };
    assert!(!may_edit(signed_in(&owner), &forum(), &single, 1, &longer));
}

#[test]
fn edit_badges_allow_editing_foreign_messages() {
    let answer_editor = user(3, &[BadgeType::EditAnswer]);
    let question_editor = user(3, &[BadgeType::EditQuestion]);
    let settings = Options::default();
    let thread = thread(vec![message(1, None, Some(OWNER)), message(2, Some(1), Some(OTHER))]);
    let single = self::thread(vec![message(1, None, Some(OWNER))]);

    assert!(may_edit(signed_in(&answer_editor), &forum(), &thread, 2, &settings));
    assert!(may_edit(signed_in(&answer_editor), &forum(), &single, 1, &settings));
    assert!(may_edit(signed_in(&question_editor), &forum(), &single, 1, &settings));
    assert!(!may_edit(signed_in(&question_editor), &forum(), &thread, 2, &settings));
}

#[test]
fn moderators_always_edit_in_active_forums() {
    let moderator = user(3, &[BadgeType::ModeratorTools]);
    let mut thread = discussion();
    thread.messages[0].created_at = date(2023, 1, 1).at(0, 0, 0, 0).into();

    assert!(may_edit(signed_in(&moderator), &forum(), &thread, 1, &Options::default()));
}

#[test]
fn only_admins_edit_archived_or_inactive() {
    let moderator = user(3, &[BadgeType::ModeratorTools]);
    let admin = admin();
    let settings = Options::default();

    let mut archived = discussion();
    archived.archived = true;
    assert!(!may_edit(signed_in(&moderator), &forum(), &archived, 2, &settings));
    assert!(may_edit(signed_in(&admin), &forum(), &archived, 2, &settings));

    let inactive = Forum {
        active: false,
        ..forum()
    };
    let thread = discussion();
    assert!(!may_edit(signed_in(&moderator), &inactive, &thread, 2, &settings));
    assert!(may_edit(signed_in(&admin), &inactive, &thread, 2, &settings));
}

#[test]
fn blog_articles_are_not_edited_here() {
    let admin = admin();
    let blog = Forum {
        r#type: ForumType::Blog,
        ..forum()
    };
    let thread = discussion();

    assert!(!may_edit(signed_in(&admin), &blog, &thread, 1, &Options::default()));
    assert!(may_edit(signed_in(&admin), &blog, &thread, 2, &Options::default()));
}

#[test]
fn moderators_and_authors_edit_articles() {
    let blog = Forum {
        r#type: ForumType::Blog,
        ..forum()
    };
    let mut thread = discussion();
    let author = user(OWNER, &[]);
    let moderator = user(3, &[BadgeType::ModeratorTools]);
    let stranger = user(OTHER, &[]);
    let admin = admin();

    assert!(may_edit_article(signed_in(&author), &blog, &thread, 1));
    assert!(may_edit_article(signed_in(&moderator), &blog, &thread, 1));
    assert!(!may_edit_article(signed_in(&stranger), &blog, &thread, 1));
    assert!(!may_edit_article(signed_in(&admin), &blog, &thread, 2));

    thread.archived = true;
    assert!(may_edit_article(signed_in(&author), &blog, &thread, 1));
    assert!(may_edit_article(signed_in(&admin), &blog, &thread, 1));
    assert!(!may_edit_article(signed_in(&moderator), &blog, &thread, 1));

    let read_only = Forum {
        guest_access: AccessLevel::Read,
        user_access: AccessLevel::Read,
        ..blog
    };
    assert!(!may_edit_article(signed_in(&author), &read_only, &thread, 1));
}

#[test]
fn authors_cannot_edit_deleted_articles() {
    let blog = Forum {
        r#type: ForumType::Blog,
        ..forum()
    };
    let mut thread = discussion();
    thread.messages[0].deleted = true;

    assert!(!may_edit_article(signed_in(&user(OWNER, &[])), &blog, &thread, 1));
    assert!(may_edit_article(signed_in(&user(3, &[BadgeType::ModeratorTools])), &blog, &thread, 1));
}

#[test]
fn articles_are_only_edited_in_blogs() {
    let admin = admin();
    let thread = discussion();

    assert!(!may_edit_article(signed_in(&admin), &forum(), &thread, 1));
}

#[test]
fn retagging_needs_edit_rights_or_the_retag_badge() {
    let thread = discussion();
    let owner = user(OTHER, &[]);
    let retagger = user(3, &[BadgeType::Retag]);
    let stranger = user(3, &[]);

    assert!(may_retag(signed_in(&owner), &thread, 2));
    assert!(may_retag(signed_in(&retagger), &thread, 2));
    assert!(!may_retag(signed_in(&stranger), &thread, 2));
    assert!(!may_retag(Actor::default(), &thread, 2));
}

#[test]
fn retag_badge_needs_an_open_message() {
    let mut thread = discussion();
    thread.messages[1].flags.no_answer = true;
    let retagger = user(3, &[BadgeType::Retag]);

    assert!(!may_retag(signed_in(&retagger), &thread, 2));
}

#[test]
fn only_admins_retag_archived_messages() {
    let mut thread = discussion();
    thread.archived = true;
    let moderator = user(3, &[BadgeType::ModeratorTools]);
    let admin = admin();

    assert!(!may_retag(signed_in(&moderator), &thread, 2));
    assert!(may_retag(signed_in(&admin), &thread, 2));

    let inactive = Forum {
        active: false,
        ..forum()
    };
    let thread = discussion();
    let message = &thread.messages[1];
    let settings = Options::default();
    assert!(!RetagMessage::new(signed_in(&moderator), &inactive, &thread, message, &settings).allowed());
    assert!(RetagMessage::new(signed_in(&admin), &inactive, &thread, message, &settings).allowed());
}

#[test]
fn voting_needs_the_matching_badge() {
    let thread = discussion();
    let upvoter = user(3, &[BadgeType::Upvote]);
    let downvoter = user(3, &[BadgeType::Downvote]);
    let nobody = user(3, &[]);

    assert!(may_vote(signed_in(&upvoter), &thread, 2, VoteType::Up));
    assert!(!may_vote(signed_in(&upvoter), &thread, 2, VoteType::Down));
    assert!(may_vote(signed_in(&downvoter), &thread, 2, VoteType::Down));
    assert!(!may_vote(signed_in(&downvoter), &thread, 2, VoteType::Up));
    assert!(!may_vote(signed_in(&nobody), &thread, 2, VoteType::Up));
    assert!(!may_vote(Actor::default(), &thread, 2, VoteType::Up));
}

#[test]
fn admins_vote_without_badges() {
    let admin = admin();

    assert!(may_vote(signed_in(&admin), &discussion(), 2, VoteType::Up));
    assert!(may_vote(signed_in(&admin), &discussion(), 2, VoteType::Down));
}

#[test]
fn downvoting_needs_a_positive_score() {
    let downvoter = SessionUser {
        score: 0,
        ..user(3, &[BadgeType::Downvote])
    };

    assert!(!may_vote(signed_in(&downvoter), &discussion(), 2, VoteType::Down));
}

#[test]
fn own_downvotes_may_be_withdrawn_without_score() {
    let downvoter = SessionUser {
        score: 0,
        ..user(3, &[BadgeType::Downvote])
    };
    let mut thread = discussion();
    thread.messages[1].own_vote = Some(VoteType::Down);

    assert!(may_vote(signed_in(&downvoter), &thread, 2, VoteType::Down));
}

#[test]
fn nobody_votes_on_own_closed_or_archived_messages() {
    let voter = user(OTHER, &[BadgeType::Upvote]);
    assert!(!may_vote(signed_in(&voter), &discussion(), 2, VoteType::Up));

    let other = user(3, &[BadgeType::Upvote]);

    let mut closed = discussion();
    closed.messages[1].deleted = true;
    assert!(!may_vote(signed_in(&other), &closed, 2, VoteType::Up));

    let mut archived = discussion();
    archived.archived = true;
    assert!(!may_vote(signed_in(&other), &archived, 2, VoteType::Up));

    let inactive = Forum {
        active: false,
        ..forum()
    };
    let thread = discussion();
    assert!(!VoteMessage::new(signed_in(&other), &inactive, &thread, &thread.messages[1], VoteType::Up).allowed());
}

#[test]
fn thread_starters_moderators_and_admins_accept() {
    let thread = discussion();
    let starter = user(OWNER, &[]);
    let moderator = user(3, &[BadgeType::ModeratorTools]);
    let admin = admin();
    let answerer = user(OTHER, &[]);

    assert!(may_accept(signed_in(&starter), &thread, 2));
    assert!(may_accept(signed_in(&moderator), &thread, 2));
    assert!(may_accept(signed_in(&admin), &thread, 2));
    assert!(!may_accept(signed_in(&answerer), &thread, 2));
    assert!(!may_accept(Actor::default(), &thread, 2));
}

#[test]
fn anonymous_thread_starters_accept_by_uuid() {
    let mut thread = discussion();
    thread.messages[0].user_id = None;
    thread.messages[0].uuid = Some(UUID.to_owned());

    assert!(may_accept(Actor::new(None, Some(UUID)), &thread, 2));
}

#[test]
fn the_root_is_never_accepted() {
    let starter = user(OWNER, &[]);

    assert!(!may_accept(signed_in(&starter), &discussion(), 1));
}

#[test]
fn accepted_answers_may_be_unaccepted() {
    let starter = user(OWNER, &[]);
    let mut thread = discussion();
    thread.messages[1].flags.accepted = true;

    assert!(may_accept(signed_in(&starter), &thread, 2));
}

#[test]
fn nobody_accepts_in_closed_or_archived_threads() {
    let starter = user(OWNER, &[]);

    let mut closed = discussion();
    closed.messages[0].flags.no_answer = true;
    assert!(!may_accept(signed_in(&starter), &closed, 2));

    let mut archived = discussion();
    archived.archived = true;
    assert!(!may_accept(signed_in(&starter), &archived, 2));

    let mut deleted = discussion();
    deleted.messages[1].deleted = true;
    assert!(!may_accept(signed_in(&starter), &deleted, 2));

    let inactive = Forum {
        active: false,
        ..forum()
    };
    let thread = discussion();
    assert!(!AcceptMessage::new(signed_in(&starter), &inactive, &thread, &thread.messages[1]).allowed());
}

#[test]
fn check_refuses_with_forbidden() {
    let thread = discussion();
    let settings = Options::default();

    let result = EditMessage::new(Actor::default(), &forum(), &thread, &thread.messages[1], &settings)
        .now(now())
        .check();

    assert!(matches!(result, Err(CoreError::Forbidden)));
}

#[test]
fn age_minutes_counts_full_minutes() {
    let value = date(2024, 1, 1).at(12, 0, 0, 0).into();
    let now: Timestamp = "2024-01-01T12:10:59Z".parse().unwrap();

    assert_eq!(10, age_minutes(&value, now));
}

#[test]
fn moderating_without_public_reason_needs_admin() {
    let moderator = user(3, &[BadgeType::ModeratorTools]);
    let admin = admin();
    let other = user(OTHER, &[]);

    assert!(ModerateMessage::new(signed_in(&moderator), &forum(), true).allowed());
    assert!(!ModerateMessage::new(signed_in(&moderator), &forum(), false).allowed());
    assert!(ModerateMessage::new(signed_in(&admin), &forum(), false).allowed());
    assert!(!ModerateMessage::new(signed_in(&other), &forum(), true).allowed());
}
