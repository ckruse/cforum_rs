use cf_domains::accounts::ContextCount;
use cf_domains::settings::Options;

#[cfg(test)]
mod tests;

pub fn title_infos(settings: &Options, counts: &ContextCount, unread_messages: i64) -> String {
    let mut infos = String::new();

    if settings.show_unread_notifications_in_title == Some(true) {
        infos.push_str(&counts.notifications.to_string());
    }

    if settings.show_unread_pms_in_title == Some(true) {
        infos.push_str(&format!("/{}", counts.mails));
    }

    if settings.show_new_messages_since_last_visit_in_title == Some(true) {
        infos.push_str(&format!("/{unread_messages}"));
    }

    let infos = infos.trim_matches('/');

    if infos.is_empty() {
        String::new()
    } else {
        format!("({infos}) ")
    }
}
