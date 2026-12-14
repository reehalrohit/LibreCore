// SPDX-License-Identifier: GPL-3.0-only
//! A deliberately limited tokenizer for the LibreCore HTML foundation.

/// An attribute emitted by the experimental tokenizer.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Attribute {
    /// The normalized attribute name.
    pub name: String,
    /// The attribute value, or None for a valueless attribute.
    pub value: Option<String>,
}

/// A token emitted by the experimental tokenizer.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Token {
    /// A doctype declaration. Public and system identifiers are not parsed yet.
    Doctype {
        /// The normalized doctype name.
        name: String,
    },
    /// A start tag and its attributes.
    StartTag {
        /// The normalized tag name.
        name: String,
        /// Attributes in source order.
        attributes: Vec<Attribute>,
        /// Whether the source used the self-closing syntax.
        self_closing: bool,
    },
    /// An end tag.
    EndTag {
        /// The normalized tag name.
        name: String,
    },
    /// A comment.
    Comment {
        /// Comment contents, excluding delimiters.
        data: String,
    },
    /// A text run.
    Text {
        /// Text contents after decoding the supported character-reference subset.
        data: String,
    },
    /// End of input.
    Eof,
}

/// Tokenizes a limited subset of HTML into a sequence ending with Token::Eof.
///
/// Supported in this first milestone: basic start and end tags, quoted and unquoted attribute
/// values, valueless attributes, comments, a simple doctype name, text, and a small set of
/// semicolon-terminated character references. Supported named references are amp, lt, gt, quot,
/// apos and nbsp; decimal and hexadecimal numeric references are also supported. Unknown named
/// references and references without a semicolon are preserved literally. Raw-text states, script
/// data, namespaces, full numeric-reference preprocessing, malformed-input recovery rules and full
/// WHATWG HTML tokenization are not implemented. This function is not a conforming tokenizer.
#[must_use]
pub fn tokenize(input: &str) -> Vec<Token> {
    let characters: Vec<char> = input.chars().collect();
    let mut cursor = 0;
    let mut tokens = Vec::new();

    while cursor < characters.len() {
        if starts_with_ascii_case_insensitive(&characters, cursor, "<!--") {
            tokens.push(parse_comment(&characters, &mut cursor));
        } else if starts_with_ascii_case_insensitive(&characters, cursor, "<!doctype") {
            tokens.push(parse_doctype(&characters, &mut cursor));
        } else if is_end_tag_start(&characters, cursor) {
            tokens.push(parse_end_tag(&characters, &mut cursor));
        } else if is_start_tag_start(&characters, cursor) {
            if let Some(token) = parse_start_tag(&characters, &mut cursor) {
                tokens.push(token);
            }
        } else {
            let start = cursor;
            while cursor < characters.len() && !is_markup_start(&characters, cursor) {
                cursor += 1;
            }
            if start == cursor {
                cursor += 1;
            }
            let raw_text: String = characters[start..cursor].iter().collect();
            tokens.push(Token::Text {
                data: decode_character_references(&raw_text),
            });
        }
    }

    tokens.push(Token::Eof);
    tokens
}

fn starts_with_ascii_case_insensitive(characters: &[char], start: usize, pattern: &str) -> bool {
    pattern.chars().enumerate().all(|(offset, expected)| {
        characters
            .get(start + offset)
            .is_some_and(|actual| actual.eq_ignore_ascii_case(&expected))
    })
}

fn is_start_tag_start(characters: &[char], cursor: usize) -> bool {
    characters.get(cursor) == Some(&'<')
        && characters
            .get(cursor + 1)
            .is_some_and(|character| character.is_ascii_alphabetic())
}

fn is_end_tag_start(characters: &[char], cursor: usize) -> bool {
    characters.get(cursor) == Some(&'<')
        && characters.get(cursor + 1) == Some(&'/')
        && characters
            .get(cursor + 2)
            .is_some_and(|character| character.is_ascii_alphabetic())
}

fn is_markup_start(characters: &[char], cursor: usize) -> bool {
    starts_with_ascii_case_insensitive(characters, cursor, "<!--")
        || starts_with_ascii_case_insensitive(characters, cursor, "<!doctype")
        || is_start_tag_start(characters, cursor)
        || is_end_tag_start(characters, cursor)
}

fn parse_comment(characters: &[char], cursor: &mut usize) -> Token {
    *cursor += 4;
    let start = *cursor;

    while *cursor < characters.len()
        && !starts_with_ascii_case_insensitive(characters, *cursor, "-->")
    {
        *cursor += 1;
    }

    let data = characters[start..*cursor].iter().collect();
    if *cursor < characters.len() {
        *cursor += 3;
    }

    Token::Comment { data }
}

fn parse_doctype(characters: &[char], cursor: &mut usize) -> Token {
    *cursor += "<!doctype".len();
    skip_whitespace(characters, cursor);
    let start = *cursor;

    while *cursor < characters.len()
        && !characters[*cursor].is_ascii_whitespace()
        && characters[*cursor] != '>'
    {
        *cursor += 1;
    }

    let name = characters[start..*cursor]
        .iter()
        .collect::<String>()
        .to_ascii_lowercase();

    skip_until_tag_end(characters, cursor);
    Token::Doctype { name }
}

