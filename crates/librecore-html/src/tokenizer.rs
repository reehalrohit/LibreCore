// SPDX-License-Identifier: GPL-3.0-only
//! A deliberately limited tokenizer for the LibreCore HTML foundation.

use std::collections::HashSet;

use crate::named_entities::{MAX_NAME_LENGTH, NAMED_REFERENCES};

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
    /// A doctype declaration with its optional public and system identifiers.
    Doctype {
        /// The normalized doctype name.
        name: String,
        /// The public identifier, when a quoted identifier was present.
        public_id: Option<String>,
        /// The system identifier, when a quoted identifier was present.
        system_id: Option<String>,
        /// Whether malformed syntax requires quirks mode during tree construction.
        force_quirks: bool,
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

/// States used by the tokenizer's character-data dispatch.
///
/// The tag and attribute subroutines below implement their own local transitions. RCDATA,
/// RAWTEXT, script-data and plaintext are explicit top-level states so their different character
/// reference and end-tag behavior is not hidden inside the Data-state dispatcher.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TokenizerState {
    Data,
    Rcdata,
    Rawtext,
    ScriptData,
    Plaintext,
}

fn special_state_for_tag(name: &str) -> Option<TokenizerState> {
    match name {
        "title" | "textarea" => Some(TokenizerState::Rcdata),
        "style" | "xmp" | "iframe" | "noembed" | "noframes" => Some(TokenizerState::Rawtext),
        "script" => Some(TokenizerState::ScriptData),
        "plaintext" => Some(TokenizerState::Plaintext),
        _ => None,
    }
}

