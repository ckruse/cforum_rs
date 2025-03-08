#[cfg(test)]
mod tests;

pub fn slugify(text: &str) -> Option<String> {
    let ascii = deunicode::deunicode(text);
    let slug = ascii
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
        .to_ascii_lowercase();

    if slug.is_empty() { None } else { Some(slug) }
}
