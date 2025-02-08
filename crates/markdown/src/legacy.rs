use url::Url;

mod emitter;
mod entities;
mod grammar;

#[cfg(test)]
mod tests;

pub fn to_markdown(content: &str, base: &Url) -> String {
    let mut emitter = emitter::Emitter::new(base);
    emitter.emit(content);
    emitter.finish()
}
