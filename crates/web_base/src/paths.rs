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

use cf_core::config::Config;
use cf_domains::forums::Forum;
use cf_domains::paths as domain;
pub use cf_domains::paths::{asset_url, avatar_url, medium_avatar_url};
use cf_domains::threads::Thread;

use crate::middlewares::context::Ctx;
use crate::url_flags::UrlFlags;

#[cfg(test)]
mod tests;

pub fn with_params(url: &str, flags: &UrlFlags, params: &[(&str, Option<&str>)]) -> String {
    let (base, fragment) = match url.split_once('#') {
        Some((base, fragment)) => (base, Some(fragment)),
        None => (url, None),
    };

    let mut pairs: Vec<(&str, &str)> = flags.pairs();
    pairs.retain(|(existing, _)| !params.iter().any(|(name, _)| name == existing));

    for (name, value) in params {
        if let Some(value) = value {
            pairs.push((name, value));
        }
    }

    let query = serde_urlencoded::to_string(&pairs).unwrap_or_default();
    let mut result = base.to_owned();

    if !query.is_empty() {
        result.push(if base.contains('?') { '&' } else { '?' });
        result.push_str(&query);
    }

    if let Some(fragment) = fragment {
        result.push('#');
        result.push_str(fragment);
    }

    result
}

pub fn root_url(ctx: &Ctx) -> String {
    with_params(&domain::root_url(&ctx.config), &ctx.url_flags, &[])
}

pub fn help_url(ctx: &Ctx) -> String {
    with_params(&domain::help_url(&ctx.config), &ctx.url_flags, &[])
}

pub fn search_url(ctx: &Ctx) -> String {
    with_params(&domain::search_url(&ctx.config), &ctx.url_flags, &[])
}

pub fn interesting_url(ctx: &Ctx) -> String {
    with_params(&domain::interesting_url(&ctx.config), &ctx.url_flags, &[])
}

pub fn subscriptions_url(ctx: &Ctx) -> String {
    with_params(&domain::subscriptions_url(&ctx.config), &ctx.url_flags, &[])
}

pub fn invisible_url(ctx: &Ctx) -> String {
    with_params(&domain::invisible_url(&ctx.config), &ctx.url_flags, &[])
}

fn host_blog_url(ctx: &Ctx) -> Option<String> {
    if !ctx.is_blog {
        return None;
    }

    domain::blog_url(&ctx.config, ctx.current_forum.as_deref()?)
}

pub fn login_url(ctx: &Ctx) -> String {
    let return_to = host_blog_url(ctx).map(|base| format!("{base}{}", ctx.original_path.trim_start_matches('/')));

    with_params(&domain::login_url(&ctx.config), &ctx.url_flags, &[("return_to", return_to.as_deref())])
}

pub fn logout_url(ctx: &Ctx) -> String {
    let url = match host_blog_url(ctx) {
        Some(base) => format!("{base}logout"),
        None => domain::logout_url(&ctx.config),
    };

    with_params(&url, &ctx.url_flags, &[])
}

pub fn reset_password_url(ctx: &Ctx) -> String {
    with_params(&domain::reset_password_url(&ctx.config), &ctx.url_flags, &[])
}

pub fn confirm_password_reset_url(ctx: &Ctx) -> String {
    with_params(&domain::confirm_password_reset_url(&ctx.config), &ctx.url_flags, &[])
}

pub fn change_password_url(ctx: &Ctx) -> String {
    with_params(&domain::change_password_url(&ctx.config), &ctx.url_flags, &[])
}

pub fn new_registration_url(ctx: &Ctx) -> String {
    with_params(&domain::new_registration_url(&ctx.config), &ctx.url_flags, &[])
}

pub fn registration_successful_url(ctx: &Ctx) -> String {
    with_params(&domain::registration_successful_url(&ctx.config), &ctx.url_flags, &[])
}

pub fn confirm_registration_url_wo_token(ctx: &Ctx) -> String {
    with_params(&domain::confirm_registration_url_wo_token(&ctx.config), &ctx.url_flags, &[])
}

