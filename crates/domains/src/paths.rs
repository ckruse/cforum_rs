use cf_core::config::Config;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};

#[cfg(test)]
mod tests;

fn root_url_internal(config: &Config, capacity: usize) -> String {
    let url = config.base_url.as_str();
    let mut result = String::with_capacity(url.len() + 1 + capacity);

    result.push_str(url);

    if !url.ends_with('/') {
        result.push('/');
    }

    result
}

pub fn root_url(config: &Config) -> String {
    root_url_internal(config, 0)
}

pub fn help_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 4);
    url.push_str("help");

    url
}

pub fn search_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 6);
    url.push_str("search");

    url
}

pub fn admin_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 5);
    url.push_str("admin");

    url
}

pub fn login_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 5);
    url.push_str("login");

    url
}

pub fn logout_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 6);
    url.push_str("logout");

    url
}

pub fn reset_password_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 15);
    url.push_str("passwords/reset");

    url
}

pub fn confirm_password_reset_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 15);
    url.push_str("passwords/confirm");

    url
}

pub fn password_reset_mail_url(config: &Config, token: &str) -> String {
    let mut url = root_url_internal(config, 24);
    url.push_str("passwords/confirm?token=");
    url.extend(utf8_percent_encode(token, NON_ALPHANUMERIC));

    url
}

pub fn change_password_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 16);
    url.push_str("passwords/change");

    url
}

pub fn new_registration_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 12);
    url.push_str("register/new");

    url
}

pub fn registration_successful_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 16);
    url.push_str("register/success");

    url
}

pub fn confirm_registration_url(config: &Config, token: &str) -> String {
    let mut url = root_url_internal(config, 23 + token.len());
    url.push_str("register/confirm?token=");
    url.extend(utf8_percent_encode(token, NON_ALPHANUMERIC));

    url
}

pub fn confirm_registration_url_wo_token(config: &Config) -> String {
    let mut url = root_url_internal(config, 16);
    url.push_str("register/confirm");

    url
}

pub fn resend_confirmation_url(config: &Config) -> String {
    let mut url = root_url_internal(config, 15);
    url.push_str("register/resend");

    url
}

pub fn asset_url(config: &Config, file: impl AsRef<str>) -> String {
    let file = file.as_ref();
    let mut url = root_url_internal(config, 7 + file.len());

    url.push_str("assets/");
    url.push_str(file);

    url
}
