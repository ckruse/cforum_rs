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

mod email_change_mailer_job;
mod email_change_notice_mailer_job;
mod inactivity_notification_error_mailer_job;
mod inactivity_notification_job;
mod inactivity_notification_mailer_job;
mod resend_user_confirmation_mailer_job;
mod reset_password_mailer_job;
mod user_confirmation_mailer_job;

pub use email_change_mailer_job::EmailChangeMailerJob;
pub use email_change_notice_mailer_job::EmailChangeNoticeMailerJob;
pub use inactivity_notification_error_mailer_job::InactivityNotificationErrorMailerJob;
pub use inactivity_notification_job::InactivityNotificationJob;
pub use inactivity_notification_mailer_job::InactivityNotificationMailerJob;
pub use resend_user_confirmation_mailer_job::ResendUserConfirmationMailerJob;
pub use reset_password_mailer_job::ResetPasswordMailerJob;
pub use user_confirmation_mailer_job::UserConfirmationMailerJob;
