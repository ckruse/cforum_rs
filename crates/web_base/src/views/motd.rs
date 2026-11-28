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

use cf_domains::messages::rendering::settings_markdown_config;

use crate::middlewares::context::Ctx;

pub fn motds_html(ctx: &Ctx) -> Vec<String> {
    let mut config = settings_markdown_config(&ctx.config, &ctx.settings);
    config.header_start_index = 2;

    ctx.motds
        .iter()
        .enumerate()
        .map(|(i, motd)| cf_markdown::render(motd, &config, Some(&format!("motd-{i}")), &[]))
        .collect()
}
