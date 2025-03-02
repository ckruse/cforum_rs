use std::sync::LazyLock;

use cf_markdown::{Config, allowlist, render};
use regex::Regex;
use url::Url;

#[derive(serde::Deserialize)]
struct Fixture {
    id: i64,
    markdown: String,
    config: FixtureConfig,
    html: String,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct FixtureConfig {
    follow_whitelist: Vec<String>,
    base: String,
}

const DEVIATIONS: &[(i64, &str)] = &[
    (1654957, "cfmarkdown applied an IAL inside link text a second time, to the element before the link"),
    (1675500, "markdown-it 13 dropped escaped characters (`\\[…\\]`) from image alt texts"),
    (1639931, "formulas ($$…$$) are marked up for temml instead of being left to MathJax"),
    (1640985, "formulas ($$…$$) are marked up for temml instead of being left to MathJax"),
];

static CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)(<code[^>]*>)(.*?)(</code>)").unwrap());
static TOKEN_SPAN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"<span class="token[^"]*"(?: title="[^"]*"+)?>|</span>"#).unwrap());
static CODE_LABEL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"<pre class="code-block" tabindex="0" aria-label="Codeblock[^"]*""#).unwrap());
static FOOTNOTE_LABEL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#" aria-label="Fußnote \d+""#).unwrap());

fn without_highlighting(html: &str) -> String {
    CODE.replace_all(html, |c: &regex::Captures| {
        let code = TOKEN_SPAN.replace_all(&c[2], "");
        format!("{}{}{}", &c[1], code.replace("&gt;", ">").replace("&quot;", "\""), &c[3])
    })
    .into_owned()
}

fn without_a11y_additions(html: &str) -> String {
    let html = FOOTNOTE_LABEL.replace_all(html, "");

    CODE_LABEL
        .replace_all(&html, "<pre")
        .replace(r#"<div class="table-scroll" tabindex="0" role="region" aria-label="Tabelle">"#, "")
        .replace("</table>\n</div>\n", "</table>\n")
        .replace(r#" aria-label="Zurück zum Text""#, "")
}

#[test]
fn renders_like_the_reference_renderer() {
    let fixtures = include_str!("fixtures/parity.jsonl")
        .lines()
        .map(|l| serde_json::from_str::<Fixture>(l).unwrap())
        .collect::<Vec<_>>();
    assert!(fixtures.len() > 100);

    let mut mismatches = vec![];
    let mut unchanged_deviations = vec![];

    for fixture in &fixtures {
        let config = Config {
            follow_allowlist: allowlist(&fixture.config.follow_whitelist),
            link_target_blank: false,
            base: Url::parse(&fixture.config.base).unwrap(),
            html: false,
            header_start_index: 3,
        };

        let html = without_highlighting(&without_a11y_additions(&render(&fixture.markdown, &config, None, &[])));
        let expected = without_highlighting(&fixture.html);
        let differs = html != expected;
        let deliberate = DEVIATIONS.iter().any(|(id, _)| *id == fixture.id);

        if differs && !deliberate {
            if std::env::var("PARITY_DIFF").is_ok_and(|v| v == fixture.id.to_string() || v == "all") {
                eprintln!("=== {} ===\n--- expected\n{expected}\n--- got\n{html}", fixture.id);
            }

            mismatches.push(fixture.id);
        } else if deliberate && !differs {
            unchanged_deviations.push(fixture.id);
        }
    }

    assert!(mismatches.is_empty(), "{} differences for postings {mismatches:?}", mismatches.len());
    assert!(
        unchanged_deviations.is_empty(),
        "listed as deviations but rendered like the reference: {unchanged_deviations:?}"
    );
}
