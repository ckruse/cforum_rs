use crate::settings::Options;

#[cfg(test)]
mod tests;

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

pub fn quote(settings: &Options, content: &str) -> String {
    let content = if settings.quote_signature == Some(true) {
        content
    } else {
        cf_markdown::split_signature(content).0
    };

    content
        .trim_end()
        .lines()
        .map(|line| {
            if line.is_empty() {
                ">".to_owned()
            } else {
                format!("> {line}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}
