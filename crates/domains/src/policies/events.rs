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

use jiff::civil::Date;

use super::{Actor, Policy};
use crate::events::{Attendee, Event};

pub struct SeeEvent<'a> {
    actor: Actor<'a>,
    event: &'a Event,
}

impl<'a> SeeEvent<'a> {
    pub fn new(actor: Actor<'a>, event: &'a Event) -> Self {
        Self { actor, event }
    }
}

impl Policy for SeeEvent<'_> {
    fn allowed(&self) -> bool {
        self.event.visible || self.actor.admin()
    }
}

pub struct AttendEvent<'a> {
    event: &'a Event,
    attending: bool,
    today: Date,
}

impl<'a> AttendEvent<'a> {
    pub fn new(event: &'a Event, attending: bool, today: Date) -> Self {
        Self {
            event,
            attending,
            today,
        }
    }
}

impl Policy for AttendEvent<'_> {
    fn allowed(&self) -> bool {
        self.event.is_open(self.today) && !self.attending
    }
}

pub struct ChangeAttendee<'a> {
    actor: Actor<'a>,
    event: &'a Event,
    attendee: &'a Attendee,
    today: Date,
}

impl<'a> ChangeAttendee<'a> {
    pub fn new(actor: Actor<'a>, event: &'a Event, attendee: &'a Attendee, today: Date) -> Self {
        Self {
            actor,
            event,
            attendee,
            today,
        }
    }
}

impl Policy for ChangeAttendee<'_> {
    fn allowed(&self) -> bool {
        self.actor.user.is_some_and(|user| {
            user.admin || (self.attendee.user_id == Some(user.user_id) && self.event.is_open(self.today))
        })
    }
}
