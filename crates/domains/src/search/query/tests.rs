/* Copyright 2026 Christian Kruse
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU Affero General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU Affero General Public License for more details.
 *
 * You should have received a copy of the GNU Affero General Public License
 * along with this program.  If not, see <https://www.gnu.org/licenses/>.
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 */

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