fn parse_end_tag(characters: &[char], cursor: &mut usize) -> Token {
    *cursor += 2;
    skip_whitespace(characters, cursor);
    let start = *cursor;

    while *cursor < characters.len()
        && !characters[*cursor].is_ascii_whitespace()
        && characters[*cursor] != '>'
    {
        *cursor += 1;
    }

    let name = characters[start..*cursor]
        .iter()
        .collect::<String>()
        .to_ascii_lowercase();

    skip_until_tag_end(characters, cursor);
    Token::EndTag { name }
}

fn parse_start_tag(characters: &[char], cursor: &mut usize) -> Option<Token> {
    *cursor += 1;
    let name_start = *cursor;

    while *cursor < characters.len() && is_tag_name_character(characters[*cursor]) {
        *cursor += 1;
    }

    if name_start == *cursor {
        return None;
    }

    let name = characters[name_start..*cursor]
        .iter()
        .collect::<String>()
        .to_ascii_lowercase();
    let mut attributes = Vec::new();

    loop {
        skip_whitespace(characters, cursor);

        match characters.get(*cursor) {
            Some('>') => {
                *cursor += 1;
                return Some(Token::StartTag {
                    name,
                    attributes,
                    self_closing: false,
                });
            }
            Some('/') if characters.get(*cursor + 1) == Some(&'>') => {
                *cursor += 2;
                return Some(Token::StartTag {
                    name,
                    attributes,
                    self_closing: true,
                });
            }
            None => {
                return Some(Token::StartTag {
                    name,
                    attributes,
                    self_closing: false,
                });
            }
            _ => {}
        }

        let attribute_start = *cursor;
        while *cursor < characters.len()
            && !characters[*cursor].is_ascii_whitespace()
            && !matches!(characters[*cursor], '=' | '>' | '/')
        {
            *cursor += 1;
        }

        if attribute_start == *cursor {
            *cursor += 1;
            continue;
        }

        let attribute_name = characters[attribute_start..*cursor]
            .iter()
            .collect::<String>()
            .to_ascii_lowercase();

        skip_whitespace(characters, cursor);
        let value = if characters.get(*cursor) == Some(&'=') {
            *cursor += 1;
            skip_whitespace(characters, cursor);
            Some(parse_attribute_value(characters, cursor))
        } else {
            None
        };

        attributes.push(Attribute {
            name: attribute_name,
            value,
        });
    }
}

fn parse_attribute_value(characters: &[char], cursor: &mut usize) -> String {
    let raw_value: String = match characters.get(*cursor).copied() {
        Some(quote @ ('\'' | '"')) => {
            *cursor += 1;
            let start = *cursor;
            while *cursor < characters.len() && characters[*cursor] != quote {
                *cursor += 1;
            }
            let value: String = characters[start..*cursor].iter().collect();
            if *cursor < characters.len() {
                *cursor += 1;
            }
            value
        }
        _ => {
            let start = *cursor;
            while *cursor < characters.len()
                && !characters[*cursor].is_ascii_whitespace()
                && characters[*cursor] != '>'
            {
                *cursor += 1;
            }
            characters[start..*cursor].iter().collect()
        }
    };

    decode_character_references(&raw_value)
}

fn decode_character_references(input: &str) -> String {
    let characters: Vec<char> = input.chars().collect();
    let mut output = String::with_capacity(input.len());
    let mut cursor = 0;

    while cursor < characters.len() {
        if characters[cursor] != '&' {
            output.push(characters[cursor]);
            cursor += 1;
            continue;
        }

        if let Some((decoded, next_cursor)) = decode_reference_at(&characters, cursor) {
            output.push(decoded);
            cursor = next_cursor;
        } else {
            output.push('&');
            cursor += 1;
        }
    }

    output
}

fn decode_reference_at(characters: &[char], ampersand: usize) -> Option<(char, usize)> {
    let next = ampersand + 1;
    if characters.get(next) == Some(&'#') {
        return decode_numeric_reference(characters, ampersand);
    }

    const NAMED_REFERENCES: [(&str, char); 6] = [
        ("amp;", '&'),
        ("lt;", '<'),
        ("gt;", '>'),
        ("quot;", '"'),
        ("apos;", '\''),
        ("nbsp;", '\u{00a0}'),
    ];

    for (name, value) in NAMED_REFERENCES {
        let end = next + name.chars().count();
        if let Some(candidate) = characters.get(next..end) {
            let candidate: String = candidate.iter().collect();
            if candidate == name {
                return Some((value, end));
            }
        }
    }

    None
}

