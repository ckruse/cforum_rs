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

use cf_jobs::{JobError, Registry, WorkerHandle};

use crate::AppState;

pub async fn start_jobs(state: &AppState) -> Result<WorkerHandle, JobError> {
    Registry::new(state.pool.clone(), state.clone())
        .timezone("Europe/Berlin")?
        .queue("default", 4)
        .queue("mailers", 2)
        .queue(crate::push::QUEUE, 2)
        .register::<crate::mail::SendMailJob>()
        .register::<crate::accounts::UserConfirmationMailerJob>()
        .register::<crate::accounts::ResendUserConfirmationMailerJob>()
        .register::<crate::accounts::ResetPasswordMailerJob>()
        .register::<crate::accounts::EmailChangeMailerJob>()
        .register::<crate::accounts::EmailChangeNoticeMailerJob>()
        .register::<crate::accounts::InactivityNotificationMailerJob>()
        .register::<crate::accounts::InactivityNotificationErrorMailerJob>()
        .register::<crate::messages::jobs::NotifyNewThreadJob>()
        .register::<crate::messages::jobs::NotifyNewMessageJob>()
        .register::<crate::messages::jobs::NotifyThreadMovedJob>()
        .register::<crate::messages::jobs::NotifyMentionsJob>()
        .register::<crate::messages::jobs::NotificationMailerJob>()
        .register::<crate::messages::jobs::ModerationMailerJob>()
        .register::<crate::messages::jobs::IndexMessageImagesJob>()
        .register::<crate::priv_messages::PrivMessageMailerJob>()
        .register::<crate::push::SendPushJob>()
        .register::<crate::push::DeliverPushJob>()
        .register::<crate::search::IndexMessageJob>()
        .register::<crate::badges::VoteBadgeDistributorJob>()
        .register::<crate::badges::ScoreBadgeDistributorJob>()
        .register::<crate::badges::NewMessageBadgeDistributorJob>()
        .register::<crate::badges::AcceptBadgeDistributorJob>()
        .register::<crate::media::ResizeImageJob>()
        .register::<crate::search::ReindexMessagesJob>()
        .register::<crate::cites::IndexCiteJob>()
        .register::<crate::cites::ReindexCitesJob>()
        .register::<crate::cites::NotifyNewCiteJob>()
        .register::<crate::cites::CiteNotificationMailerJob>()
        .register::<crate::accounts::DeleteUserJob>()
        .register::<crate::exports::UserExportJob>()
        .register::<crate::exports::ExportReadyMailerJob>()
        .register::<crate::forums::DeleteForumJob>()
        .register::<crate::search::DeleteSearchSectionJob>()
        .register_cron::<crate::accounts::CleanupUnconfirmedUsersJob>()
        .register_cron::<crate::accounts::CleanTokensJob>()
        .register_cron::<crate::accounts::UserCleanupJob>()
        .register_cron::<crate::exports::UserExportCleanupJob>()
        .register_cron::<crate::push::PushSubscriptionCleanupJob>()
        .register_cron::<crate::accounts::InactivityNotificationJob>()
        .register_cron::<crate::accounts::RecalculateActivityJob>()
        .register_cron::<crate::auditing::AuditingCleanupJob>()
        .register_cron::<crate::badges::YearlingBadgeDistributorJob>()
        .register_cron::<crate::badges::RegularBadgeDistributorJob>()
        .register_cron::<crate::threads::ArchiverJob>()
        .register_cron::<crate::cites::CiteArchiverJob>()
        .register_cron::<crate::forums::ForumStatsJob>()
        .register_cron::<crate::reviews::ReviewRefreshJob>()
        .register_cron::<crate::reviews::ReviewNotificationJob>()
        .register_cron::<crate::page_cache::PageCacheSweeperJob>()
        .register_cron::<crate::media::CleanImagesJob>()
        .register::<crate::maintenance::DatabaseMaintenanceMailerJob>()
        .register_cron::<crate::maintenance::DatabaseMaintenanceJob>()
        .start()
        .await
}
