use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;

#[cfg(test)]
mod tests;

static CODE_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[code(?:[ \t=][^\]<]*)?\]|\[/code\]").unwrap());
static LINE_BREAK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<br ?/>").unwrap());

#[derive(Debug, PartialEq, Eq)]
pub struct Link {
    pub text: String,
    pub url: String,
    pub image: bool,
}

impl Link {
    pub fn new(text: &str, url: &str) -> Self {
        Self {
            text: text.to_owned(),
            url: url.to_owned(),
            image: false,
        }
    }

    pub fn label(&self) -> &str {
        if self.text.is_empty() { &self.url } else { &self.text }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Token<'a> {
    Text(&'a str),
    Break,
    Signature,
    Quote,
    Link(Link),
    Code {
        lang: Option<String>,
        body: &'a str,
        source: &'a str,
    },
}

pub fn tokens<'a>(input: &'a str, resolve: &dyn Fn(&str, &str) -> Option<Link>) -> Vec<Token<'a>> {
    let code_ends = code_ends(input);
    legacy::tokens(input, &code_ends, resolve).unwrap_or_else(|_| vec![Token::Text(input)])
}

pub fn lines(input: &str) -> Vec<&str> {
    LINE_BREAK.split(input).collect()
}

pub fn unnest(body: &str) -> Cow<'_, str> {
    CODE_TAG.replace_all(body, "")
}

fn code_ends(input: &str) -> HashMap<usize, usize> {
    let mut open = vec![];
    let mut ends = HashMap::new();

    for tag in CODE_TAG.find_iter(input) {
        if tag.as_str() != "[/code]" {
            open.push(tag.start());
        } else if let Some(start) = open.pop() {
            ends.insert(start, tag.start());
        }
    }

    ends
}

fn code(source: &str) -> Option<Token<'_>> {
    let (args, rest) = source.strip_prefix("[code")?.split_once(']')?;
    let body = rest.strip_suffix("[/code]")?;
    let lang = code_language(args)?;

    if LINE_BREAK.replace_all(&unnest(body), "").trim().is_empty() {
        return None;
    }

    Some(Token::Code { lang, body, source })
}

fn code_language(args: &str) -> Option<Option<String>> {
    if args.starts_with('=') {
        return Some(None);
    }

    let words = args
        .split([' ', '\t', '='])
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>();

    match words.as_slice() {
        ["lang", lang] => Some(language(lang)),
        ["lang"] if args.trim_end().ends_with('=') => Some(None),
        words if words.len() % 2 == 0 => Some(None),
        _ => None,
    }
}

fn language(lang: &str) -> Option<String> {
    let lang = lang
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '-'))
        .collect::<String>()
        .to_lowercase();

    if lang.is_empty() { None } else { Some(lang) }
}

peg::parser! {
    grammar legacy(code_ends: &HashMap<usize, usize>, resolve: &dyn Fn(&str, &str) -> Option<Link>) for str {
        pub rule tokens() -> Vec<Token<'input>>
            = token()*

        rule token() -> Token<'input>
            = signature()
            / line_break() { Token::Break }
            / "\u{7f}" { Token::Quote }
            / code()
            / directive()
            / text:$([^ '<' | '[' | '\u{7f}']+) { Token::Text(text) }
            / text:$([_]) { Token::Text(text) }

        rule line_break()
            = "<br" " "? "/>"

        rule signature() -> Token<'input>
            = line_break() "-- " line_break() { Token::Signature }

        rule code() -> Token<'input>
            = source:$(start:position!() "[code" code_args() "]" code_body(start) "[/code]") {?
                code(source).ok_or("valid code")
            }

        rule code_args()
            = ([' ' | '\t' | '='] [^ ']' | '<']*)?

        rule code_body(start: usize)
            = #{|_, pos| match code_ends.get(&start) {
                Some(&end) if end >= pos => peg::RuleResult::Matched(end, ()),
                _ => peg::RuleResult::Failed,
            }}

        rule directive() -> Token<'input>
            = "[" name:$(['a'..='z' | 'A'..='Z'] ['a'..='z' | 'A'..='Z' | '0'..='9']*) ":" param:parameter() "]" {?
                resolve(name, param).map(Token::Link).ok_or("valid directive")
            }

        rule parameter() -> &'input str
            = $(("\\]" / [^ ']' | '<' | '\n' | '\r'])*<1, 1024>)
    }
}