pub fn confirm_email_url_wo_token(ctx: &Ctx) -> String {
    with_params(&domain::confirm_email_url_wo_token(&ctx.config), &ctx.url_flags, &[])
}

pub fn resend_confirmation_url(ctx: &Ctx) -> String {
    with_params(&domain::resend_confirmation_url(&ctx.config), &ctx.url_flags, &[])
}

pub fn forum_url(ctx: &Ctx, forum: Option<&Forum>) -> String {
    with_params(&domain::forum_url(&ctx.config, forum), &ctx.url_flags, &[])
}

pub fn forum_unread_url(ctx: &Ctx, forum: Option<&Forum>) -> String {
    with_params(&domain::forum_unread_url(&ctx.config, forum), &ctx.url_flags, &[])
}

pub fn unanswered_url(ctx: &Ctx, forum: Option<&Forum>) -> String {
    with_params(&domain::unanswered_url(&ctx.config, forum), &ctx.url_flags, &[])
}

pub fn thread_entry_url(ctx: &Ctx, forum: Option<&Forum>, thread_id: i64) -> String {
    with_params(&domain::thread_entry_url(&ctx.config, forum, thread_id), &ctx.url_flags, &[])
}

pub fn atom_url(ctx: &Ctx, forum: Option<&Forum>) -> String {
    with_params(&domain::atom_url(&ctx.config, forum), &ctx.url_flags, &[])
}

pub fn rss_url(ctx: &Ctx, forum: Option<&Forum>) -> String {
    with_params(&domain::rss_url(&ctx.config, forum), &ctx.url_flags, &[])
}

pub fn archive_url(ctx: &Ctx, forum: Option<&Forum>) -> String {
    with_params(&domain::archive_url(&ctx.config, forum), &ctx.url_flags, &[])
}

fn blog_or_forum(ctx: &Ctx, forum: &Forum, url: Option<String>) -> String {
    let url = url.unwrap_or_else(|| domain::forum_url(&ctx.config, Some(forum)));
    with_params(&url, &ctx.url_flags, &[])
}

pub fn blog_url(ctx: &Ctx, forum: &Forum) -> String {
    blog_or_forum(ctx, forum, domain::blog_url(&ctx.config, forum))
}

pub fn blog_article_url(ctx: &Ctx, forum: &Forum, thread: &Thread) -> String {
    let url = domain::blog_article_url(&ctx.config, forum, thread)
        .unwrap_or_else(|| domain::thread_url(&ctx.config, Some(forum), thread));

    with_params(&url, &ctx.url_flags, &[])
}

pub fn blog_new_article_url(ctx: &Ctx, forum: &Forum) -> String {
    blog_or_forum(ctx, forum, domain::blog_new_article_url(&ctx.config, forum))
}

pub fn blog_edit_article_url(ctx: &Ctx, forum: &Forum, thread: &Thread) -> String {
    blog_or_forum(ctx, forum, domain::blog_edit_article_url(&ctx.config, forum, thread))
}

pub fn blog_comment_url(ctx: &Ctx, forum: &Forum, thread: &Thread, message_id: i64) -> String {
    let url = domain::blog_comment_url(&ctx.config, forum, thread, message_id)
        .unwrap_or_else(|| domain::message_url(&ctx.config, Some(forum), thread, message_id));

    with_params(&url, &ctx.url_flags, &[])
}

pub fn blog_message_action_url(ctx: &Ctx, forum: &Forum, thread: &Thread, message_id: i64, action: &str) -> String {
    let url = domain::blog_message_action_url(&ctx.config, forum, thread, message_id, action)
        .unwrap_or_else(|| domain::message_action_url(&ctx.config, Some(forum), thread, message_id, action));

    with_params(&url, &ctx.url_flags, &[])
}

pub fn blog_archive_url(ctx: &Ctx, forum: &Forum) -> String {
    blog_or_forum(ctx, forum, domain::blog_archive_url(&ctx.config, forum))
}

pub fn blog_archive_month_url(ctx: &Ctx, forum: &Forum, year: i16, month: u8) -> String {
    blog_or_forum(ctx, forum, domain::blog_archive_month_url(&ctx.config, forum, year, month))
}

