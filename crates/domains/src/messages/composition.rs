use crate::settings::Options;

pub const STD_REPLACEMENT: &str = "alle";

pub fn compose(settings: &Options, name: Option<&str>, quoted: &str) -> String {
    let mut content = String::new();

    if let Some(greeting) = settings.greeting.as_deref() {
        content.push_str(&replace_names(greeting, name));
        content.push('\n');
    }

    content.push_str(quoted);

    if let Some(farewell) = settings.farewell.as_deref() {
        content.push_str("\n\n");
        content.push_str(farewell);
    }

    if let Some(signature) = settings.signature.as_deref() {
        content.push_str("\n-- \n");
        content.push_str(signature);
    }

    content
}

fn replace_names(greeting: &str, name: Option<&str>) -> String {
    let name = name.unwrap_or(STD_REPLACEMENT);
    let first_name = name.split_whitespace().next().unwrap_or(name);

    greeting.replace("{$name}", name).replace("{$vname}", first_name)
}

#[cfg(test)]
mod tests {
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
}