/// Tokenizes the supported HTML subset into a sequence ending with Token::Eof.
///
/// This state-driven implementation remains partial: tag/attribute parsing, comment parsing,
/// doctype parsing and character references are not a complete transcription of the WHATWG
/// tokenizer. Script-data dash/dash-dash transitions and several other detailed substates remain
/// approximations.
#[must_use]
pub fn tokenize(input: &str) -> Vec<Token> {
    // HTML input-stream preprocessing replaces CRLF and lone CR with LF, and replaces
    // null characters with U+FFFD before any tokenizer state consumes the stream.
    let mut characters = Vec::with_capacity(input.chars().count());
    let mut input_characters = input.chars().peekable();
    while let Some(character) = input_characters.next() {
        match character {
            '\r' => {
                if input_characters.peek() == Some(&'\n') {
                    input_characters.next();
                }
                characters.push('\n');
            }
            '\0' => characters.push('\u{fffd}'),
            other => characters.push(other),
        }
    }
    let mut cursor = 0;
    let mut tokens = Vec::new();
    let mut state = TokenizerState::Data;
    let mut special_tag: Option<String> = None;

    while cursor < characters.len() {
        match state {
            TokenizerState::Data => {
                if starts_with_ascii_case_insensitive(&characters, cursor, "<!--") {
                    tokens.push(parse_comment(&characters, &mut cursor));
                } else if is_doctype_start(&characters, cursor) {
                    tokens.push(parse_doctype(&characters, &mut cursor));
                } else if is_bogus_comment_start(&characters, cursor) {
                    tokens.push(parse_bogus_comment(&characters, &mut cursor));
                } else if is_end_tag_start(&characters, cursor) {
                    if let Some(token) = parse_end_tag(&characters, &mut cursor) {
                        tokens.push(token);
                    }
                } else if characters.get(cursor) == Some(&'<')
                    && characters.get(cursor + 1) == Some(&'/')
                    && cursor + 2 < characters.len()
                {
                    // WHATWG §13.2.5.7 (end tag open state): '</>' emits nothing;
                    // '</' followed by a non-ASCII-alpha, non-'>' char opens a bogus comment.
                    if characters[cursor + 2] == '>' {
                        cursor += 3;
                    } else {
                        tokens.push(parse_bogus_comment(&characters, &mut cursor));
                    }
                } else if is_start_tag_start(&characters, cursor) {
                    if let Some(token) = parse_start_tag(&characters, &mut cursor) {
                        // The self-closing flag on non-void HTML elements is not
                        // honored by the tree builder. Special text elements therefore still
                        // switch tokenizer state for source such as <script/> and <title/>.
                        let transition = match &token {
                            Token::StartTag { name, .. } => {
                                special_state_for_tag(name).map(|next| (next, name.clone()))
                            }
                            _ => None,
                        };
                        tokens.push(token);
                        if let Some((next_state, tag_name)) = transition {
                            state = next_state;
                            special_tag = Some(tag_name);
                        }
                    }
                } else {
                    let text_start = cursor;
                    while cursor < characters.len() && !is_markup_start(&characters, cursor) {
                        cursor += 1;
                    }
                    if text_start == cursor {
                        cursor += 1;
                    }
                    tokens.push(Token::Text {
                        data: decode_character_references_from_chars(
                            &characters[text_start..cursor],
                            false,
                        ),
                    });
                }
            }
            special_state @ (TokenizerState::Rcdata
            | TokenizerState::Rawtext
            | TokenizerState::ScriptData
            | TokenizerState::Plaintext) => {
                let Some(tag_name) = special_tag.take() else {
                    // Defensive recovery for an invalid internal state.
                    state = TokenizerState::Data;
                    continue;
                };
                if special_state == TokenizerState::ScriptData {
                    consume_script_data(&characters, &mut cursor, &tag_name, &mut tokens);
                } else {
                    let decode_references = special_state == TokenizerState::Rcdata;
                    consume_special_text(
                        &characters,
                        &mut cursor,
                        &tag_name,
                        decode_references,
                        special_state == TokenizerState::Plaintext,
                        &mut tokens,
                    );
                }
                state = TokenizerState::Data;
            }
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

fn is_bogus_comment_start(characters: &[char], cursor: usize) -> bool {
    characters.get(cursor) == Some(&'<')
        && (characters.get(cursor + 1) == Some(&'?')
            || (characters.get(cursor + 1) == Some(&'!')
                && !starts_with_ascii_case_insensitive(characters, cursor, "<!--")
                && !is_doctype_start(characters, cursor)))
}

fn is_doctype_start(characters: &[char], cursor: usize) -> bool {
    // The DOCTYPE keyword is recognized without requiring a following delimiter.
    // Missing whitespace is a parse error handled by the doctype-name state; the
    // following character still belongs to the doctype name.
    starts_with_ascii_case_insensitive(characters, cursor, "<!doctype")
}

fn is_markup_start(characters: &[char], cursor: usize) -> bool {
    starts_with_ascii_case_insensitive(characters, cursor, "<!--")
        || is_doctype_start(characters, cursor)
        || is_bogus_comment_start(characters, cursor)
        || is_start_tag_start(characters, cursor)
        || is_end_tag_start(characters, cursor)
        || (characters.get(cursor) == Some(&'<')
            && characters.get(cursor + 1) == Some(&'/')
            && cursor + 2 < characters.len())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ScriptDataMode {
    Data,
    LessThanSign,
    EscapeStart,
    EscapeStartDash,
    Escaped,
    EscapedDash,
    EscapedDashDash,
    EscapedLessThanSign,
    DoubleEscapeStart,
    DoubleEscaped,
    DoubleEscapedDash,
    DoubleEscapedDashDash,
    DoubleEscapedLessThanSign,
    DoubleEscapeEnd,
}

/// Consumes script data using the script-data, escaped, and double-escaped state graph.
///
/// The temporary buffer is used by the double-escape start/end states. Appropriate end tags
/// terminate script data and escaped script data; the same marker in double-escaped data only
/// returns the tokenizer to the escaped state. This remains a tokenizer subset: parse-error
/// reporting and the complete generic tag-building state machine are not implemented.
fn consume_script_data(
    characters: &[char],
    cursor: &mut usize,
    tag_name: &str,
    tokens: &mut Vec<Token>,
) {
    let text_start = *cursor;
    let mut mode = ScriptDataMode::Data;
    let mut temporary_buffer = String::new();

    while *cursor < characters.len() {
        let character = characters[*cursor];
        match mode {
            ScriptDataMode::Data => {
                if character == '<' {
                    *cursor += 1;
                    mode = ScriptDataMode::LessThanSign;
                } else {
                    *cursor += 1;
                }
            }
            ScriptDataMode::LessThanSign => match character {
                '/' if is_appropriate_special_end_tag(characters, *cursor - 1, tag_name) => {
                    *cursor -= 1;
                    break;
                }
                '/' if is_incomplete_special_end_tag_at_eof(characters, *cursor - 1, tag_name) => {
                    *cursor -= 1;
                    break;
                }
                '!' => {
                    *cursor += 1;
                    mode = ScriptDataMode::EscapeStart;
                }
                _ => mode = ScriptDataMode::Data,
            },
            ScriptDataMode::EscapeStart => {
                if character == '-' {
                    *cursor += 1;
                    mode = ScriptDataMode::EscapeStartDash;
                } else {
                    mode = ScriptDataMode::Data;
                }
            }
            ScriptDataMode::EscapeStartDash => {
                if character == '-' {
                    *cursor += 1;
                    mode = ScriptDataMode::EscapedDashDash;
                } else {
                    mode = ScriptDataMode::Data;
                }
            }
            ScriptDataMode::Escaped => match character {
                '-' => {
                    *cursor += 1;
                    mode = ScriptDataMode::EscapedDash;
                }
                '<' => {
                    *cursor += 1;
                    mode = ScriptDataMode::EscapedLessThanSign;
                }
                _ => *cursor += 1,
            },
            ScriptDataMode::EscapedDash => match character {
                '-' => {
                    *cursor += 1;
                    mode = ScriptDataMode::EscapedDashDash;
                }
                '<' => {
                    *cursor += 1;
                    mode = ScriptDataMode::EscapedLessThanSign;
                }
                _ => {
                    *cursor += 1;
                    mode = ScriptDataMode::Escaped;
                }
            },
            ScriptDataMode::EscapedDashDash => match character {
                '-' => *cursor += 1,
                '<' => {
                    *cursor += 1;
                    mode = ScriptDataMode::EscapedLessThanSign;
                }
                '>' => {
                    *cursor += 1;
                    mode = ScriptDataMode::Data;
                }
                _ => {
                    *cursor += 1;
                    mode = ScriptDataMode::Escaped;
                }
            },
            ScriptDataMode::EscapedLessThanSign => match character {
                '/' if is_appropriate_special_end_tag(characters, *cursor - 1, tag_name) => {
                    *cursor -= 1;
                    break;
                }
                '/' if is_incomplete_special_end_tag_at_eof(characters, *cursor - 1, tag_name) => {
                    *cursor -= 1;
                    break;
                }
                value if value.is_ascii_alphabetic() => {
                    temporary_buffer.clear();
                    mode = ScriptDataMode::DoubleEscapeStart;
                }
                _ => mode = ScriptDataMode::Escaped,
            },
            ScriptDataMode::DoubleEscapeStart => {
                if character.is_ascii_alphabetic() {
                    temporary_buffer.push(character.to_ascii_lowercase());
                    *cursor += 1;
                } else if is_html_whitespace(character) || matches!(character, '/' | '>') {
                    *cursor += 1;
                    mode = if temporary_buffer == tag_name {
                        ScriptDataMode::DoubleEscaped
                    } else {
                        ScriptDataMode::Escaped
                    };
                } else {
                    mode = ScriptDataMode::Escaped;
                }
            }
            ScriptDataMode::DoubleEscaped => match character {
                '-' => {
                    *cursor += 1;
                    mode = ScriptDataMode::DoubleEscapedDash;
                }
                '<' => {
                    *cursor += 1;
                    mode = ScriptDataMode::DoubleEscapedLessThanSign;
                }
                _ => *cursor += 1,
            },
            ScriptDataMode::DoubleEscapedDash => match character {
                '-' => {
                    *cursor += 1;
                    mode = ScriptDataMode::DoubleEscapedDashDash;
                }
                '<' => {
                    *cursor += 1;
                    mode = ScriptDataMode::DoubleEscapedLessThanSign;
                }
                _ => {
                    *cursor += 1;
                    mode = ScriptDataMode::DoubleEscaped;
                }
            },
            ScriptDataMode::DoubleEscapedDashDash => match character {
                '-' => *cursor += 1,
                '<' => {
                    *cursor += 1;
                    mode = ScriptDataMode::DoubleEscapedLessThanSign;
                }
                '>' => {
                    *cursor += 1;
                    mode = ScriptDataMode::Data;
                }
                _ => {
                    *cursor += 1;
                    mode = ScriptDataMode::DoubleEscaped;
                }
            },
            ScriptDataMode::DoubleEscapedLessThanSign => {
                if character == '/' {
                    temporary_buffer.clear();
                    *cursor += 1;
                    mode = ScriptDataMode::DoubleEscapeEnd;
                } else {
                    mode = ScriptDataMode::DoubleEscaped;
                }
            }
            ScriptDataMode::DoubleEscapeEnd => {
                if character.is_ascii_alphabetic() {
                    temporary_buffer.push(character.to_ascii_lowercase());
                    *cursor += 1;
                } else if is_html_whitespace(character) || matches!(character, '/' | '>') {
                    *cursor += 1;
                    mode = if temporary_buffer == tag_name {
                        ScriptDataMode::Escaped
                    } else {
                        ScriptDataMode::DoubleEscaped
                    };
                } else {
                    mode = ScriptDataMode::DoubleEscaped;
                }
            }
        }
    }

    if text_start < *cursor {
        tokens.push(Token::Text {
            data: characters[text_start..*cursor].iter().collect(),
        });
    }

    if *cursor < characters.len() {
        if let Some(token) = parse_end_tag(characters, cursor) {
            tokens.push(token);
        }
    }
}

/// Consumes special element text up to its matching end-tag candidate.
///
/// This scanner is bounded and still does not implement the full WHATWG tokenizer state graph.
fn consume_special_text(
    characters: &[char],
    cursor: &mut usize,
    tag_name: &str,
    decode_references: bool,
    plaintext: bool,
    tokens: &mut Vec<Token>,
) {
    let text_start = *cursor;

    if plaintext {
        *cursor = characters.len();
    } else {
        while *cursor < characters.len()
            && !is_appropriate_special_end_tag(characters, *cursor, tag_name)
            && !is_incomplete_special_end_tag_at_eof(characters, *cursor, tag_name)
        {
            *cursor += 1;
        }
    }

    if text_start < *cursor {
        let raw_text: String = characters[text_start..*cursor].iter().collect();
        let data = if decode_references {
            decode_character_references(&raw_text, false)
        } else {
            raw_text
        };
        tokens.push(Token::Text { data });
    }

    if *cursor < characters.len() {
        if let Some(token) = parse_end_tag(characters, cursor) {
            tokens.push(token);
        }
    }
}

/// Detects an unfinished matching end-tag token at EOF.
///
/// In RCDATA and RAWTEXT, once an end-tag name begins with the appropriate element
/// name, EOF abandons the pending token rather than emitting its consumed characters.
fn is_incomplete_special_end_tag_at_eof(
    characters: &[char],
    cursor: usize,
    tag_name: &str,
) -> bool {
    if characters.get(cursor) != Some(&'<') || characters.get(cursor + 1) != Some(&'/') {
        return false;
    }

    let remaining = &characters[cursor + 2..];
    !remaining.is_empty()
        && remaining.len() <= tag_name.chars().count()
        && remaining
            .iter()
            .zip(tag_name.chars())
            .all(|(actual, expected)| actual.eq_ignore_ascii_case(&expected))
}

/// Checks for a matching end tag with a valid name boundary.
fn is_appropriate_special_end_tag(characters: &[char], cursor: usize, tag_name: &str) -> bool {
    if characters.get(cursor) != Some(&'<')
        || characters.get(cursor + 1) != Some(&'/')
        || !starts_with_ascii_case_insensitive(characters, cursor + 2, tag_name)
    {
        return false;
    }

    let name_end = cursor + 2 + tag_name.chars().count();
    characters
        .get(name_end)
        .is_some_and(|character| is_html_whitespace(*character) || matches!(character, '>' | '/'))
}

/// Parses malformed declarations and processing-instruction-like input as a bogus comment.
fn parse_bogus_comment(characters: &[char], cursor: &mut usize) -> Token {
    // For processing-instruction-like input, retain the question mark as comment data.
    *cursor += if characters.get(*cursor + 1) == Some(&'?') {
        1
    } else {
        2
    };
    let start = *cursor;
    while *cursor < characters.len() && characters[*cursor] != '>' {
        *cursor += 1;
    }
    let data = characters[start..*cursor].iter().collect();
    if *cursor < characters.len() {
        *cursor += 1;
    }
    Token::Comment { data }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CommentState {
    Start,
    StartDash,
    Comment,
    LessThanSign,
    LessThanSignBang,
    LessThanSignBangDash,
    LessThanSignBangDashDash,
    EndDash,
    End,
    EndBang,
}

/// Runs the WHATWG comment-state transitions over the preprocessed input stream.
/// EOF in any comment state emits the comment accumulated so far.
fn parse_comment(characters: &[char], cursor: &mut usize) -> Token {
    *cursor += 4;
    let mut data = String::new();
    let mut state = CommentState::Start;

    while *cursor < characters.len() {
        let character = characters[*cursor];
        *cursor += 1;

        match state {
            CommentState::Start => match character {
                '-' => state = CommentState::StartDash,
                '>' => {
                    break;
                }
                _ => {
                    data.push(character);
                    state = CommentState::Comment;
                }
            },
            CommentState::StartDash => match character {
                '-' => state = CommentState::End,
                '>' => {
                    break;
                }
                _ => {
                    data.push('-');
                    state = CommentState::Comment;
                    *cursor -= 1;
                }
            },
            CommentState::Comment => match character {
                '<' => {
                    data.push('<');
                    state = CommentState::LessThanSign;
                }
                '-' => state = CommentState::EndDash,
                _ => data.push(character),
            },
            CommentState::LessThanSign => match character {
                '!' => {
                    data.push('!');
                    state = CommentState::LessThanSignBang;
                }
                '<' => data.push('<'),
                _ => {
                    state = CommentState::Comment;
                    *cursor -= 1;
                }
            },
            CommentState::LessThanSignBang => {
                if character == '-' {
                    state = CommentState::LessThanSignBangDash;
                } else {
                    state = CommentState::Comment;
                    *cursor -= 1;
                }
            }
            CommentState::LessThanSignBangDash => {
                if character == '-' {
                    state = CommentState::LessThanSignBangDashDash;
                } else {
                    state = CommentState::EndDash;
                    *cursor -= 1;
                }
            }
            CommentState::LessThanSignBangDashDash => {
                // Both EOF and ordinary input are reconsumed in the comment end
                // state. That state alone decides whether pending dashes are data.
                state = CommentState::End;
                *cursor -= 1;
            }
            CommentState::EndDash => match character {
                '-' => state = CommentState::End,
                _ => {
                    data.push('-');
                    state = CommentState::Comment;
                    *cursor -= 1;
                }
            },
            CommentState::End => match character {
                '>' => {
                    break;
                }
                '!' => state = CommentState::EndBang,
                '-' => data.push('-'),
                _ => {
                    data.push_str("--");
                    state = CommentState::Comment;
                    *cursor -= 1;
                }
            },
            CommentState::EndBang => match character {
                '-' => {
                    data.push_str("--!");
                    state = CommentState::EndDash;
                }
                '>' => {
                    break;
                }
                _ => {
                    data.push_str("--!");
                    state = CommentState::Comment;
                    *cursor -= 1;
                }
            },
        }
    }

    // EOF in any comment state emits the current comment token as-is. Pending
    // delimiter characters are not appended: the WHATWG end-dash, end, and
    // end-bang states all emit without flushing their temporary delimiter.

    Token::Comment { data }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum DoctypeState {
    BeforeName,
    Name,
    AfterName,
    AfterPublicKeyword,
    BeforePublicIdentifier,
    PublicIdentifierDoubleQuoted,
    PublicIdentifierSingleQuoted,
    AfterPublicIdentifier,
    BetweenPublicAndSystemIdentifiers,
    AfterSystemKeyword,
    BeforeSystemIdentifier,
    SystemIdentifierDoubleQuoted,
    SystemIdentifierSingleQuoted,
    AfterSystemIdentifier,
    BogusDoctype,
}

/// Parses the supported doctype token using explicit identifier and recovery states.
///
/// Parses doctype identifiers and preserves the tokenizer's force-quirks signal.
fn parse_doctype(characters: &[char], cursor: &mut usize) -> Token {
    *cursor += "<!doctype".len();
    let mut name = String::new();
    let mut public_id = None;
    let mut system_id = None;
    let mut identifier = String::new();
    let mut state = DoctypeState::BeforeName;
    let mut force_quirks = false;
    let mut closed = false;

    while let Some(character) = characters.get(*cursor).copied() {
        match state {
            DoctypeState::BeforeName => match character {
                value if is_html_whitespace(value) => *cursor += 1,
                '>' => {
                    force_quirks = true;
                    *cursor += 1;
                    closed = true;
                    break;
                }
                _ => {
                    name.push(character.to_ascii_lowercase());
                    *cursor += 1;
                    state = DoctypeState::Name;
                }
            },
            DoctypeState::Name => match character {
                value if is_html_whitespace(value) => {
                    *cursor += 1;
                    state = DoctypeState::AfterName;
                }
                '>' => {
                    *cursor += 1;
                    closed = true;
                    break;
                }
                _ => {
                    name.push(character.to_ascii_lowercase());
                    *cursor += 1;
                }
            },
            DoctypeState::AfterName => match character {
                value if is_html_whitespace(value) => *cursor += 1,
                '>' => {
                    *cursor += 1;
                    closed = true;
                    break;
                }
                _ if starts_with_ascii_case_insensitive(characters, *cursor, "public")
                    && doctype_keyword_has_boundary(characters, *cursor, "public") =>
                {
                    *cursor += "public".len();
                    state = DoctypeState::AfterPublicKeyword;
                }
                _ if starts_with_ascii_case_insensitive(characters, *cursor, "system")
                    && doctype_keyword_has_boundary(characters, *cursor, "system") =>
                {
                    *cursor += "system".len();
                    state = DoctypeState::AfterSystemKeyword;
                }
                _ => {
                    force_quirks = true;
                    state = DoctypeState::BogusDoctype;
                }
            },
            DoctypeState::AfterPublicKeyword => match character {
                value if is_html_whitespace(value) => {
                    *cursor += 1;
                    state = DoctypeState::BeforePublicIdentifier;
                }
                '"' => {
                    identifier.clear();
                    *cursor += 1;
                    state = DoctypeState::PublicIdentifierDoubleQuoted;
                }
                '\'' => {
                    identifier.clear();
                    *cursor += 1;
                    state = DoctypeState::PublicIdentifierSingleQuoted;
                }
                '>' => {
                    force_quirks = true;
                    *cursor += 1;
                    closed = true;
                    break;
                }
                _ => {
                    force_quirks = true;
                    state = DoctypeState::BogusDoctype;
                }
            },
            DoctypeState::BeforePublicIdentifier => match character {
                value if is_html_whitespace(value) => *cursor += 1,
                '"' => {
                    identifier.clear();
                    *cursor += 1;
                    state = DoctypeState::PublicIdentifierDoubleQuoted;
                }
                '\'' => {
                    identifier.clear();
                    *cursor += 1;
                    state = DoctypeState::PublicIdentifierSingleQuoted;
                }
                '>' => {
                    force_quirks = true;
                    *cursor += 1;
                    closed = true;
                    break;
                }
                _ => {
                    force_quirks = true;
                    state = DoctypeState::BogusDoctype;
                }
            },
            DoctypeState::PublicIdentifierDoubleQuoted => {
                if character == '"' {
                    public_id = Some(std::mem::take(&mut identifier));
                    *cursor += 1;
                    state = DoctypeState::AfterPublicIdentifier;
                } else {
                    identifier.push(character);
                    *cursor += 1;
                }
            }
            DoctypeState::PublicIdentifierSingleQuoted => {
                if character == '\'' {
                    public_id = Some(std::mem::take(&mut identifier));
                    *cursor += 1;
                    state = DoctypeState::AfterPublicIdentifier;
                } else {
                    identifier.push(character);
                    *cursor += 1;
                }
            }
            DoctypeState::AfterPublicIdentifier => match character {
                value if is_html_whitespace(value) => {
                    *cursor += 1;
                    state = DoctypeState::BetweenPublicAndSystemIdentifiers;
                }
                '"' => {
                    identifier.clear();
                    *cursor += 1;
                    state = DoctypeState::SystemIdentifierDoubleQuoted;
                }
                '\'' => {
                    identifier.clear();
                    *cursor += 1;
                    state = DoctypeState::SystemIdentifierSingleQuoted;
                }
                '>' => {
                    *cursor += 1;
                    closed = true;
                    break;
                }
                _ => {
                    force_quirks = true;
                    state = DoctypeState::BogusDoctype;
                }
            },
            DoctypeState::BetweenPublicAndSystemIdentifiers => match character {
                value if is_html_whitespace(value) => *cursor += 1,
                '"' => {
                    identifier.clear();
                    *cursor += 1;
                    state = DoctypeState::SystemIdentifierDoubleQuoted;
                }
                '\'' => {
                    identifier.clear();
                    *cursor += 1;
                    state = DoctypeState::SystemIdentifierSingleQuoted;
                }
                '>' => {
                    *cursor += 1;
                    closed = true;
                    break;
                }
                _ => {
                    force_quirks = true;
                    state = DoctypeState::BogusDoctype;
                }
            },
            DoctypeState::AfterSystemKeyword => match character {
                value if is_html_whitespace(value) => {
                    *cursor += 1;
                    state = DoctypeState::BeforeSystemIdentifier;
                }
                '"' => {
                    identifier.clear();
                    *cursor += 1;
                    state = DoctypeState::SystemIdentifierDoubleQuoted;
                }
                '\'' => {
                    identifier.clear();
                    *cursor += 1;
                    state = DoctypeState::SystemIdentifierSingleQuoted;
                }
                '>' => {
                    force_quirks = true;
                    *cursor += 1;
                    closed = true;
                    break;
                }
                _ => {
                    force_quirks = true;
                    state = DoctypeState::BogusDoctype;
                }
            },
            DoctypeState::BeforeSystemIdentifier => match character {
                value if is_html_whitespace(value) => *cursor += 1,
                '"' => {
                    identifier.clear();
                    *cursor += 1;
                    state = DoctypeState::SystemIdentifierDoubleQuoted;
                }
                '\'' => {
                    identifier.clear();
                    *cursor += 1;
                    state = DoctypeState::SystemIdentifierSingleQuoted;
                }
                '>' => {
                    force_quirks = true;
                    *cursor += 1;
                    closed = true;
                    break;
                }
                _ => {
                    force_quirks = true;
                    state = DoctypeState::BogusDoctype;
                }
            },
            DoctypeState::SystemIdentifierDoubleQuoted => {
                if character == '"' {
                    system_id = Some(std::mem::take(&mut identifier));
                    *cursor += 1;
                    state = DoctypeState::AfterSystemIdentifier;
                } else {
                    identifier.push(character);
                    *cursor += 1;
                }
            }
            DoctypeState::SystemIdentifierSingleQuoted => {
                if character == '\'' {
                    system_id = Some(std::mem::take(&mut identifier));
                    *cursor += 1;
                    state = DoctypeState::AfterSystemIdentifier;
                } else {
                    identifier.push(character);
                    *cursor += 1;
                }
            }
            DoctypeState::AfterSystemIdentifier => match character {
                value if is_html_whitespace(value) => *cursor += 1,
                '>' => {
                    *cursor += 1;
                    closed = true;
                    break;
                }
                _ => {
                    force_quirks = true;
                    state = DoctypeState::BogusDoctype;
                }
            },
            DoctypeState::BogusDoctype => {
                force_quirks = true;
                *cursor += 1;
                if character == '>' {
                    closed = true;
                    break;
                }
            }
        }
    }

    if !closed {
        force_quirks = true;
        // The tokenizer appends identifier characters directly to the current token
        // while inside a quoted identifier. Preserve that partial value on EOF even
        // though the closing quote was never encountered.
        match state {
            DoctypeState::PublicIdentifierDoubleQuoted
            | DoctypeState::PublicIdentifierSingleQuoted => {
                public_id = Some(identifier);
            }
            DoctypeState::SystemIdentifierDoubleQuoted
            | DoctypeState::SystemIdentifierSingleQuoted => {
                system_id = Some(identifier);
            }
            _ => {}
        }
    }

    Token::Doctype {
        name,
        public_id,
        system_id,
        force_quirks,
    }
}

fn doctype_keyword_has_boundary(characters: &[char], cursor: usize, keyword: &str) -> bool {
    characters
        .get(cursor + keyword.len())
        .is_some_and(|character| {
            is_html_whitespace(*character) || matches!(character, '\'' | '"' | '>')
        })
}

/// Consumes an end tag, including its ignored attribute-like tail.
///
/// The public EndTag token has no attribute fields, but the tokenizer still tracks quoted
/// values so a greater-than sign inside a quote cannot prematurely terminate the token.
fn parse_end_tag(characters: &[char], cursor: &mut usize) -> Option<Token> {
    parse_tag(characters, cursor, true)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TagState {
    TagName,
    BeforeAttributeName,
    AttributeName,
    AfterAttributeName,
    BeforeAttributeValue,
    AttributeValueDoubleQuoted,
    AttributeValueSingleQuoted,
    AttributeValueUnquoted,
    AfterAttributeValueQuoted,
    SelfClosingStartTag,
}

/// Runs the tag-name and attribute states for a start-tag token.
///
/// Parse errors are recovered by reconsuming the current character in the appropriate
/// state. The public token model intentionally keeps the first duplicate attribute.
fn parse_start_tag(characters: &[char], cursor: &mut usize) -> Option<Token> {
    parse_tag(characters, cursor, false)
}

fn finish_tag(
    is_end_tag: bool,
    name: String,
    attributes: Vec<Attribute>,
    self_closing: bool,
) -> Token {
    if is_end_tag {
        Token::EndTag { name }
    } else {
        Token::StartTag {
            name,
            attributes,
            self_closing,
        }
    }
}

fn parse_tag(characters: &[char], cursor: &mut usize, is_end_tag: bool) -> Option<Token> {
    *cursor += if is_end_tag { 2 } else { 1 };
    let mut name = String::new();
    let mut attributes = Vec::new();
    let mut seen_attributes: Option<HashSet<String>> = None;
    let mut attribute_name = String::new();
    let mut attribute_value = String::new();
    let mut attribute_has_value = false;
    let mut state = TagState::TagName;

    let commit_attribute = |attributes: &mut Vec<Attribute>,
                            seen_attributes: &mut Option<HashSet<String>>,
                            attr_name: &mut String,
                            attr_value: &mut String,
                            has_value: &mut bool| {
        if !is_end_tag {
            let value = (*has_value).then(|| std::mem::take(attr_value));
            push_tag_attribute(attributes, seen_attributes, attr_name, value);
        }
        attr_name.clear();
        attr_value.clear();
        *has_value = false;
    };

    loop {
        let Some(character) = characters.get(*cursor).copied() else {
            // EOF in any tag-construction state emits EOF, not a partially built tag token.
            // Discard the temporary tag and its attributes.
            return None;
        };

        match state {
            TagState::TagName => match character {
                value if is_html_whitespace(value) => {
                    *cursor += 1;
                    state = TagState::BeforeAttributeName;
                }
                '/' => {
                    *cursor += 1;
                    state = TagState::SelfClosingStartTag;
                }
                '>' => {
                    *cursor += 1;
                    return Some(finish_tag(is_end_tag, name, attributes, false));
                }
                _ => {
                    name.push(character.to_ascii_lowercase());
                    *cursor += 1;
                }
            },
            TagState::BeforeAttributeName => match character {
                value if is_html_whitespace(value) => *cursor += 1,
                '/' => {
                    *cursor += 1;
                    state = TagState::SelfClosingStartTag;
                }
                '>' => {
                    *cursor += 1;
                    return Some(finish_tag(is_end_tag, name, attributes, false));
                }
                _ => {
                    attribute_name.clear();
                    attribute_value.clear();
                    attribute_has_value = false;
                    if character == '=' {
                        attribute_name.push('=');
                        *cursor += 1;
                    }
                    state = TagState::AttributeName;
                }
            },
            TagState::AttributeName => match character {
                value if is_html_whitespace(value) => {
                    *cursor += 1;
                    state = TagState::AfterAttributeName;
                }
                '/' => {
                    commit_attribute(
                        &mut attributes,
                        &mut seen_attributes,
                        &mut attribute_name,
                        &mut attribute_value,
                        &mut attribute_has_value,
                    );
                    *cursor += 1;
                    state = TagState::SelfClosingStartTag;
                }
                '=' => {
                    *cursor += 1;
                    attribute_has_value = true;
                    state = TagState::BeforeAttributeValue;
                }
                '>' => {
                    commit_attribute(
                        &mut attributes,
                        &mut seen_attributes,
                        &mut attribute_name,
                        &mut attribute_value,
                        &mut attribute_has_value,
                    );
                    *cursor += 1;
                    return Some(finish_tag(is_end_tag, name, attributes, false));
                }
                _ => {
                    if !is_end_tag {
                        attribute_name.push(character.to_ascii_lowercase());
                    }
                    *cursor += 1;
                }
            },
            TagState::AfterAttributeName => match character {
                value if is_html_whitespace(value) => *cursor += 1,
                '/' => {
                    commit_attribute(
                        &mut attributes,
                        &mut seen_attributes,
                        &mut attribute_name,
                        &mut attribute_value,
                        &mut attribute_has_value,
                    );
                    *cursor += 1;
                    state = TagState::SelfClosingStartTag;
                }
                '=' => {
                    *cursor += 1;
                    attribute_has_value = true;
                    state = TagState::BeforeAttributeValue;
                }
                '>' => {
                    commit_attribute(
                        &mut attributes,
                        &mut seen_attributes,
                        &mut attribute_name,
                        &mut attribute_value,
                        &mut attribute_has_value,
                    );
                    *cursor += 1;
                    return Some(finish_tag(is_end_tag, name, attributes, false));
                }
                _ => {
                    commit_attribute(
                        &mut attributes,
                        &mut seen_attributes,
                        &mut attribute_name,
                        &mut attribute_value,
                        &mut attribute_has_value,
                    );
                    state = TagState::BeforeAttributeName;
                }
            },
            TagState::BeforeAttributeValue => match character {
                value if is_html_whitespace(value) => *cursor += 1,
                '"' => {
                    *cursor += 1;
                    state = TagState::AttributeValueDoubleQuoted;
                }
                '\'' => {
                    *cursor += 1;
                    state = TagState::AttributeValueSingleQuoted;
                }
                '>' => {
                    attribute_has_value = true;
                    commit_attribute(
                        &mut attributes,
                        &mut seen_attributes,
                        &mut attribute_name,
                        &mut attribute_value,
                        &mut attribute_has_value,
                    );
                    *cursor += 1;
                    return Some(finish_tag(is_end_tag, name, attributes, false));
                }
                _ => state = TagState::AttributeValueUnquoted,
            },
            TagState::AttributeValueDoubleQuoted => {
                if character == '"' {
                    *cursor += 1;
                    state = TagState::AfterAttributeValueQuoted;
                } else {
                    if !is_end_tag {
                        attribute_value.push(character);
                    }
                    *cursor += 1;
                }
            }
            TagState::AttributeValueSingleQuoted => {
                if character == '\'' {
                    *cursor += 1;
                    state = TagState::AfterAttributeValueQuoted;
                } else {
                    if !is_end_tag {
                        attribute_value.push(character);
                    }
                    *cursor += 1;
                }
            }
            TagState::AttributeValueUnquoted => match character {
                value if is_html_whitespace(value) => {
                    commit_attribute(
                        &mut attributes,
                        &mut seen_attributes,
                        &mut attribute_name,
                        &mut attribute_value,
                        &mut attribute_has_value,
                    );
                    *cursor += 1;
                    state = TagState::BeforeAttributeName;
                }
                '>' => {
                    commit_attribute(
                        &mut attributes,
                        &mut seen_attributes,
                        &mut attribute_name,
                        &mut attribute_value,
                        &mut attribute_has_value,
                    );
                    *cursor += 1;
                    return Some(finish_tag(is_end_tag, name, attributes, false));
                }
                _ => {
                    if !is_end_tag {
                        attribute_value.push(character);
                    }
                    *cursor += 1;
                }
            },
            TagState::AfterAttributeValueQuoted => match character {
                value if is_html_whitespace(value) => {
                    commit_attribute(
                        &mut attributes,
                        &mut seen_attributes,
                        &mut attribute_name,
                        &mut attribute_value,
                        &mut attribute_has_value,
                    );
                    *cursor += 1;
                    state = TagState::BeforeAttributeName;
                }
                '/' => {
                    commit_attribute(
                        &mut attributes,
                        &mut seen_attributes,
                        &mut attribute_name,
                        &mut attribute_value,
                        &mut attribute_has_value,
                    );
                    *cursor += 1;
                    state = TagState::SelfClosingStartTag;
                }
                '>' => {
                    commit_attribute(
                        &mut attributes,
                        &mut seen_attributes,
                        &mut attribute_name,
                        &mut attribute_value,
                        &mut attribute_has_value,
                    );
                    *cursor += 1;
                    return Some(finish_tag(is_end_tag, name, attributes, false));
                }
                _ => {
                    commit_attribute(
                        &mut attributes,
                        &mut seen_attributes,
                        &mut attribute_name,
                        &mut attribute_value,
                        &mut attribute_has_value,
                    );
                    state = TagState::BeforeAttributeName;
                }
            },
            TagState::SelfClosingStartTag => {
                if character == '>' {
                    *cursor += 1;
                    return Some(finish_tag(is_end_tag, name, attributes, true));
                }
                state = TagState::BeforeAttributeName;
            }
        }
    }
}

fn push_tag_attribute(
    attributes: &mut Vec<Attribute>,
    seen_attributes: &mut Option<HashSet<String>>,
    name: &str,
    value: Option<String>,
) {
    if seen_attributes.is_none() && attributes.len() >= 16 {
        let mut set = HashSet::with_capacity(attributes.len() * 2);
        for existing in attributes.iter() {
            set.insert(existing.name.clone());
        }
        *seen_attributes = Some(set);
    }

    let is_duplicate = match seen_attributes.as_ref() {
        Some(set) => set.contains(name),
        None => attributes.iter().any(|attribute| attribute.name == name),
    };
    if !is_duplicate {
        let owned_name = name.to_owned();
        if let Some(set) = seen_attributes.as_mut() {
            set.insert(owned_name.clone());
        }
        attributes.push(Attribute {
            name: owned_name,
            value: value.map(|raw| decode_character_references(&raw, true)),
        });
    }
}

fn decode_character_references(input: &str, in_attribute: bool) -> String {
    if !input.contains('&') {
        return input.to_owned();
    }
    let characters: Vec<char> = input.chars().collect();
    decode_character_references_from_chars(&characters, in_attribute)
}

fn decode_character_references_from_chars(characters: &[char], in_attribute: bool) -> String {
    let mut output = String::with_capacity(characters.len());
    let mut cursor = 0;

    while cursor < characters.len() {
        if characters[cursor] != '&' {
            output.push(characters[cursor]);
            cursor += 1;
            continue;
        }

        if let Some((decoded, next_cursor)) = decode_reference_at(characters, cursor, in_attribute)
        {
            match decoded {
                DecodedReference::Named(value) => output.push_str(value),
                DecodedReference::Char(character) => output.push(character),
            }
            cursor = next_cursor;
        } else {
            output.push('&');
            cursor += 1;
        }
    }

    output
}

#[derive(Debug, Eq, PartialEq)]
enum DecodedReference {
    Named(&'static str),
    Char(char),
}

#[cfg(test)]
impl PartialEq<&str> for DecodedReference {
    fn eq(&self, other: &&str) -> bool {
        match self {
            Self::Named(value) => value == other,
            Self::Char(character) => {
                let mut buf = [0u8; 4];
                character.encode_utf8(&mut buf) == *other
            }
        }
    }
}

fn decode_reference_at(
    characters: &[char],
    ampersand: usize,
    in_attribute: bool,
) -> Option<(DecodedReference, usize)> {
    let next = ampersand + 1;
    let first = *characters.get(next)?;
    if first == '#' {
        return decode_numeric_reference(characters, ampersand);
    }
    if !first.is_ascii_alphabetic() {
        return None;
    }

    // All named references in the W3C table consist of ASCII alphanumerics followed by an
    // optional trailing ';'. Collect into a small stack buffer to avoid heap allocations.
    let mut buffer = [0u8; MAX_NAME_LENGTH];
    let mut max_len = 0usize;
    let limit = characters.len().saturating_sub(next).min(MAX_NAME_LENGTH);
    while max_len < limit {
        let ch = characters[next + max_len];
        if ch.is_ascii_alphanumeric() {
            buffer[max_len] = ch as u8;
            max_len += 1;
        } else if ch == ';' {
            buffer[max_len] = b';';
            max_len += 1;
            break;
        } else {
            break;
        }
    }

    // Check candidate prefixes from longest to shortest so legacy semicolonless names
    // obey the standard's longest-match rule.
    for length in (1..=max_len).rev() {
        let candidate = &buffer[..length];
        if let Ok(index) =
            NAMED_REFERENCES.binary_search_by(|(name, _)| name.as_bytes().cmp(candidate))
        {
            let (name, value) = NAMED_REFERENCES[index];
            if !name.ends_with(';')
                && in_attribute
                && characters
                    .get(next + length)
                    .is_some_and(|character| character.is_ascii_alphanumeric() || *character == '=')
            {
                // In an attribute, a legacy name followed by an alphanumeric or '=' is
                // ambiguous and must remain literal. Do not try a shorter table entry.
                return None;
            }
            return Some((DecodedReference::Named(value), next + length));
        }
    }

    None
}

fn decode_numeric_reference(
    characters: &[char],
    ampersand: usize,
) -> Option<(DecodedReference, usize)> {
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

    if cursor == digits_start {
        return None;
    }

    // Accumulate without stopping at integer overflow. HTML consumes the complete digit
    // sequence and replaces values outside the Unicode range with U+FFFD; treating overflow as
    // an unrecognized reference would incorrectly preserve the source spelling as literal text.
    let code_point = characters[digits_start..cursor]
        .iter()
        .try_fold(0u32, |value, character| {
            let digit = character.to_digit(radix)?;
            value.checked_mul(radix)?.checked_add(digit)
        });
    // HTML permits a missing semicolon after a numeric character reference.
    let next_cursor = if characters.get(cursor) == Some(&';') {
        cursor + 1
    } else {
        cursor
    };
    Some((
        DecodedReference::Char(code_point.map_or('\u{fffd}', decode_numeric_code_point)),
        next_cursor,
    ))
}

/// Applies the HTML numeric-character-reference replacement rules.
///
/// In addition to replacing null and invalid Unicode scalar values, HTML remaps the defined
/// Windows-1252 C1 range. Unmapped C1 values remain their corresponding control characters.
fn decode_numeric_code_point(code_point: u32) -> char {
    const WINDOWS_1252_REPLACEMENTS: [char; 32] = [
        '\u{20ac}', '\u{0081}', '\u{201a}', '\u{0192}', '\u{201e}', '\u{2026}', '\u{2020}',
        '\u{2021}', '\u{02c6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{008d}',
        '\u{017d}', '\u{008f}', '\u{0090}', '\u{2018}', '\u{2019}', '\u{201c}', '\u{201d}',
        '\u{2022}', '\u{2013}', '\u{2014}', '\u{02dc}', '\u{2122}', '\u{0161}', '\u{203a}',
        '\u{0153}', '\u{009d}', '\u{017e}', '\u{0178}',
    ];

    if code_point == 0 {
        return '\u{fffd}';
    }

    if (0x80..=0x9f).contains(&code_point) {
        return WINDOWS_1252_REPLACEMENTS[(code_point - 0x80) as usize];
    }

    char::from_u32(code_point).unwrap_or('\u{fffd}')
}

/// Returns true for the five whitespace characters recognized by HTML tokenization.
fn is_html_whitespace(character: char) -> bool {
    matches!(character as u32, 0x09 | 0x0A | 0x0C | 0x0D | 0x20)
}

#[cfg(test)]
mod tests {
    use super::{decode_reference_at, tokenize, Attribute, Token};
    use crate::named_entities::NAMED_REFERENCES;

    #[test]
    fn explicit_character_data_states_preserve_rawtext_and_script_data() {
        assert_eq!(
            tokenize(
                "<style>a &amp; b</style><script>if (a < b) x()</script><xmp><b>raw</b></xmp>"
            ),
            vec![
                Token::StartTag {
                    name: "style".to_owned(),
                    attributes: vec![],
                    self_closing: false
                },
                Token::Text {
                    data: "a &amp; b".to_owned()
                },
                Token::EndTag {
                    name: "style".to_owned()
                },
                Token::StartTag {
                    name: "script".to_owned(),
                    attributes: vec![],
                    self_closing: false
                },
                Token::Text {
                    data: "if (a < b) x()".to_owned()
                },
                Token::EndTag {
                    name: "script".to_owned()
                },
                Token::StartTag {
                    name: "xmp".to_owned(),
                    attributes: vec![],
                    self_closing: false
                },
                Token::Text {
                    data: "<b>raw</b>".to_owned()
                },
                Token::EndTag {
                    name: "xmp".to_owned()
                },
                Token::Eof,
            ]
        );
    }

    #[test]
    fn self_closing_syntax_does_not_suppress_special_element_tokenizer_states() {
        assert_eq!(
            tokenize("<script/>if (a < b) run()</script><title/>A &amp; B</title>"),
            vec![
                Token::StartTag {
                    name: "script".to_owned(),
                    attributes: vec![],
                    self_closing: true,
                },
                Token::Text {
                    data: "if (a < b) run()".to_owned(),
                },
                Token::EndTag {
                    name: "script".to_owned(),
                },
                Token::StartTag {
                    name: "title".to_owned(),
                    attributes: vec![],
                    self_closing: true,
                },
                Token::Text {
                    data: "A & B".to_owned(),
                },
                Token::EndTag {
                    name: "title".to_owned(),
                },
                Token::Eof,
            ]
        );
    }

    #[test]
    fn script_data_discards_incomplete_matching_end_tags_at_eof() {
        for input in ["<script>text</scr", "<script><!--text</scr"] {
            assert_eq!(
                tokenize(input),
                vec![
                    Token::StartTag {
                        name: "script".to_owned(),
                        attributes: vec![],
                        self_closing: false,
                    },
                    Token::Text {
                        data: if input.contains("<!--") {
                            "<!--text".to_owned()
                        } else {
                            "text".to_owned()
                        },
                    },
                    Token::Eof,
                ],
                "input: {input}"
            );
        }
    }

    #[test]
    fn rcdata_and_rawtext_discard_incomplete_matching_end_tags_at_eof() {
        for input in [
            "<title>text</tit",
            "<title>text</title",
            "<title>text</title ",
            "<textarea>text</textare",
            "<style>text</sty",
            "<style>text</style/",
        ] {
            let tokens = tokenize(input);
            assert_eq!(
                tokens.get(1),
                Some(&Token::Text {
                    data: "text".to_owned(),
                }),
                "input: {input}"
            );
            assert_eq!(tokens.last(), Some(&Token::Eof), "input: {input}");
        }

        assert_eq!(
            tokenize("<title>text</titX"),
            vec![
                Token::StartTag {
                    name: "title".to_owned(),
                    attributes: vec![],
                    self_closing: false,
                },
                Token::Text {
                    data: "text</titX".to_owned(),
                },
                Token::Eof,
            ]
        );
    }

    #[test]
    fn rawtext_and_script_end_tags_require_a_valid_boundary() {
        assert_eq!(
            tokenize("<style>a</stylex>b</STYLE>tail"),
            vec![
                Token::StartTag {
                    name: "style".to_owned(),
                    attributes: vec![],
                    self_closing: false,
                },
                Token::Text {
                    data: "a</stylex>b".to_owned(),
                },
                Token::EndTag {
                    name: "style".to_owned(),
                },
                Token::Text {
                    data: "tail".to_owned(),
                },
                Token::Eof,
            ]
        );

        assert_eq!(
            tokenize("<script>a</scriptx>b</SCRIPT>tail"),
            vec![
                Token::StartTag {
                    name: "script".to_owned(),
                    attributes: vec![],
                    self_closing: false,
                },
                Token::Text {
                    data: "a</scriptx>b".to_owned(),
                },
                Token::EndTag {
                    name: "script".to_owned(),
                },
                Token::Text {
                    data: "tail".to_owned(),
                },
                Token::Eof,
            ]
        );
    }

    #[test]
    fn script_data_escaped_and_double_escaped_end_tags_follow_distinct_paths() {
        assert_eq!(
            tokenize("<script><!--<script>one</script>two</script><p>after</p>"),
            vec![
                Token::StartTag {
                    name: "script".to_owned(),
                    attributes: vec![],
                    self_closing: false
                },
                Token::Text {
                    data: "<!--<script>one</script>two".to_owned()
                },
                Token::EndTag {
                    name: "script".to_owned()
                },
                Token::StartTag {
                    name: "p".to_owned(),
                    attributes: vec![],
                    self_closing: false
                },
                Token::Text {
                    data: "after".to_owned()
                },
                Token::EndTag {
                    name: "p".to_owned()
                },
                Token::Eof,
            ]
        );
    }

    #[test]
    fn script_data_comment_close_returns_to_normal_script_data() {
        assert_eq!(
            tokenize("<script><!-- escaped --></script>tail"),
            vec![
                Token::StartTag {
                    name: "script".to_owned(),
                    attributes: vec![],
                    self_closing: false
                },
                Token::Text {
                    data: "<!-- escaped -->".to_owned()
                },
                Token::EndTag {
                    name: "script".to_owned()
                },
                Token::Text {
                    data: "tail".to_owned()
                },
                Token::Eof,
            ]
        );
    }

    #[test]
    fn rcdata_decodes_references_but_only_closes_on_appropriate_end_tag() {
        assert_eq!(
            tokenize("<title>one &amp; </titlex> two</title>tail"),
            vec![
                Token::StartTag {
                    name: "title".to_owned(),
                    attributes: vec![],
                    self_closing: false
                },
                Token::Text {
                    data: "one & </titlex> two".to_owned()
                },
                Token::EndTag {
                    name: "title".to_owned()
                },
                Token::Text {
                    data: "tail".to_owned()
                },
                Token::Eof,
            ]
        );
    }

    #[test]
    fn decodes_common_semicolon_terminated_named_references() {
        assert_eq!(
            tokenize("&copy; &reg; &trade; &hellip; &mdash; &eacute; &euro;"),
            vec![
                Token::Text {
                    data: "\u{00a9} \u{00ae} \u{2122} \u{2026} \u{2014} \u{00e9} \u{20ac}"
                        .to_owned()
                },
                Token::Eof,
            ]
        );
    }

    #[test]
    fn named_references_decode_in_attributes_without_changing_legacy_ambiguity() {
        assert_eq!(
            tokenize("<a title='&copy; &ampx &amp='>"),
            vec![
                Token::StartTag {
                    name: "a".to_owned(),
                    attributes: vec![Attribute {
                        name: "title".to_owned(),
                        value: Some("\u{00a9} &ampx &amp=".to_owned())
                    }],
                    self_closing: false,
                },
                Token::Eof,
            ]
        );
    }

    #[test]
    fn decodes_the_complete_named_reference_table_and_multi_codepoint_values() {
        assert_eq!(
            tokenize("&CounterClockwiseContourIntegral; &NotEqualTilde; &fjlig; &AMP; &AMP"),
            vec![
                Token::Text {
                    data: "\u{2233} \u{2242}\u{0338} fj & &".to_owned()
                },
                Token::Eof,
            ]
        );
    }

    #[test]
    fn every_generated_named_reference_decodes_to_its_standard_value() {
        assert_eq!(NAMED_REFERENCES.len(), 2_231);
        for (name, expected) in NAMED_REFERENCES {
            let input = format!("&{name}");
            let characters: Vec<char> = input.chars().collect();
            let (decoded, next) = decode_reference_at(&characters, 0, false)
                .unwrap_or_else(|| panic!("named reference {name:?} was not recognized"));
            assert_eq!(
                &decoded, expected,
                "wrong value for named reference {name:?}"
            );
            assert_eq!(
                next,
                characters.len(),
                "partial match for named reference {name:?}"
            );
        }
    }

    #[test]
    fn named_reference_matching_uses_longest_match_and_attribute_ambiguity() {
        assert_eq!(
            tokenize("&notit; &not= &not "),
            vec![
                Token::Text {
                    data: "¬it; ¬= ¬ ".to_owned()
                },
                Token::Eof,
            ]
        );
        assert_eq!(
            tokenize("<a title='&notit; &not= &not ' value='&notin;'>"),
            vec![
                Token::StartTag {
                    name: "a".to_owned(),
                    attributes: vec![
                        Attribute {
                            name: "title".to_owned(),
                            value: Some("&notit; &not= ¬ ".to_owned())
                        },
                        Attribute {
                            name: "value".to_owned(),
                            value: Some("∉".to_owned())
                        },
                    ],
                    self_closing: false,
                },
                Token::Eof,
            ]
        );
    }

    #[test]
    fn plaintext_consumes_all_remaining_markup_as_literal_text() {
        assert_eq!(
            tokenize("<plaintext>&amp;<b>not markup</b></plaintext>"),
            vec![
                Token::StartTag {
                    name: "plaintext".to_owned(),
                    attributes: vec![],
                    self_closing: false
                },
                Token::Text {
                    data: "&amp;<b>not markup</b></plaintext>".to_owned()
                },
                Token::Eof,
            ]
        );
    }

    #[test]
    fn malformed_markup_inputs_always_reach_eof_without_losing_trailing_text() {
        let cases = [
            "<",
            "</>",
            "<!>",
            "<?processing",
            "<!-- unfinished comment",
            "<!DOCTYPE html",
            "<p title='unfinished",
            "<p",
            "<script>unterminated <b>literal",
            "<title>unterminated &amp;",
        ];

        for input in cases {
            let tokens = tokenize(input);
            assert_eq!(
                tokens.last(),
                Some(&Token::Eof),
                "tokenizer must terminate with EOF for {input:?}"
            );
        }
    }

    #[test]
    fn eof_discards_incomplete_start_tags_but_preserves_unterminated_comments() {
        assert_eq!(
            tokenize("<!--partial"),
            vec![
                Token::Comment {
                    data: "partial".to_owned()
                },
                Token::Eof
            ]
        );
        for input in ["<p", "<p title", "<p title='unfinished", "<p title=value"] {
            assert_eq!(
                tokenize(input),
                vec![Token::Eof],
                "incomplete start tag must be discarded at EOF: {input:?}"
            );
        }
    }

    #[test]
    fn preprocesses_crlf_carriage_returns_and_null_characters() {
        assert_eq!(
            tokenize("one\r\ntwo\rthree\0four"),
            vec![
                Token::Text {
                    data: "one\ntwo\nthree\u{fffd}four".to_owned()
                },
                Token::Eof,
            ]
        );
    }

    #[test]
    fn tokenizes_doctype_tags_text_and_end_of_file() {
        assert_eq!(
            tokenize("<!doctype html><P>Hello</P>"),
            vec![
                Token::Doctype {
                    name: "html".to_owned(),
                    public_id: None,
                    system_id: None,
                    force_quirks: false,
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
    fn eof_discards_incomplete_end_tags() {
        for input in [
            "</p",
            "</p title",
            "</p title='unfinished",
            "</p title=value",
        ] {
            assert_eq!(
                tokenize(input),
                vec![Token::Eof],
                "incomplete end tag must be discarded at EOF: {input:?}"
            );
        }
    }

    #[test]
    fn end_tag_quoted_attribute_tail_does_not_close_at_embedded_greater_than() {
        assert_eq!(
            tokenize("</p data='x>y'><b>after</b>"),
            vec![
                Token::EndTag {
                    name: "p".to_owned()
                },
                Token::StartTag {
                    name: "b".to_owned(),
                    attributes: vec![],
                    self_closing: false
                },
                Token::Text {
                    data: "after".to_owned()
                },
                Token::EndTag {
                    name: "b".to_owned()
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn solidus_terminates_end_tag_name() {
        assert_eq!(
            tokenize("</p/><div></div/>"),
            vec![
                Token::EndTag {
                    name: "p".to_owned()
                },
                Token::StartTag {
                    name: "div".to_owned(),
                    attributes: vec![],
                    self_closing: false
                },
                Token::EndTag {
                    name: "div".to_owned()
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
    fn keeps_only_the_first_duplicate_attribute_after_name_normalization() {
        assert_eq!(
            tokenize("<input ID='first' id='second' disabled DISABLED='false'>"),
            vec![
                Token::StartTag {
                    name: "input".to_owned(),
                    attributes: vec![
                        Attribute {
                            name: "id".to_owned(),
                            value: Some("first".to_owned())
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
    fn distinguishes_solidus_in_unquoted_values_from_self_closing_syntax() {
        assert_eq!(
            tokenize("<a href=value/><img src=value />"),
            vec![
                Token::StartTag {
                    name: "a".to_owned(),
                    attributes: vec![Attribute {
                        name: "href".to_owned(),
                        value: Some("value/".to_owned())
                    }],
                    self_closing: false
                },
                Token::StartTag {
                    name: "img".to_owned(),
                    attributes: vec![Attribute {
                        name: "src".to_owned(),
                        value: Some("value".to_owned())
                    }],
                    self_closing: true
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn solidus_restarts_attribute_name_parsing() {
        assert_eq!(
            tokenize("<a data/name='value' another/part=ok>"),
            vec![
                Token::StartTag {
                    name: "a".to_owned(),
                    attributes: vec![
                        Attribute {
                            name: "data".to_owned(),
                            value: None
                        },
                        Attribute {
                            name: "name".to_owned(),
                            value: Some("value".to_owned())
                        },
                        Attribute {
                            name: "another".to_owned(),
                            value: None
                        },
                        Attribute {
                            name: "part".to_owned(),
                            value: Some("ok".to_owned())
                        }
                    ],
                    self_closing: false
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn handles_leading_equals_in_attribute_name_and_invalid_solidus() {
        assert_eq!(
            tokenize("<a =b /foo =c>"),
            vec![
                Token::StartTag {
                    name: "a".to_owned(),
                    attributes: vec![
                        Attribute {
                            name: "=b".to_owned(),
                            value: None
                        },
                        Attribute {
                            name: "foo".to_owned(),
                            value: Some("c".to_owned())
                        }
                    ],
                    self_closing: false
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn unquoted_attribute_values_retain_equals_quotes_and_less_than() {
        assert_eq!(
            tokenize("<a data=value=more'quoted<text>"),
            vec![
                Token::StartTag {
                    name: "a".to_owned(),
                    attributes: vec![Attribute {
                        name: "data".to_owned(),
                        value: Some("value=more'quoted<text".to_owned())
                    }],
                    self_closing: false
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn only_an_immediate_solidus_and_greater_than_marks_a_tag_self_closing() {
        assert_eq!(
            tokenize("<a foo='bar'/ ><b foo/>"),
            vec![
                Token::StartTag {
                    name: "a".to_owned(),
                    attributes: vec![Attribute {
                        name: "foo".to_owned(),
                        value: Some("bar".to_owned())
                    }],
                    self_closing: false
                },
                Token::StartTag {
                    name: "b".to_owned(),
                    attributes: vec![Attribute {
                        name: "foo".to_owned(),
                        value: None
                    }],
                    self_closing: true
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn replaces_null_characters_in_text_comments_and_attribute_values() {
        assert_eq!(
            tokenize("a\0<!--b\0--><p title='c\0'>d\0</p>"),
            vec![
                Token::Text {
                    data: "a\u{fffd}".to_owned()
                },
                Token::Comment {
                    data: "b\u{fffd}".to_owned()
                },
                Token::StartTag {
                    name: "p".to_owned(),
                    attributes: vec![Attribute {
                        name: "title".to_owned(),
                        value: Some("c\u{fffd}".to_owned())
                    }],
                    self_closing: false
                },
                Token::Text {
                    data: "d\u{fffd}".to_owned()
                },
                Token::EndTag {
                    name: "p".to_owned()
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn preserves_replacement_character_and_punctuation_in_tag_and_attribute_names() {
        assert_eq!(
            tokenize("<p\0x data.name='value' a\0b='other'>"),
            vec![
                Token::StartTag {
                    name: "p\u{fffd}x".to_owned(),
                    attributes: vec![
                        Attribute {
                            name: "data.name".to_owned(),
                            value: Some("value".to_owned())
                        },
                        Attribute {
                            name: "a\u{fffd}b".to_owned(),
                            value: Some("other".to_owned())
                        }
                    ],
                    self_closing: false
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn treats_only_html_whitespace_as_tag_and_attribute_separators() {
        assert_eq!(
            tokenize("<p\u{000b}data\u{000b}name=value>text</p>"),
            vec![
                Token::StartTag {
                    name: "p\u{000b}data\u{000b}name=value".to_owned(),
                    attributes: vec![],
                    self_closing: false
                },
                Token::Text {
                    data: "text".to_owned()
                },
                Token::EndTag {
                    name: "p".to_owned()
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
    fn decodes_legacy_semicolonless_references_with_attribute_ambiguity_rules() {
        assert_eq!(
            tokenize("Fish &amp chips &lt;one&gt;"),
            vec![
                Token::Text {
                    data: "Fish & chips <one>".to_owned()
                },
                Token::Eof
            ]
        );
        assert_eq!(
            tokenize("<p title='&amp; &ampx &amp='>"),
            vec![
                Token::StartTag {
                    name: "p".to_owned(),
                    attributes: vec![Attribute {
                        name: "title".to_owned(),
                        value: Some("& &ampx &amp=".to_owned())
                    }],
                    self_closing: false,
                },
                Token::Eof,
            ]
        );
    }

    #[test]
    fn decodes_common_uppercase_semicolon_terminated_entity_aliases() {
        assert_eq!(
            tokenize("&AMP; &LT; &GT; &QUOT; &COPY; &REG; &AMp;"),
            vec![
                Token::Text {
                    data: "& < > \" © ® &AMp;".to_owned()
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn decodes_selected_multi_code_point_named_references() {
        assert_eq!(
            tokenize("&NotEqualTilde; &ThickSpace; &fjlig; &nparsl; &acE;"),
            vec![
                Token::Text {
                    data: "\u{2242}\u{0338} \u{205f}\u{200a} fj \u{2afd}\u{20e5} \u{223e}\u{0333}"
                        .to_owned()
                },
                Token::Eof
            ]
        );
        assert_eq!(
            tokenize("<a title='&NotEqualTilde;&fjlig;'>"),
            vec![
                Token::StartTag {
                    name: "a".to_owned(),
                    attributes: vec![Attribute {
                        name: "title".to_owned(),
                        value: Some("\u{2242}\u{0338}fj".to_owned())
                    }],
                    self_closing: false
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn decodes_case_sensitive_legacy_uppercase_amp_reference() {
        assert_eq!(
            tokenize("&AMP &AMp;"),
            vec![
                Token::Text {
                    data: "& &AMp;".to_owned()
                },
                Token::Eof
            ]
        );
        assert_eq!(
            tokenize("<a title='&AMPx &AMP='>"),
            vec![
                Token::StartTag {
                    name: "a".to_owned(),
                    attributes: vec![Attribute {
                        name: "title".to_owned(),
                        value: Some("&AMPx &AMP=".to_owned())
                    }],
                    self_closing: false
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
    fn replaces_numeric_references_whose_values_overflow_u32() {
        assert_eq!(
            tokenize(
                "large decimal &#999999999999999999999999999; and hex &#xFFFFFFFFFFFFFFFFFFFF;"
            ),
            vec![
                Token::Text {
                    data: "large decimal \u{fffd} and hex \u{fffd}".to_owned()
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn applies_html_windows_1252_numeric_reference_replacements() {
        assert_eq!(
            tokenize("&#x80; &#130; &#x9F; &#x81;"),
            vec![
                Token::Text {
                    data: "€ ‚ Ÿ \u{0081}".to_owned()
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn preserves_unknown_and_incomplete_numeric_references() {
        assert_eq!(
            tokenize("&unknown; &#x; &amp"),
            vec![
                Token::Text {
                    data: "&unknown; &#x; &".to_owned()
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn decodes_numeric_references_without_semicolons() {
        assert_eq!(
            tokenize("decimal &#65 and hexadecimal &#x41!"),
            vec![
                Token::Text {
                    data: "decimal A and hexadecimal A!".to_owned()
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn decodes_numeric_references_without_semicolons_in_attributes() {
        assert_eq!(
            tokenize("<a value=&#65 other=&#x42>"),
            vec![
                Token::StartTag {
                    name: "a".to_owned(),
                    attributes: vec![
                        Attribute {
                            name: "value".to_owned(),
                            value: Some("A".to_owned())
                        },
                        Attribute {
                            name: "other".to_owned(),
                            value: Some("B".to_owned())
                        }
                    ],
                    self_closing: false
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
    fn plaintext_element_consumes_the_rest_of_the_document_as_text() {
        assert_eq!(
            tokenize("<plaintext><p>not markup &amp; not decoded</p></plaintext>"),
            vec![
                Token::StartTag {
                    name: "plaintext".to_owned(),
                    attributes: vec![],
                    self_closing: false
                },
                Token::Text {
                    data: "<p>not markup &amp; not decoded</p></plaintext>".to_owned()
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn keeps_markup_inside_script_content_as_text() {
        assert_eq!(
            tokenize("<script>if (a < b) { x = '<p>hello</p>'; }</script><p>after</p>"),
            vec![
                Token::StartTag {
                    name: "script".to_owned(),
                    attributes: vec![],
                    self_closing: false
                },
                Token::Text {
                    data: "if (a < b) { x = '<p>hello</p>'; }".to_owned()
                },
                Token::EndTag {
                    name: "script".to_owned()
                },
                Token::StartTag {
                    name: "p".to_owned(),
                    attributes: vec![],
                    self_closing: false
                },
                Token::Text {
                    data: "after".to_owned()
                },
                Token::EndTag {
                    name: "p".to_owned()
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn script_escaped_dash_dash_requires_a_greater_than_to_return_to_data() {
        assert_eq!(
            tokenize("<script><!--x-!>y</script><p>after</p>"),
            vec![
                Token::StartTag {
                    name: "script".to_owned(),
                    attributes: vec![],
                    self_closing: false
                },
                Token::Text {
                    data: "<!--x-!>y".to_owned()
                },
                Token::EndTag {
                    name: "script".to_owned()
                },
                Token::StartTag {
                    name: "p".to_owned(),
                    attributes: vec![],
                    self_closing: false
                },
                Token::Text {
                    data: "after".to_owned()
                },
                Token::EndTag {
                    name: "p".to_owned()
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn script_escaped_end_tag_is_recognized_after_dash_and_dash_dash() {
        for input in [
            "<script><!--x-</script>tail",
            "<script><!--x--</script>tail",
        ] {
            let tokens = tokenize(input);
            assert!(
                tokens.iter().any(|token| matches!(
                    token,
                    Token::EndTag { name } if name == "script"
                )),
                "escaped end tag was missed for {input:?}"
            );
            assert_eq!(tokens.last(), Some(&Token::Eof));
        }
    }

    #[test]
    fn script_double_escaped_end_marker_is_recognized_after_dash_and_dash_dash() {
        for input in [
            "<script><!--<script>x-</script>y</script>tail",
            "<script><!--<script>x--</script>y</script>tail",
        ] {
            let tokens = tokenize(input);
            let script_end_tags = tokens
                .iter()
                .filter(|token| {
                    matches!(
                        token,
                        Token::EndTag { name } if name == "script"
                    )
                })
                .count();
            assert_eq!(script_end_tags, 1, "wrong script closure for {input:?}");
            assert_eq!(tokens.last(), Some(&Token::Eof));
        }
    }

    #[test]
    fn script_double_escape_temporary_buffer_requires_the_exact_tag_name() {
        assert_eq!(
            tokenize("<script><!--<scriptx>inner</script>tail"),
            vec![
                Token::StartTag {
                    name: "script".to_owned(),
                    attributes: vec![],
                    self_closing: false
                },
                Token::Text {
                    data: "<!--<scriptx>inner".to_owned()
                },
                Token::EndTag {
                    name: "script".to_owned()
                },
                Token::Text {
                    data: "tail".to_owned()
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn script_double_escape_temporary_buffer_matches_ascii_case_insensitively() {
        assert_eq!(
            tokenize("<SCRIPT><!--<ScRiPt>inner</sCrIpT>still</SCRIPT>tail"),
            vec![
                Token::StartTag {
                    name: "script".to_owned(),
                    attributes: vec![],
                    self_closing: false
                },
                Token::Text {
                    data: "<!--<ScRiPt>inner</sCrIpT>still".to_owned()
                },
                Token::EndTag {
                    name: "script".to_owned()
                },
                Token::Text {
                    data: "tail".to_owned()
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn script_double_escape_end_marker_does_not_close_the_script_element() {
        assert_eq!(
            tokenize("<script><!--<script>inner</script>still</script><p>after</p>"),
            vec![
                Token::StartTag {
                    name: "script".to_owned(),
                    attributes: vec![],
                    self_closing: false
                },
                Token::Text {
                    data: "<!--<script>inner</script>still".to_owned()
                },
                Token::EndTag {
                    name: "script".to_owned()
                },
                Token::StartTag {
                    name: "p".to_owned(),
                    attributes: vec![],
                    self_closing: false
                },
                Token::Text {
                    data: "after".to_owned()
                },
                Token::EndTag {
                    name: "p".to_owned()
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn script_double_escape_end_marker_is_recognized_after_dash_dash() {
        assert_eq!(
            tokenize("<script><!--<script>inner--</script>still</script><p>after</p>"),
            vec![
                Token::StartTag {
                    name: "script".to_owned(),
                    attributes: vec![],
                    self_closing: false
                },
                Token::Text {
                    data: "<!--<script>inner--</script>still".to_owned()
                },
                Token::EndTag {
                    name: "script".to_owned()
                },
                Token::StartTag {
                    name: "p".to_owned(),
                    attributes: vec![],
                    self_closing: false
                },
                Token::Text {
                    data: "after".to_owned()
                },
                Token::EndTag {
                    name: "p".to_owned()
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn keeps_markup_and_character_references_inside_style_content_literal() {
        assert_eq!(
            tokenize("<style>.a::before { content: '<b>&amp;'; }</style>"),
            vec![
                Token::StartTag {
                    name: "style".to_owned(),
                    attributes: vec![],
                    self_closing: false
                },
                Token::Text {
                    data: ".a::before { content: '<b>&amp;'; }".to_owned()
                },
                Token::EndTag {
                    name: "style".to_owned()
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn title_and_textarea_decode_references_but_keep_other_tags_as_text() {
        assert_eq!(
            tokenize("<title>A &amp; <b>B</b></title><textarea>&lt;input&gt;</textarea>"),
            vec![
                Token::StartTag {
                    name: "title".to_owned(),
                    attributes: vec![],
                    self_closing: false
                },
                Token::Text {
                    data: "A & <b>B</b>".to_owned()
                },
                Token::EndTag {
                    name: "title".to_owned()
                },
                Token::StartTag {
                    name: "textarea".to_owned(),
                    attributes: vec![],
                    self_closing: false
                },
                Token::Text {
                    data: "<input>".to_owned()
                },
                Token::EndTag {
                    name: "textarea".to_owned()
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn special_text_end_tag_matching_is_case_insensitive_and_checks_name_boundary() {
        assert_eq!(
            tokenize("<script>one </scriptx> two</SCRIPT><p>done</p>"),
            vec![
                Token::StartTag {
                    name: "script".to_owned(),
                    attributes: vec![],
                    self_closing: false
                },
                Token::Text {
                    data: "one </scriptx> two".to_owned()
                },
                Token::EndTag {
                    name: "script".to_owned()
                },
                Token::StartTag {
                    name: "p".to_owned(),
                    attributes: vec![],
                    self_closing: false
                },
                Token::Text {
                    data: "done".to_owned()
                },
                Token::EndTag {
                    name: "p".to_owned()
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn unclosed_special_text_consumes_remaining_input_without_panicking() {
        assert_eq!(
            tokenize("<script>const unfinished = '<p>';"),
            vec![
                Token::StartTag {
                    name: "script".to_owned(),
                    attributes: vec![],
                    self_closing: false
                },
                Token::Text {
                    data: "const unfinished = '<p>';".to_owned()
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn self_closing_special_text_tag_still_enters_special_text_mode() {
        assert_eq!(
            tokenize("<script/>plain<p>markup</p>"),
            vec![
                Token::StartTag {
                    name: "script".to_owned(),
                    attributes: vec![],
                    self_closing: true
                },
                Token::Text {
                    data: "plain<p>markup</p>".to_owned()
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn doctype_without_whitespace_is_not_misclassified_as_a_bogus_comment() {
        assert_eq!(
            tokenize("<!doctypefoo><?processing instruction?><![CDATA[raw]]>"),
            vec![
                Token::Doctype {
                    name: "foo".to_owned(),
                    public_id: None,
                    system_id: None,
                    force_quirks: false,
                },
                Token::Comment {
                    data: "?processing instruction?".to_owned()
                },
                Token::Comment {
                    data: "[CDATA[raw]]".to_owned()
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn recognizes_bogus_comment_after_preceding_text() {
        assert_eq!(
            tokenize("before <!broken>after"),
            vec![
                Token::Text {
                    data: "before ".to_owned()
                },
                Token::Comment {
                    data: "broken".to_owned()
                },
                Token::Text {
                    data: "after".to_owned()
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn unterminated_bogus_comment_consumes_remaining_input() {
        assert_eq!(
            tokenize("before <?unfinished"),
            vec![
                Token::Text {
                    data: "before ".to_owned()
                },
                Token::Comment {
                    data: "?unfinished".to_owned()
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn parses_doctype_public_and_system_identifiers() {
        assert_eq!(
            tokenize(
                "<!DOCTYPE html PUBLIC \"-//Example//DTD HTML 4.01//EN\" \"https://example.test/html4.dtd\"><!DOCTYPE html SYSTEM \"about:legacy-compat\"><!DOCTYPE html PUBLIC '-public-only'>"
            ),
            vec![
                Token::Doctype {
                    name: "html".to_owned(),
                    public_id: Some("-//Example//DTD HTML 4.01//EN".to_owned()),
                    system_id: Some("https://example.test/html4.dtd".to_owned()),
                    force_quirks: false,
                },
                Token::Doctype {
                    name: "html".to_owned(),
                    public_id: None,
                    system_id: Some("about:legacy-compat".to_owned()),
                    force_quirks: false,
                },
                Token::Doctype {
                    name: "html".to_owned(),
                    public_id: Some("-public-only".to_owned()),
                    system_id: None,
                    force_quirks: false,
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn doctype_identifiers_preserve_embedded_greater_than_and_ignore_malformed_tail() {
        assert_eq!(
            tokenize("<!doctype html PUBLIC 'pub>lic' 'sys>tem' trailing junk><p>x</p>"),
            vec![
                Token::Doctype {
                    name: "html".to_owned(),
                    public_id: Some("pub>lic".to_owned()),
                    system_id: Some("sys>tem".to_owned()),
                    force_quirks: true,
                },
                Token::StartTag {
                    name: "p".to_owned(),
                    attributes: vec![],
                    self_closing: false
                },
                Token::Text {
                    data: "x".to_owned()
                },
                Token::EndTag {
                    name: "p".to_owned()
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn malformed_doctype_tail_is_consumed_as_bogus_doctype_until_terminator() {
        assert_eq!(
            tokenize("<!doctype html PUBLIC invalid><p>after</p>"),
            vec![
                Token::Doctype {
                    name: "html".to_owned(),
                    public_id: None,
                    system_id: None,
                    force_quirks: true,
                },
                Token::StartTag {
                    name: "p".to_owned(),
                    attributes: vec![],
                    self_closing: false
                },
                Token::Text {
                    data: "after".to_owned()
                },
                Token::EndTag {
                    name: "p".to_owned()
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn doctype_force_quirks_is_set_for_malformed_and_unterminated_declarations() {
        for source in [
            "<!doctype>",
            "<!doctype html",
            "<!doctype html PUBLIC>",
            "<!doctype html PUBLIC invalid>",
            "<!doctype html SYSTEM>",
            "<!doctype html PUBLIC \"unterminated",
            "<!doctype html SYSTEM 'unterminated",
        ] {
            let tokens = tokenize(source);
            assert!(
                matches!(
                    tokens.first(),
                    Some(Token::Doctype {
                        force_quirks: true,
                        ..
                    })
                ),
                "expected force-quirks for {source:?}, got {tokens:?}"
            );
        }
    }

    #[test]
    fn unterminated_quoted_doctype_identifiers_preserve_their_partial_values() {
        assert_eq!(
            tokenize("<!doctype html PUBLIC \"public-part"),
            vec![
                Token::Doctype {
                    name: "html".to_owned(),
                    public_id: Some("public-part".to_owned()),
                    system_id: None,
                    force_quirks: true,
                },
                Token::Eof,
            ]
        );
        assert_eq!(
            tokenize("<!doctype html SYSTEM 'system-part"),
            vec![
                Token::Doctype {
                    name: "html".to_owned(),
                    public_id: None,
                    system_id: Some("system-part".to_owned()),
                    force_quirks: true,
                },
                Token::Eof,
            ]
        );
    }

    #[test]
    fn valid_doctype_identifiers_do_not_force_quirks() {
        for source in [
            "<!doctype html>",
            "<!doctype html PUBLIC \"public-id\">",
            "<!doctype html SYSTEM 'system-id'>",
            "<!doctype html PUBLIC \"public-id\" \"system-id\">",
        ] {
            let tokens = tokenize(source);
            assert!(
                matches!(
                    tokens.first(),
                    Some(Token::Doctype {
                        force_quirks: false,
                        ..
                    })
                ),
                "expected no force-quirks for {source:?}, got {tokens:?}"
            );
        }
    }

    #[test]
    fn recognizes_doctype_keyword_without_a_following_whitespace_boundary() {
        assert_eq!(
            tokenize("<!DOCTYPEhtml>Hello"),
            vec![
                Token::Doctype {
                    name: "html".to_owned(),
                    public_id: None,
                    system_id: None,
                    force_quirks: false,
                },
                Token::Text {
                    data: "Hello".to_owned()
                },
                Token::Eof,
            ]
        );
        assert_eq!(
            tokenize("<!DOCTYPE"),
            vec![
                Token::Doctype {
                    name: String::new(),
                    public_id: None,
                    system_id: None,
                    force_quirks: true,
                },
                Token::Eof,
            ]
        );
    }

    #[test]
    fn accepts_case_insensitive_doctype_keyword_with_a_valid_boundary() {
        assert_eq!(
            tokenize("<!DoCtYpE html>"),
            vec![
                Token::Doctype {
                    name: "html".to_owned(),
                    public_id: None,
                    system_id: None,
                    force_quirks: false,
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn preserves_incomplete_tag_openers_as_text_and_recovers_at_later_markup() {
        assert_eq!(
            tokenize("before < not-a-tag <p>after</p>"),
            vec![
                Token::Text {
                    data: "before < not-a-tag ".to_owned()
                },
                Token::StartTag {
                    name: "p".to_owned(),
                    attributes: vec![],
                    self_closing: false
                },
                Token::Text {
                    data: "after".to_owned()
                },
                Token::EndTag {
                    name: "p".to_owned()
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn discards_a_truncated_start_tag_at_end_of_input_without_panicking() {
        assert_eq!(tokenize("<a title='unfinished"), vec![Token::Eof]);
    }

    #[test]
    fn handles_abrupt_comment_closures_and_bang_terminator() {
        assert_eq!(
            tokenize("<!--><!---><!--note--!>"),
            vec![
                Token::Comment {
                    data: String::new()
                },
                Token::Comment {
                    data: String::new()
                },
                Token::Comment {
                    data: "note".to_owned()
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn comment_eof_does_not_append_pending_delimiter_characters() {
        for (input, expected) in [
            ("<!---", ""),
            ("<!--tail-", "tail"),
            ("<!--tail--", "tail"),
            ("<!--tail--!", "tail"),
        ] {
            assert_eq!(
                tokenize(input),
                vec![
                    Token::Comment {
                        data: expected.to_owned()
                    },
                    Token::Eof
                ],
                "EOF handling for {input:?}"
            );
        }
    }

    #[test]
    fn comment_less_than_and_bang_states_keep_nested_comment_like_text() {
        assert_eq!(
            tokenize("<!--a<!--b-->c-->"),
            vec![
                Token::Comment {
                    data: "a<!--b".to_owned()
                },
                Token::Text {
                    data: "c-->".to_owned()
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn comment_less_than_bang_dash_dash_reconsumes_a_dash_in_end_state() {
        assert_eq!(
            tokenize("<!--a<!--->"),
            vec![
                Token::Comment {
                    data: "a<!-".to_owned()
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn comment_less_than_states_reconsume_special_characters_in_the_correct_state() {
        assert_eq!(
            tokenize("<!--a<--"),
            vec![
                Token::Comment {
                    data: "a<".to_owned()
                },
                Token::Eof,
            ]
        );
        assert_eq!(
            tokenize("<!--a<!--b-->"),
            vec![
                Token::Comment {
                    data: "a<!--b".to_owned()
                },
                Token::Eof,
            ]
        );
        assert_eq!(
            tokenize("<!--a<!--->"),
            vec![
                Token::Comment {
                    data: "a<!-".to_owned()
                },
                Token::Eof,
            ]
        );
    }

    #[test]
    fn comment_end_dash_reconsumes_input_in_comment_state() {
        assert_eq!(
            tokenize("<!--a--<b-->"),
            vec![
                Token::Comment {
                    data: "a--<b".to_owned()
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn comment_end_bang_reconsumes_input_in_comment_state() {
        assert_eq!(
            tokenize("<!--a--!<b-->"),
            vec![
                Token::Comment {
                    data: "a--!<b".to_owned()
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

    #[test]
    fn script_double_escape_start_requires_an_exact_ascii_case_insensitive_name() {
        assert_eq!(
            tokenize("<script><!--<scriptx>one</scriptx>two</script><p>after</p>"),
            vec![
                Token::StartTag {
                    name: "script".to_owned(),
                    attributes: vec![],
                    self_closing: false
                },
                Token::Text {
                    data: "<!--<scriptx>one</scriptx>two".to_owned()
                },
                Token::EndTag {
                    name: "script".to_owned()
                },
                Token::StartTag {
                    name: "p".to_owned(),
                    attributes: vec![],
                    self_closing: false
                },
                Token::Text {
                    data: "after".to_owned()
                },
                Token::EndTag {
                    name: "p".to_owned()
                },
                Token::Eof,
            ]
        );
    }

    #[test]
    fn script_double_escaped_end_marker_only_returns_to_escaped_state() {
        assert_eq!(
            tokenize("<script><!--<script/>inner</script>still-inner</script><p>after</p>"),
            vec![
                Token::StartTag {
                    name: "script".to_owned(),
                    attributes: vec![],
                    self_closing: false
                },
                Token::Text {
                    data: "<!--<script/>inner</script>still-inner".to_owned()
                },
                Token::EndTag {
                    name: "script".to_owned()
                },
                Token::StartTag {
                    name: "p".to_owned(),
                    attributes: vec![],
                    self_closing: false
                },
                Token::Text {
                    data: "after".to_owned()
                },
                Token::EndTag {
                    name: "p".to_owned()
                },
                Token::Eof,
            ]
        );
    }
    #[test]
    fn script_data_eof_preserves_delimiters_across_escape_substates() {
        let cases = [
            "<!--",
            "<!---",
            "<!----",
            "<!--<",
            "<!--<s",
            "<!--<script",
            "<!--<script/",
            "<!--<script ",
            "<!--<script-",
            "<!--<script>-",
            "<!--<script>--",
            "<!--<script><",
            "<!--<script></",
            "<!--<script></script",
        ];

        for data in cases {
            let input = format!("<script>{data}");
            assert_eq!(
                tokenize(&input),
                vec![
                    Token::StartTag {
                        name: "script".to_owned(),
                        attributes: vec![],
                        self_closing: false,
                    },
                    Token::Text {
                        data: data.to_owned(),
                    },
                    Token::Eof,
                ],
                "script-data EOF must preserve consumed delimiters for {data:?}"
            );
        }
    }

    #[test]
    fn input_preprocessing_normalizes_newlines_and_replaces_nulls_everywhere() {
        assert_eq!(
            tokenize("a\r\nb\rc\0<em title='x\r\ny\0'>z</em><!--m\r\nn\0-->"),
            vec![
                Token::Text {
                    data: "a\nb\nc\u{fffd}".to_owned(),
                },
                Token::StartTag {
                    name: "em".to_owned(),
                    attributes: vec![Attribute {
                        name: "title".to_owned(),
                        value: Some("x\ny\u{fffd}".to_owned()),
                    }],
                    self_closing: false,
                },
                Token::Text {
                    data: "z".to_owned(),
                },
                Token::EndTag {
                    name: "em".to_owned(),
                },
                Token::Comment {
                    data: "m\nn\u{fffd}".to_owned(),
                },
                Token::Eof,
            ]
        );
    }

    #[test]
    fn eof_in_quoted_end_tag_attribute_ending_with_gt_is_discarded() {
        for input in ["</p title=\"abc>", "</p title='abc>"] {
            assert_eq!(
                tokenize(input),
                vec![Token::Eof],
                "incomplete end tag must be discarded at EOF: {input:?}"
            );
        }
    }

    #[test]
    fn end_tag_leading_equals_in_attribute_name_does_not_swallow_following_tags() {
        assert_eq!(
            tokenize("</p =\"x><b>ok</b>\">"),
            vec![
                Token::EndTag {
                    name: "p".to_owned(),
                },
                Token::StartTag {
                    name: "b".to_owned(),
                    attributes: vec![],
                    self_closing: false,
                },
                Token::Text {
                    data: "ok".to_owned(),
                },
                Token::EndTag {
                    name: "b".to_owned(),
                },
                Token::Text {
                    data: "\">".to_owned(),
                },
                Token::Eof,
            ]
        );
    }

    #[test]
    fn script_escape_start_dash_transitions_to_escaped_dash_dash() {
        assert_eq!(
            tokenize("<script><!--><script>inner</script>after</script>"),
            vec![
                Token::StartTag {
                    name: "script".to_owned(),
                    attributes: vec![],
                    self_closing: false,
                },
                Token::Text {
                    data: "<!--><script>inner".to_owned(),
                },
                Token::EndTag {
                    name: "script".to_owned(),
                },
                Token::Text {
                    data: "after".to_owned(),
                },
                Token::EndTag {
                    name: "script".to_owned(),
                },
                Token::Eof,
            ]
        );
    }

    #[test]
    fn non_alpha_end_tag_openers_follow_whatwg_recovery() {
        assert_eq!(
            tokenize("a</>b"),
            vec![
                Token::Text {
                    data: "a".to_owned()
                },
                Token::Text {
                    data: "b".to_owned()
                },
                Token::Eof,
            ]
        );
        assert_eq!(
            tokenize("</1>after"),
            vec![
                Token::Comment {
                    data: "1".to_owned()
                },
                Token::Text {
                    data: "after".to_owned()
                },
                Token::Eof,
            ]
        );
        assert_eq!(
            tokenize("</!foo>after"),
            vec![
                Token::Comment {
                    data: "!foo".to_owned()
                },
                Token::Text {
                    data: "after".to_owned()
                },
                Token::Eof,
            ]
        );
    }

    #[test]
    fn rawtext_elements_iframe_noembed_and_noframes_preserve_markup() {
        for tag in ["iframe", "noembed", "noframes"] {
            let input = format!("<{tag}><b>&amp;</b></{tag}>");
            assert_eq!(
                tokenize(&input),
                vec![
                    Token::StartTag {
                        name: tag.to_owned(),
                        attributes: vec![],
                        self_closing: false,
                    },
                    Token::Text {
                        data: "<b>&amp;</b>".to_owned(),
                    },
                    Token::EndTag {
                        name: tag.to_owned(),
                    },
                    Token::Eof,
                ]
            );
        }
    }

    #[test]
    fn handles_many_distinct_and_duplicate_attributes_preserving_order() {
        let mut html = String::from("<div");
        for index in 0..200 {
            html.push_str(&format!(" a{index}='v{index}'"));
        }
        html.push_str(" a0='dup' a199='dup'>");
        let tokens = tokenize(&html);
        match &tokens[0] {
            Token::StartTag { attributes, .. } => {
                assert_eq!(attributes.len(), 200);
                assert_eq!(attributes[0].value.as_deref(), Some("v0"));
                assert_eq!(attributes[199].value.as_deref(), Some("v199"));
            }
            other => panic!("expected StartTag, got {other:?}"),
        }
    }

    #[test]
    fn double_escape_start_ignores_non_alpha_tag_characters() {
        assert_eq!(
            tokenize("<script><!--<script1>inner</script>after</script>"),
            vec![
                Token::StartTag {
                    name: "script".to_owned(),
                    attributes: vec![],
                    self_closing: false,
                },
                Token::Text {
                    data: "<!--<script1>inner".to_owned(),
                },
                Token::EndTag {
                    name: "script".to_owned(),
                },
                Token::Text {
                    data: "after".to_owned(),
                },
                Token::EndTag {
                    name: "script".to_owned(),
                },
                Token::Eof,
            ]
        );
    }
}