pub fn blog_tags_url(ctx: &Ctx, forum: &Forum) -> String {
    blog_or_forum(ctx, forum, domain::blog_tags_url(&ctx.config, forum))
}

pub fn blog_tag_url(ctx: &Ctx, forum: &Forum, slug: &str) -> String {
    blog_or_forum(ctx, forum, domain::blog_tag_url(&ctx.config, forum, slug))
}

pub fn blog_atom_url(ctx: &Ctx, forum: &Forum) -> String {
    blog_or_forum(ctx, forum, domain::blog_atom_url(&ctx.config, forum))
}

pub fn blog_rss_url(ctx: &Ctx, forum: &Forum) -> String {
    blog_or_forum(ctx, forum, domain::blog_rss_url(&ctx.config, forum))
}

pub fn message_url(ctx: &Ctx, forum: Option<&Forum>, thread: &Thread, message_id: i64) -> String {
    with_params(&domain::message_url(&ctx.config, forum, thread, message_id), &ctx.url_flags, &[])
}

pub fn thread_action_url(
    config: &Config,
    flags: &UrlFlags,
    forum: Option<&Forum>,
    thread: &Thread,
    action: &str,
) -> String {
    with_params(&domain::thread_action_url(config, forum, thread, action), flags, &[])
}

pub fn message_action_url(
    config: &Config,
    flags: &UrlFlags,
    forum: Option<&Forum>,
    thread: &Thread,
    message_id: i64,
    action: &str,
) -> String {
    with_params(&domain::message_action_url(config, forum, thread, message_id, action), flags, &[])
}

pub fn notifications_url(ctx: &Ctx) -> String {
    with_params(&domain::notifications_url(&ctx.config), &ctx.url_flags, &[])
}

pub fn notifications_batch_url(ctx: &Ctx) -> String {
    with_params(&domain::notifications_batch_url(&ctx.config), &ctx.url_flags, &[])
}

pub fn notification_url(ctx: &Ctx, notification_id: i64) -> String {
    with_params(&domain::notification_url(&ctx.config, notification_id), &ctx.url_flags, &[])
}

pub fn notification_action_url(ctx: &Ctx, notification_id: i64, action: &str) -> String {
    with_params(&domain::notification_action_url(&ctx.config, notification_id, action), &ctx.url_flags, &[])
}

pub fn push_subscriptions_url(ctx: &Ctx) -> String {
    domain::push_subscriptions_url(&ctx.config)
}

pub fn push_unsubscribe_url(ctx: &Ctx) -> String {
    domain::push_unsubscribe_url(&ctx.config)
}

pub fn push_reactivate_url(ctx: &Ctx) -> String {
    domain::push_reactivate_url(&ctx.config)
}

pub fn delete_push_subscription_url(ctx: &Ctx, push_subscription_id: i64) -> String {
    with_params(&domain::delete_push_subscription_url(&ctx.config, push_subscription_id), &ctx.url_flags, &[])
}

pub fn mails_url(ctx: &Ctx) -> String {
    with_params(&domain::mails_url(&ctx.config), &ctx.url_flags, &[])
}

pub fn user_url(ctx: &Ctx, user_id: i64) -> String {
    with_params(&domain::user_url(&ctx.config, user_id), &ctx.url_flags, &[])
}

pub fn edit_user_url(ctx: &Ctx, user_id: i64) -> String {
    with_params(&domain::edit_user_url(&ctx.config, user_id), &ctx.url_flags, &[])
}

pub fn user_avatar_url(ctx: &Ctx, user_id: i64) -> String {
    with_params(&domain::user_avatar_url(&ctx.config, user_id), &ctx.url_flags, &[])
}

pub fn delete_user_avatar_url(ctx: &Ctx, user_id: i64) -> String {
    with_params(&domain::delete_user_avatar_url(&ctx.config, user_id), &ctx.url_flags, &[])
}

pub fn discard_email_change_url(ctx: &Ctx, user_id: i64) -> String {
    with_params(&domain::discard_email_change_url(&ctx.config, user_id), &ctx.url_flags, &[])
}