fn decode_numeric_reference(characters: &[char], ampersand: usize) -> Option<(char, usize)> {
    let mut cursor = ampersand + 2;
    let radix = if matches!(characters.get(cursor), Some('x' | 'X')) {
        cursor += 1;
        16
    } else {
        10
    };
    let digits_start = cursor;

    while characters.get(cursor).is_some_and(|character| {
        if radix == 16 {
            character.is_ascii_hexdigit()
        } else {
            character.is_ascii_digit()
        }
    }) {
        cursor += 1;
    }

    if cursor == digits_start || characters.get(cursor) != Some(&';') {
        return None;
    }

    let digits: String = characters[digits_start..cursor].iter().collect();
    let code_point = u32::from_str_radix(&digits, radix).ok()?;
    let decoded = if code_point == 0 {
        '\u{fffd}'
    } else {
        char::from_u32(code_point).unwrap_or('\u{fffd}')
    };
    Some((decoded, cursor + 1))
}

fn is_tag_name_character(character: char) -> bool {
    character.is_ascii_alphanumeric() || matches!(character, '-' | ':' | '_')
}

fn skip_whitespace(characters: &[char], cursor: &mut usize) {
    while characters
        .get(*cursor)
        .is_some_and(|character| character.is_ascii_whitespace())
    {
        *cursor += 1;
    }
}

fn skip_until_tag_end(characters: &[char], cursor: &mut usize) {
    while *cursor < characters.len() && characters[*cursor] != '>' {
        *cursor += 1;
    }
    if *cursor < characters.len() {
        *cursor += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::{tokenize, Attribute, Token};

    #[test]
    fn tokenizes_doctype_tags_text_and_end_of_file() {
        assert_eq!(
            tokenize("<!doctype html><P>Hello</P>"),
            vec![
                Token::Doctype {
                    name: "html".to_owned()
                },
                Token::StartTag {
                    name: "p".to_owned(),
                    attributes: vec![],
                    self_closing: false
                },
                Token::Text {
                    data: "Hello".to_owned()
                },
                Token::EndTag {
                    name: "p".to_owned()
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn reads_quoted_unquoted_and_valueless_attributes() {
        assert_eq!(
            tokenize("<a ID='main' href=/home disabled>"),
            vec![
                Token::StartTag {
                    name: "a".to_owned(),
                    attributes: vec![
                        Attribute {
                            name: "id".to_owned(),
                            value: Some("main".to_owned())
                        },
                        Attribute {
                            name: "href".to_owned(),
                            value: Some("/home".to_owned())
                        },
                        Attribute {
                            name: "disabled".to_owned(),
                            value: None
                        }
                    ],
                    self_closing: false
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn recognizes_comments_and_self_closing_syntax() {
        assert_eq!(
            tokenize("<!--note--><img src='x' />"),
            vec![
                Token::Comment {
                    data: "note".to_owned()
                },
                Token::StartTag {
                    name: "img".to_owned(),
                    attributes: vec![Attribute {
                        name: "src".to_owned(),
                        value: Some("x".to_owned())
                    }],
                    self_closing: true
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn preserves_unicode_text() {
        assert_eq!(
            tokenize("नमस्ते <p>世界</p>"),
            vec![
                Token::Text {
                    data: "नमस्ते ".to_owned()
                },
                Token::StartTag {
                    name: "p".to_owned(),
                    attributes: vec![],
                    self_closing: false
                },
                Token::Text {
                    data: "世界".to_owned()
                },
                Token::EndTag {
                    name: "p".to_owned()
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn decodes_named_references_in_text() {
        assert_eq!(
            tokenize("A &amp; B &lt;C&gt; &quot;D&quot; &apos;E&apos; &nbsp;"),
            vec![
                Token::Text {
                    data: "A & B <C> \"D\" 'E' \u{00a0}".to_owned()
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn decodes_short_named_references_at_end_of_text() {
        assert_eq!(
            tokenize("end &lt;"),
            vec![
                Token::Text {
                    data: "end <".to_owned()
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn decodes_decimal_and_hexadecimal_numeric_references() {
        assert_eq!(
            tokenize("&#65; &#x42; &#X1F600;"),
            vec![
                Token::Text {
                    data: "A B 😀".to_owned()
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn replaces_invalid_numeric_code_points() {
        assert_eq!(
            tokenize("&#0; &#xD800; &#x110000;"),
            vec![
                Token::Text {
                    data: "\u{fffd} \u{fffd} \u{fffd}".to_owned()
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn leaves_unknown_or_unterminated_references_unchanged() {
        assert_eq!(
            tokenize("&unknown; &#12 &amp"),
            vec![
                Token::Text {
                    data: "&unknown; &#12 &amp".to_owned()
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn decodes_character_references_in_attribute_values() {
        assert_eq!(
            tokenize("<a title='Tom &amp; Jerry' data-value=&#x31;>"),
            vec![
                Token::StartTag {
                    name: "a".to_owned(),
                    attributes: vec![
                        Attribute {
                            name: "title".to_owned(),
                            value: Some("Tom & Jerry".to_owned())
                        },
                        Attribute {
                            name: "data-value".to_owned(),
                            value: Some("1".to_owned())
                        }
                    ],
                    self_closing: false
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn treats_an_unterminated_comment_as_comment_data() {
        assert_eq!(
            tokenize("<!--unfinished"),
            vec![
                Token::Comment {
                    data: "unfinished".to_owned()
                },
                Token::Eof
            ]
        );
    }
}
