use pretty_assertions::assert_eq;

use super::*;

fn password_errors(password: &str, password_confirmation: &str) -> FieldErrors {
    let mut errors = FieldErrors::new();
    validate_password(&mut errors, password, password_confirmation);
    errors
}

#[test]
fn validate_password_requires_password() {
    let errors = password_errors("", "");
    assert_eq!(errors.get("password"), vec!["Bitte geben Sie ein Passwort an!"]);
    assert!(errors.get("password_confirmation").is_empty());
}

#[test]
fn validate_password_rejects_blank_password() {
    let blank = " ".repeat(12);
    let errors = password_errors(&blank, &blank);
    assert_eq!(errors.get("password"), vec!["Bitte geben Sie ein Passwort an!"]);
}

#[test]
fn validate_password_rejects_short_password() {
    let errors = password_errors("kurz", "kurz");
    assert_eq!(errors.get("password"), vec!["Das Passwort muss mindestens 12 Zeichen lang sein!"]);
}

#[test]
fn validate_password_rejects_mismatching_confirmation() {
    let errors = password_errors("ein-langes-passwort", "ein-anderes-passwort");
    assert!(errors.get("password").is_empty());
    assert_eq!(
        errors.get("password_confirmation"),
        vec!["Das Passwort und die Passwort-Bestätigung stimmen nicht überein!"]
    );
}

#[test]
fn validate_password_rejects_missing_confirmation() {
    let errors = password_errors("ein-langes-passwort", "");
    assert_eq!(
        errors.get("password_confirmation"),
        vec!["Das Passwort und die Passwort-Bestätigung stimmen nicht überein!"]
    );
}

#[test]
fn validate_password_accepts_valid_password() {
    assert!(password_errors("ein-langes-passwort", "ein-langes-passwort").is_empty());
}

#[test]
fn validate_password_change_requires_old_password() {
    let errors = validate_password_change(&PasswordChange {
        old_password: String::new(),
        password: "ein-langes-passwort".to_owned(),
        password_confirmation: "ein-langes-passwort".to_owned(),
    });
    assert_eq!(errors.get("old_password"), vec!["Bitte geben Sie Ihr aktuelles Passwort an!"]);
}