pub fn user_messages_url(ctx: &Ctx, user_id: i64) -> String {
    with_params(&domain::user_messages_url(&ctx.config, user_id), &ctx.url_flags, &[])
}

pub fn user_scores_url(ctx: &Ctx, user_id: i64) -> String {
    with_params(&domain::user_scores_url(&ctx.config, user_id), &ctx.url_flags, &[])
}

pub fn user_review_url(ctx: &Ctx, user_id: i64, year: i16) -> String {
    with_params(&domain::user_review_url(&ctx.config, user_id, year), &ctx.url_flags, &[])
}

pub fn review_year_url(ctx: &Ctx, year: i16) -> String {
    with_params(&domain::review_year_url(&ctx.config, year), &ctx.url_flags, &[])
}

pub fn user_votes_url(ctx: &Ctx, user_id: i64) -> String {
    with_params(&domain::user_votes_url(&ctx.config, user_id), &ctx.url_flags, &[])
}

pub fn deletion_started_url(ctx: &Ctx) -> String {
    with_params(&domain::deletion_started_url(&ctx.config), &ctx.url_flags, &[])
}

pub fn delete_user_url(ctx: &Ctx, user_id: i64) -> String {
    with_params(&domain::delete_user_url(&ctx.config, user_id), &ctx.url_flags, &[])
}

pub fn user_export_url(ctx: &Ctx, user_id: i64) -> String {
    with_params(&domain::user_export_url(&ctx.config, user_id), &ctx.url_flags, &[])
}

pub fn user_export_download_url(ctx: &Ctx, user_id: i64) -> String {
    with_params(&domain::user_export_download_url(&ctx.config, user_id), &ctx.url_flags, &[])
}

pub fn new_mail_form_url(ctx: &Ctx) -> String {
    with_params(&domain::new_mail_url(&ctx.config), &ctx.url_flags, &[])
}

pub fn new_mail_to_user_url(ctx: &Ctx, user_id: i64) -> String {
    let id = user_id.to_string();
    with_params(&domain::new_mail_url(&ctx.config), &ctx.url_flags, &[("recipient_id", Some(&id))])
}

pub fn new_mail_url(ctx: &Ctx, message_id: i64) -> String {
    let id = message_id.to_string();
    with_params(&domain::new_mail_url(&ctx.config), &ctx.url_flags, &[("message_id", Some(&id))])
}

pub fn answer_mail_url(ctx: &Ctx, priv_message_id: i64, with_quote: bool) -> String {
    let id = priv_message_id.to_string();
    let quote = if with_quote { None } else { Some("no") };

    with_params(&domain::new_mail_url(&ctx.config), &ctx.url_flags, &[("parent_id", Some(&id)), ("quote", quote)])
}

pub fn mail_thread_url(ctx: &Ctx, thread_id: i64) -> String {
    with_params(&domain::mail_thread_url(&ctx.config, thread_id), &ctx.url_flags, &[])
}

pub fn mail_url(ctx: &Ctx, thread_id: i64, priv_message_id: i64) -> String {
    with_params(&domain::mail_url(&ctx.config, thread_id, priv_message_id), &ctx.url_flags, &[])
}

pub fn mail_thread_action_url(ctx: &Ctx, thread_id: i64, action: &str) -> String {
    with_params(&domain::mail_thread_action_url(&ctx.config, thread_id, action), &ctx.url_flags, &[])
}

pub fn mail_action_url(ctx: &Ctx, thread_id: i64, priv_message_id: i64, action: &str) -> String {
    with_params(&domain::mail_action_url(&ctx.config, thread_id, priv_message_id, action), &ctx.url_flags, &[])
}

pub fn mails_with_partner_url(ctx: &Ctx, partner: &str) -> String {
    with_params(&domain::mails_url(&ctx.config), &ctx.url_flags, &[("author", Some(partner))])
}

pub fn forum_stats_url(ctx: &Ctx, forum: Option<&Forum>) -> String {
    with_params(&domain::forum_stats_url(&ctx.config, forum), &ctx.url_flags, &[])
}

pub fn new_thread_url(ctx: &Ctx) -> String {
    domain::new_thread_url(&ctx.config, ctx.current_forum.as_deref())
}
