use cf_fixtures::OptionsBuilder;
use pretty_assertions::assert_eq;

use super::*;

fn settings(notifications: bool, pms: bool, messages: bool) -> Options {
    OptionsBuilder::new()
        .show_unread_notifications_in_title(Some(notifications))
        .show_unread_pms_in_title(Some(pms))
        .show_new_messages_since_last_visit_in_title(Some(messages))
        .build()
}

fn counts() -> ContextCount {
    ContextCount {
        notifications: 1,
        mails: 2,
        cites: 0,
    }
}

#[test]
fn title_infos_joins_enabled_counters() {
    assert_eq!(title_infos(&settings(true, true, true), &counts(), 3), "(1/2/3) ");
    assert_eq!(title_infos(&settings(false, true, true), &counts(), 3), "(2/3) ");
    assert_eq!(title_infos(&settings(true, false, true), &counts(), 3), "(1/3) ");
}

#[test]
fn title_infos_is_empty_without_enabled_counters() {
    assert_eq!(title_infos(&settings(false, false, false), &counts(), 3), "");
}
