use cf_domains::notifications::Column;
use cf_domains::paths as domain_paths;

use crate::middlewares::context::Ctx;
use crate::paths;
use crate::views::users::SortHeader;

const COLUMNS: [(Column, &str); 2] = [
    (Column::Subject, "Betreff"),
    (Column::CreatedAt, "Erstellungszeitpunkt"),
];

pub fn sort_headers(ctx: &Ctx, current: Column, descending: bool) -> Vec<SortHeader> {
    let base_url = domain_paths::notifications_url(&ctx.config);

    COLUMNS
        .iter()
        .map(|&(column, label)| {
            let active = column == current;
            let next = if active && descending { "asc" } else { "desc" };
            let url =
                paths::with_params(&base_url, &ctx.url_flags, &[("sort", Some(column.as_str())), ("dir", Some(next))]);

            let (aria_sort, state) = match (active, descending) {
                (false, _) => (None, None),
                (true, false) => (Some("ascending"), Some("aufsteigend sortiert")),
                (true, true) => (Some("descending"), Some("absteigend sortiert")),
            };

            SortHeader {
                label,
                url,
                numeric: false,
                aria_sort,
                state,
            }
        })
        .collect()
}
