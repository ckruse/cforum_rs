use super::{Term, Terms, parse};

fn word(text: &str) -> Term {
    Term {
        text: text.to_owned(),
        phrase: false,
    }
}

fn phrase(text: &str) -> Term {
    Term {
        text: text.to_owned(),
        phrase: true,
    }
}

#[test]
fn parses_signs_phrases_and_field_prefixes() {
    let query = parse(r#"foo -"bar baz" author:-alice +title:"say \"hi\"" tag:HTML body:css*"#);

    assert_eq!(
        query.all,
        Terms {
            include: vec![word("foo")],
            exclude: vec![phrase("bar baz")],
        }
    );
    assert_eq!(
        query.author,
        Terms {
            include: vec![],
            exclude: vec![word("alice")],
        }
    );
    assert_eq!(query.title.include, vec![phrase("say \"hi\"")]);
    assert_eq!(query.tags.include, vec![word("HTML")]);
    assert_eq!(query.content.include, vec![word("css*")]);
}

#[test]
fn drops_empty_terms() {
    assert!(parse(r#"- "" + author:"#).is_empty());
}

#[test]
fn tsquery_quotes_negates_and_prefixes() {
    let query = parse(r"html* -css o'reilly back\slash *");

    assert_eq!(query.all.tsquery(), r"'html':* & 'o''reilly' & 'back\\slash' & '*' & !'css'");
}
