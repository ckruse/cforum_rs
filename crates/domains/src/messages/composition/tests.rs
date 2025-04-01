use super::*;

fn settings(greeting: Option<&str>, farewell: Option<&str>, signature: Option<&str>) -> Options {
    Options {
        greeting: greeting.map(str::to_owned),
        farewell: farewell.map(str::to_owned),
        signature: signature.map(str::to_owned),
        ..Options::default()
    }
}

#[test]
fn composes_single_parts() {
    assert_eq!("Hallo\n", compose(&settings(Some("Hallo"), None, None), None, ""));
    assert_eq!("\n\nTschüss", compose(&settings(None, Some("Tschüss"), None), None, ""));
    assert_eq!("\n-- \nSig", compose(&settings(None, None, Some("Sig")), None, ""));
}

#[test]
fn composes_all_parts_around_quote() {
    let settings = settings(Some("Hallo"), Some("Tschüss"), Some("Sig"));

    assert_eq!("Hallo\n> zitat\n\nTschüss\n-- \nSig", compose(&settings, None, "> zitat"));
}

#[test]
fn replaces_name_placeholders() {
    let settings = settings(Some("Hallo {$vname} ({$name}),"), None, None);

    assert_eq!("Hallo Rolf (Rolf B),\n", compose(&settings, Some("Rolf B"), ""));
    assert_eq!("Hallo alle (alle),\n", compose(&settings, None, ""));
}

#[test]
fn quotes_every_line_without_signature() {
    let settings = Options {
        quote_signature: Some(false),
        ..Options::default()
    };

    assert_eq!("> Hallo\n>\n> Welt", quote(&settings, "Hallo\n\nWelt\n\n-- \nSig"));
}

#[test]
fn quotes_signature_when_configured() {
    let settings = Options {
        quote_signature: Some(true),
        ..Options::default()
    };

    assert_eq!("> Hallo\n>\n> -- \n> Sig", quote(&settings, "Hallo\n\n-- \nSig"));
}
