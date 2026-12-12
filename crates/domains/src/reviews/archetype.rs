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

use serde::{Deserialize, Serialize};

#[cfg(test)]
mod tests;

const MIN_MESSAGES: i64 = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Archetype {
    KnowledgeSource,
    FireBrigade,
    CodeSmith,
    NightOwl,
    EarlyBird,
    Inquisitive,
    Allrounder,
    Regular,
    Insider,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Traits {
    pub messages: i64,
    pub threads: i64,
    pub answers: i64,
    pub accepted: i64,
    pub median_reply_seconds: Option<i64>,
    pub code_messages: i64,
    pub night_messages: i64,
    pub morning_messages: i64,
    pub distinct_tags: i64,
}

pub fn archetype(traits: &Traits) -> Archetype {
    let share = |part: i64, percent: i64| part * 100 >= traits.messages * percent;

    if traits.messages < MIN_MESSAGES {
        return Archetype::Insider;
    }

    if traits.accepted >= 5 || (traits.answers > 0 && traits.accepted * 100 >= traits.answers * 15) {
        return Archetype::KnowledgeSource;
    }

    if traits.median_reply_seconds.is_some_and(|seconds| seconds < 30 * 60) {
        return Archetype::FireBrigade;
    }

    if share(traits.code_messages, 30) {
        return Archetype::CodeSmith;
    }

    if share(traits.night_messages, 30) {
        return Archetype::NightOwl;
    }

    if share(traits.morning_messages, 30) {
        return Archetype::EarlyBird;
    }

    if share(traits.threads, 50) {
        return Archetype::Inquisitive;
    }

    if traits.distinct_tags >= 15 {
        return Archetype::Allrounder;
    }

    Archetype::Regular
}
