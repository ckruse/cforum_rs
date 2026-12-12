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

use cf_domains::accounts::ContextCount;
use cf_domains::settings::Options;
use serde::Serialize;

use crate::helpers;
use crate::views::layout::title_infos;
use crate::views::threads::{format_score, format_score_details, format_score_title};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type")]
pub enum Frame {
    #[serde(rename = "subscribed")]
    Subscribed { topic: String },

    #[serde(rename = "resync")]
    Resync,

    #[serde(rename = "error")]
    Error { topic: String, error: &'static str },

    #[serde(rename = "message:new")]
    MessageNew {
        topic: String,
        thread_id: i64,
        message_id: i64,
        new_thread: bool,
    },

    #[serde(rename = "thread:changed")]
    ThreadChanged { topic: String, thread_id: i64 },

    #[serde(rename = "thread:read")]
    ThreadRead { topic: String, thread_id: i64 },

    #[serde(rename = "message:scored")]
    MessageScored {
        topic: String,
        message_id: i64,
        score: String,
        score_title: String,
        score_details: String,
    },

    #[serde(rename = "notification:new")]
    NotificationNew {
        topic: String,
        subject: String,
        path: String,
    },

    #[serde(rename = "mail:new")]
    MailNew {
        topic: String,
        sender: String,
        subject: String,
        path: String,
    },

    #[serde(rename = "counts")]
    Counts {
        topic: String,
        notifications: i64,
        mails: i64,
        score: String,
        title: String,
    },
}

pub fn message_scored(topic: String, message_id: i64, upvotes: i64, downvotes: i64) -> Frame {
    Frame::MessageScored {
        topic,
        message_id,
        score: format_score(upvotes, downvotes),
        score_title: format_score_title(upvotes, downvotes),
        score_details: format_score_details(upvotes, downvotes),
    }
}

pub fn counts(topic: String, settings: &Options, counts: &ContextCount, unread_messages: i64, score: i32) -> Frame {
    Frame::Counts {
        topic,
        notifications: counts.notifications,
        mails: counts.mails,
        score: helpers::number(&score),
        title: title_infos(settings, counts, unread_messages),
    }
}
