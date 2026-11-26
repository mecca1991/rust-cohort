//! Recursive parsing of tokens into owned JSON values.
//!
//! [`JsonParser::new`] tokenizes the entire input first. [`JsonParser::parse`]
//! then reads one value and checks that no tokens remain. Helpers consume
//! nested arrays and objects using the same token cursor.

use std::collections::HashMap;

use crate::error::JsonError;
use crate::tokenizer::{Token, Tokenizer};
use crate::value::JsonValue;

type Result<T> = std::result::Result<T, JsonError>;

/// A stateful parser over an owned sequence of JSON tokens.
///
/// Construction checks tokenization; [`parse`](Self::parse) checks the structure
/// of a complete document. The parser does not borrow the original input.
/// Numbers become `f64` values, and later duplicate object keys replace earlier
/// values. Each parsing call advances the cursor, including on some errors;
/// construct a new parser to retry the original document.
///
/// # Examples
///
/// ```
/// use rust_json_parser::{JsonParser, JsonValue};
///
/// let mut parser = JsonParser::new(r#"[true, null, 42]"#)?;
/// let value = parser.parse()?;
/// assert_eq!(value.get_index(0), Some(&JsonValue::Boolean(true)));
/// assert_eq!(value.get_index(2).and_then(JsonValue::as_f64), Some(42.0));
/// # Ok::<(), rust_json_parser::JsonError>(())
/// ```
pub struct JsonParser {
    /// Tokens produced from the complete input during construction. Parsing a
    /// string moves its text out of the token, leaving an empty string behind.
    tokens: Vec<Token>,
    /// Index of the next token to consume, rather than a source-text offset.
    position: usize,
}

impl JsonParser {
    /// Tokenizes `input` and creates a parser positioned at its first token.
    ///
    /// Successful construction does not guarantee a complete JSON document:
    /// call [`parse`](Self::parse) to check nesting, separators, and trailing
    /// tokens. Whitespace-only input constructs a parser but fails when parsed.
    ///
    /// # Errors
    ///
    /// Returns [`JsonError::UnexpectedEndOfInput`] for an empty input or an
    /// unterminated string, and [`JsonError::UnexpectedToken`] for an
    /// unrecognized character or keyword, or a number that starts with a decimal
    /// point. Other numeric candidates that cannot be parsed return
    /// [`JsonError::InvalidNumber`]. Invalid string escapes return
    /// [`JsonError::InvalidEscape`] or [`JsonError::InvalidUnicode`].
    ///
    /// # Examples
    ///
    /// ```
    /// use rust_json_parser::{JsonParser, JsonValue};
    ///
    /// let mut parser = JsonParser::new("42")?;
    /// assert_eq!(parser.parse()?, JsonValue::Number(42.0));
    /// assert!(JsonParser::new("@").is_err());
    /// # Ok::<(), rust_json_parser::JsonError>(())
    /// ```
    pub fn new(input: &str) -> Result<JsonParser> {
        if input.is_empty() {
            return Err(JsonError::UnexpectedEndOfInput {
                expected: "JSON value".to_string(),
                position: 0,
            });
        }
        let tokens = Tokenizer::new(input).tokenize()?;
        Ok(Self {
            tokens,
            position: 0,
        })
    }

    /// Parses one value from the current cursor and requires the input to end.
    ///
    /// Use this method immediately after [`new`](Self::new) to parse a complete
    /// document. On success, the cursor is at the end; another call returns an
    /// end-of-input error.
    ///
    /// # Errors
    ///
    /// Returns [`JsonError::UnexpectedToken`] for misplaced tokens or tokens
    /// remaining after the value. Returns [`JsonError::UnexpectedEndOfInput`]
    /// when a value or required delimiter is missing at the end of the input.
    ///
    /// # Examples
    ///
    /// ```
    /// use rust_json_parser::{JsonError, JsonParser, JsonValue};
    ///
    /// assert_eq!(JsonParser::new("true")?.parse()?, JsonValue::Boolean(true));
    /// let result = JsonParser::new("true false")?.parse();
    /// assert!(matches!(result, Err(JsonError::UnexpectedToken { .. })));
    /// # Ok::<(), JsonError>(())
    /// ```
    pub fn parse(&mut self) -> Result<JsonValue> {
        let parsed_data = self.parse_value()?;

        if let Some(token) = self.tokens.get(self.position) {
            return Err(JsonError::UnexpectedToken {
                expected: "End of input".to_string(),
                found: format!("{:?}", token),
                position: self.position,
            });
        }
        Ok(parsed_data)
    }

    /// Parses the next value, leaving any following tokens unconsumed.
    ///
    /// Arrays and objects are parsed recursively. Unlike [`parse`](Self::parse),
    /// this method does not require the value to be the last one in the input.
    /// Prefer `parse` when validating a complete document.
    ///
    /// # Errors
    ///
    /// Returns [`JsonError::UnexpectedToken`] for a token or container structure
    /// that cannot form a value, or [`JsonError::UnexpectedEndOfInput`] when the
    /// value is missing or incomplete. The cursor is not reset after an error.
    ///
    /// # Examples
    ///
    /// ```
    /// use rust_json_parser::{JsonParser, JsonValue};
    ///
    /// let mut parser = JsonParser::new("1 true")?;
    /// assert_eq!(parser.parse_value()?, JsonValue::Number(1.0));
    /// assert_eq!(parser.parse_value()?, JsonValue::Boolean(true));
    /// # Ok::<(), rust_json_parser::JsonError>(())
    /// ```
    pub fn parse_value(&mut self) -> Result<JsonValue> {
        let value = match self.tokens.get_mut(self.position) {
            Some(Token::Boolean(value)) => {
                self.position += 1;
                return Ok(JsonValue::Boolean(*value));
            }
            Some(Token::String(value)) => {
                self.position += 1;
                Ok(JsonValue::String(std::mem::take(value)))
            }
            Some(Token::Number(value)) => {
                self.position += 1;
                Ok(JsonValue::Number(*value))
            }
            Some(Token::LeftBracket) => {
                self.advance();
                self.parse_array()
            }
            Some(Token::LeftBrace) => {
                self.advance();
                self.parse_object()
            }
            Some(Token::Null) => {
                self.advance();
                Ok(JsonValue::Null)
            }
            Some(token) => {
                return Err(JsonError::UnexpectedToken {
                    expected: "JSON value".to_string(),
                    found: format!("{token:?}"),
                    position: self.position,
                });
            }
            None => {
                return Err(JsonError::UnexpectedEndOfInput {
                    expected: "JSON value".to_string(),
                    position: self.position,
                });
            }
        };
        value
    }

    /// Consumes the current token, leaving the cursor unchanged at end of input.
    fn advance(&mut self) -> Option<&Token> {
        let token = self.tokens.get(self.position);
        if self.is_at_end() {
            token
        } else {
            self.position += 1;
            token
        }
    }

    /// Looks one token ahead of the current cursor without consuming anything.
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.position + 1)
    }

    /// Reports whether every token has been consumed.
    fn is_at_end(&self) -> bool {
        self.position >= self.tokens.len()
    }
    /// Extracts an owned object key, rejecting non-string values.
    fn get_jsonvalue_string(&self, jsonvalue: JsonValue) -> Result<String> {
        let result = match jsonvalue {
            JsonValue::String(key) => key,
            unexpected => {
                return Err(JsonError::UnexpectedToken {
                    expected: "JSON value".to_string(),
                    found: format!("{:?}", unexpected),
                    position: self.position,
                });
            }
        };
        Ok(result)
    }
    /// Checks whether a token can end an array element before a comma.
    fn is_valid_before_comma_array(&self, token: Option<&Token>) -> bool {
        matches!(
            token,
            Some(
                Token::Number(_)
                    | Token::Boolean(_)
                    | Token::String(_)
                    | Token::RightBracket
                    | Token::RightBrace
                    | Token::Null
            )
        )
    }
    /// Checks whether a token can start an array element after a comma.
    fn is_valid_after_comma_array(&self, token: Option<&Token>) -> bool {
        matches!(
            token,
            Some(
                Token::Number(_)
                    | Token::Boolean(_)
                    | Token::String(_)
                    | Token::LeftBracket
                    | Token::LeftBrace
                    | Token::Null
            )
        )
    }

    /// Parses object entries after the opening brace has already been consumed.
    ///
    /// Consumes the closing brace on success. Requires string keys and valid
    /// separators, returning a structural error for missing or misplaced tokens.
    /// A non-string key returns [`JsonError::UnexpectedToken`], although its
    /// `expected` text currently reads `JSON value` rather than naming a string.
    /// Inserting into the map gives the last occurrence of a duplicate key priority.
    fn parse_object(&mut self) -> Result<JsonValue> {
        let mut hash_items: HashMap<String, JsonValue> = HashMap::new();
        let mut current_key = String::new();
        while let Some(token) = self.tokens.get(self.position) {
            match token {
                Token::RightBrace => {
                    self.advance();
                    return Ok(JsonValue::Object(hash_items));
                }
                Token::Colon => {
                    let prev_position = self.position.checked_sub(1);
                    if let Some(pos) = prev_position {
                        if !matches!(self.tokens.get(pos), Some(Token::String(_))) {
                            return Err(JsonError::UnexpectedToken {
                                expected: "String".to_string(),
                                found: ":".to_string(),
                                position: self.position,
                            });
                        }
                    } else {
                        return Err(JsonError::UnexpectedEndOfInput {
                            expected: "Invalid token position".to_string(),
                            position: self.position,
                        });
                    }
                    self.advance();
                    let value = self.parse_value()?;
                    hash_items.insert(std::mem::take(&mut current_key), value);
                    // parse_value leaves the cursor after this entry's value.
                    let next_token = self.tokens.get(self.position);

                    match next_token {
                        Some(Token::Comma) | Some(Token::RightBrace) => {
                            continue;
                        }
                        Some(token) => {
                            return Err(JsonError::UnexpectedToken {
                                expected: "',' or '}'".to_string(),
                                found: format!("{token:?}"),
                                position: self.position,
                            });
                        }
                        None => {
                            return Err(JsonError::UnexpectedEndOfInput {
                                expected: "',' or '}'".to_string(),
                                position: self.position,
                            });
                        }
                    }
                }
                Token::Comma => {
                    if hash_items.is_empty() {
                        return Err(JsonError::UnexpectedToken {
                            expected: "String".to_string(),
                            found: ",".to_string(),
                            position: self.position,
                        });
                    }
                    match self.peek() {
                        Some(token) => {
                            if !matches!(Some(token), Some(Token::String(_))) {
                                return Err(JsonError::UnexpectedToken {
                                    expected: "String".to_string(),
                                    found: format!("{token:?}"),
                                    position: self.position + 1,
                                });
                            } else {
                                self.advance();
                            }
                        }
                        None => {
                            return Err(JsonError::UnexpectedEndOfInput {
                                expected: "String".to_string(),
                                position: self.position + 1,
                            });
                        }
                    }
                    let parsed_value = self.parse_value()?;
                    current_key = self.get_jsonvalue_string(parsed_value)?;

                    match self.tokens.get(self.position) {
                        Some(Token::Colon) => {}
                        Some(token) => {
                            return Err(JsonError::UnexpectedToken {
                                expected: "':'".to_string(),
                                found: format!("{token:?}"),
                                position: self.position,
                            });
                        }
                        None => {
                            return Err(JsonError::UnexpectedEndOfInput {
                                expected: "':'".to_string(),
                                position: self.position,
                            });
                        }
                    }
                }
                _ => {
                    let parsed_key = self.parse_value()?;
                    current_key = self.get_jsonvalue_string(parsed_key)?;

                    match self.tokens.get(self.position) {
                        Some(Token::Colon) => {
                            continue;
                        }
                        Some(token) => {
                            return Err(JsonError::UnexpectedToken {
                                expected: "':'".to_string(),
                                found: format!("{token:?}"),
                                position: self.position,
                            });
                        }
                        None => {
                            return Err(JsonError::UnexpectedEndOfInput {
                                expected: "':'".to_string(),
                                position: self.position,
                            });
                        }
                    }
                }
            }
        }
        Err(JsonError::UnexpectedEndOfInput {
            expected: "'}' ".to_string(),
            position: self.position,
        })
    }

    /// Parses array elements after the opening bracket has already been consumed.
    ///
    /// Consumes the closing bracket on success. Missing elements, separators,
    /// or closing brackets produce a structural error. A misplaced comma reports
    /// the placeholder `Invalid` in `found`; a token that follows an element
    /// without a comma is rendered as an `Option`, such as `Some(Number(2.0))`.
    fn parse_array(&mut self) -> Result<JsonValue> {
        let mut array_data: Vec<JsonValue> = Vec::new();
        while let Some(token) = self.tokens.get(self.position) {
            match token {
                Token::RightBracket => {
                    self.advance();
                    return Ok(JsonValue::Array(array_data));
                }
                Token::Comma => {
                    let current_position = &self.position;
                    let previous_position = current_position.checked_sub(1);
                    match previous_position {
                        Some(position) => {
                            let previous_token = self.tokens.get(position);
                            let next_token = self.peek();

                            let previous_valid = self.is_valid_before_comma_array(previous_token);
                            let next_valid = self.is_valid_after_comma_array(next_token);

                            if !previous_valid || !next_valid {
                                return Err(JsonError::UnexpectedToken {
                                    expected: "], }, or Json value".to_string(),
                                    found: "Invalid".to_string(),
                                    position: self.position,
                                });
                            } else {
                                self.advance();
                            }
                        }
                        None => {
                            return Err(JsonError::UnexpectedToken {
                                expected: "], }, or Json value".to_string(),
                                found: format!("{:?}", token),
                                position: self.position,
                            });
                        }
                    }
                }
                _ => {
                    array_data.push(self.parse_value()?);
                    let current_token = self.tokens.get(self.position);
                    match current_token {
                        Some(Token::Comma) => {
                            continue;
                        }
                        Some(Token::RightBracket) => {
                            continue;
                        }
                        None => {
                            return Err(JsonError::UnexpectedEndOfInput {
                                expected: "JSON value".to_string(),
                                position: self.position,
                            });
                        }
                        _ => {
                            return Err(JsonError::UnexpectedToken {
                                expected: ",".to_string(),
                                found: format!("{:?}", current_token),
                                position: self.position,
                            });
                        }
                    }
                }
            }
        }
        Err(JsonError::UnexpectedEndOfInput {
            expected: "Valid Json".to_string(),
            position: self.position,
        })
    }
}

#[cfg(test)]
mod test {

    use super::*;

    type Result<T> = std::result::Result<T, JsonError>;

    #[test]
    fn test_parse_string() -> Result<()> {
        let mut parser = JsonParser::new(r#""hello world""#)?;
        let result = parser.parse()?;
        assert_eq!(result, JsonValue::String("hello world".to_string()));
        Ok(())
    }

    #[test]
    fn test_parse_empty_string() -> Result<()> {
        let mut parser = JsonParser::new(r#""""#)?;
        let result = parser.parse()?;
        assert_eq!(result, JsonValue::String(String::new()));
        Ok(())
    }
    #[test]
    fn test_parse_number() -> Result<()> {
        let mut parser = JsonParser::new("42")?;
        let value = parser.parse()?;
        assert_eq!(value, JsonValue::Number(42.0));
        Ok(())
    }

    #[test]
    fn test_parse_boolean_true() -> Result<()> {
        let mut parser = JsonParser::new("true")?;
        let value = parser.parse()?;
        assert_eq!(value, JsonValue::Boolean(true));
        Ok(())
    }

    #[test]
    fn test_parse_null() -> Result<()> {
        let mut parser = JsonParser::new("null")?;
        let value = parser.parse()?;
        assert_eq!(value, JsonValue::Null);
        Ok(())
    }

    #[test]
    fn test_parse_simple_string() -> Result<()> {
        let mut parser = JsonParser::new(r#""hello""#)?;
        let value = parser.parse()?;
        assert_eq!(value, JsonValue::String("hello".to_string()));
        Ok(())
    }
    #[test]
    fn test_parse_error_empty() {
        let result = JsonParser::new("");
        assert!(result.is_err());

        match result {
            Err(JsonError::UnexpectedEndOfInput { expected, position }) => {
                assert_eq!(expected, "JSON value");
                assert_eq!(position, 0);
            }
            _ => panic!("Expected UnexpectedEndOfInput error"),
        }
    }

    #[test]
    fn test_parse_error_invalid_token() {
        let result = JsonParser::new("@");
        assert!(result.is_err());
    }

    #[test]
    fn test_parse_with_whitespace() -> Result<()> {
        let mut parser = JsonParser::new("  42  ")?;
        let result = parser.parse()?;
        assert_eq!(result, JsonValue::Number(42.0));

        let mut parser = JsonParser::new("\n\ttrue\n")?;
        let result = parser.parse()?;
        assert_eq!(result, JsonValue::Boolean(true));
        Ok(())
    }

    #[test]
    fn test_result_pattern_matching() -> Result<()> {
        let mut parser = JsonParser::new("42")?;
        let result = parser.parse();
        match result {
            Ok(JsonValue::Number(n)) => assert_eq!(n, 42.0),
            _ => panic!("Expected successful number parse"),
        }

        let result = JsonParser::new("@invalid@");

        match result {
            Err(JsonError::UnexpectedToken { .. }) => Ok(()),
            _ => panic!("Expected UnexpectedToken error"),
        }
    }
    #[test]
    fn test_parser_creation() {
        let parser = JsonParser::new("42");
        assert!(parser.is_ok());
    }

    #[test]
    fn test_parser_creation_tokenize_error() {
        let parser = JsonParser::new(r#""\q""#);
        assert!(parser.is_err());
    }
    #[test]
    fn test_parse_negative_number() -> Result<()> {
        let mut parser = JsonParser::new("-3.14")?;
        let value = parser.parse()?;
        assert_eq!(value, JsonValue::Number(-3.14));
        Ok(())
    }

    #[test]
    fn test_parse_boolean_false() -> Result<()> {
        let mut parser = JsonParser::new("false")?;
        let value = parser.parse()?;
        assert_eq!(value, JsonValue::Boolean(false));
        Ok(())
    }

    #[test]
    fn test_parse_empty_input() {
        // Empty input must fail before a value can be returned.
        let result = match JsonParser::new("") {
            Ok(mut parser) => parser.parse(),
            Err(e) => Err(e),
        };
        assert!(result.is_err());
    }

    #[test]
    fn test_parse_whitespace_only() {
        let result = match JsonParser::new("   ") {
            Ok(mut parser) => parser.parse(),
            Err(e) => Err(e),
        };
        assert!(result.is_err());
    }

    #[test]
    fn test_parse_string_with_newline() -> Result<()> {
        let mut parser = JsonParser::new(r#""hello\nworld""#)?;
        let value = parser.parse()?;
        assert_eq!(value, JsonValue::String("hello\nworld".to_string()));
        Ok(())
    }

    #[test]
    fn test_parse_string_with_unicode() -> Result<()> {
        let mut parser = JsonParser::new(r#""\u0048\u0065\u006c\u006c\u006f""#)?;
        let value = parser.parse()?;
        assert_eq!(value, JsonValue::String("Hello".to_string()));
        Ok(())
    }

    #[test]
    fn test_parse_complex_escapes() -> Result<()> {
        let mut parser = JsonParser::new(r#""line1\nline2\t\"quoted\"\u0021""#)?;
        let value = parser.parse()?;
        assert_eq!(
            value,
            JsonValue::String("line1\nline2\t\"quoted\"!".to_string())
        );
        Ok(())
    }
    #[test]
    fn test_parse_string_with_tab() -> Result<()> {
        let mut parser = JsonParser::new(r#""col1\tcol2""#)?;
        let value = parser.parse()?;
        assert_eq!(value, JsonValue::String("col1\tcol2".to_string()));
        Ok(())
    }

    #[test]
    fn test_parse_string_with_quotes() -> Result<()> {
        let mut parser = JsonParser::new(r#""say \"hi\"""#)?;
        let value = parser.parse()?;
        assert_eq!(value, JsonValue::String("say \"hi\"".to_string()));
        Ok(())
    }
}

#[cfg(test)]
mod array_tests {
    use super::*;

    #[test]
    fn test_parse_deeply_nested() -> Result<()> {
        let mut parser = JsonParser::new("[[[1]]]")?;
        let value = parser.parse()?;
        let expected = JsonValue::Array(vec![JsonValue::Array(vec![JsonValue::Array(vec![
            JsonValue::Number(1.0),
        ])])]);
        assert_eq!(value, expected);
        Ok(())
    }
    #[test]
    fn test_parse_nested_arrays() -> Result<()> {
        let mut parser = JsonParser::new("[[1, 2], [3, 4]]")?;
        let value = parser.parse()?;
        let expected = JsonValue::Array(vec![
            JsonValue::Array(vec![JsonValue::Number(1.0), JsonValue::Number(2.0)]),
            JsonValue::Array(vec![JsonValue::Number(3.0), JsonValue::Number(4.0)]),
        ]);
        assert_eq!(value, expected);
        Ok(())
    }
    #[test]
    fn test_error_missing_comma_array() -> Result<()> {
        let result = JsonParser::new("[1 2 3]")?.parse();
        assert!(result.is_err());
        Ok(())
    }
    #[test]
    fn test_array_accessor() -> Result<()> {
        let mut parser = JsonParser::new("[1, 2, 3]")?;
        let value = parser.parse()?;
        assert_eq!(value.as_array().map(Vec::len), Some(3));
        Ok(())
    }

    #[test]
    fn test_parse_object_in_array() -> Result<()> {
        let mut parser = JsonParser::new(r#"[{"a": 1}, {"b": 2}]"#)?;
        let value = parser.parse()?;
        if let JsonValue::Array(arr) = value {
            assert_eq!(arr.len(), 2);
        } else {
            panic!("Expected array");
        }
        Ok(())
    }

    #[test]
    fn test_error_unclosed_array() -> Result<()> {
        let mut parser = JsonParser::new("[1, 2")?;
        let result = parser.parse();
        assert!(result.is_err());
        Ok(())
    }

    #[test]
    fn test_array_get_index() -> Result<()> {
        let mut parser = JsonParser::new("[10, 20, 30]")?;
        let value = parser.parse()?;
        assert_eq!(value.get_index(1), Some(&JsonValue::Number(20.0)));
        assert_eq!(value.get_index(5), None);
        Ok(())
    }

    #[test]
    fn test_error_trailing_comma_array() -> Result<()> {
        let mut parser = JsonParser::new("[1, 2,]")?;
        let result = parser.parse();
        assert!(result.is_err());
        Ok(())
    }
}

#[cfg(test)]
mod object_tests {
    use super::*;

    #[test]
    fn test_error_unclosed_object() -> Result<()> {
        let mut parser = JsonParser::new(r#"{"key": 1"#)?;
        let result = parser.parse();
        assert!(result.is_err());
        Ok(())
    }
    #[test]
    fn test_parse_nested_object() -> Result<()> {
        let mut parser = JsonParser::new(r#"{"outer": {"inner": 1}}"#)?;
        let value = parser.parse()?;
        if let JsonValue::Object(outer) = value {
            if let Some(JsonValue::Object(inner)) = outer.get("outer") {
                assert_eq!(inner.get("inner"), Some(&JsonValue::Number(1.0)));
            } else {
                panic!("Expected nested object");
            }
        } else {
            panic!("Expected object");
        }
        Ok(())
    }

    #[test]
    fn test_parse_array_in_object() -> Result<()> {
        let mut parser = JsonParser::new(r#"{"items": [1, 2, 3]}"#)?;
        let value = parser.parse()?;
        if let JsonValue::Object(obj) = value {
            if let Some(JsonValue::Array(arr)) = obj.get("items") {
                assert_eq!(arr.len(), 3);
            } else {
                panic!("Expected array");
            }
        } else {
            panic!("Expected object");
        }
        Ok(())
    }
    #[test]
    fn test_error_trailing_comma_object() -> Result<()> {
        let mut parser = JsonParser::new(r#"{"a": 1,}"#)?;
        let result = parser.parse();
        assert!(result.is_err());
        Ok(())
    }

    #[test]
    fn test_error_missing_colon() -> Result<()> {
        let mut parser = JsonParser::new(r#"{"key" 1}"#)?;
        let result = parser.parse();
        assert!(result.is_err());
        Ok(())
    }

    #[test]
    fn test_error_invalid_key() -> Result<()> {
        let mut parser = JsonParser::new(r#"{123: "value"}"#)?;
        let result = parser.parse();
        assert!(result.is_err());
        Ok(())
    }

    #[test]
    fn test_error_missing_comma_object() -> Result<()> {
        let mut parser = JsonParser::new(r#"{"a": 1 "b": 2}"#)?;
        let result = parser.parse();
        assert!(result.is_err());
        Ok(())
    }
    #[test]
    fn test_parse_empty_object() -> Result<()> {
        let mut parser = JsonParser::new("{}")?;
        let value = parser.parse()?;
        assert_eq!(value, JsonValue::Object(HashMap::new()));
        Ok(())
    }

    #[test]
    fn test_parse_object_single_key() -> Result<()> {
        let mut parser = JsonParser::new(r#"{"key": "value"}"#)?;
        let value = parser.parse()?;
        let mut expected = HashMap::new();
        expected.insert("key".to_string(), JsonValue::String("value".to_string()));
        assert_eq!(value, JsonValue::Object(expected));
        Ok(())
    }

    #[test]
    fn test_parse_object_multiple_keys() -> Result<()> {
        let mut parser = JsonParser::new(r#"{"name": "Alice", "age": 30}"#)?;
        let value = parser.parse()?;
        if let JsonValue::Object(obj) = value {
            assert_eq!(
                obj.get("name"),
                Some(&JsonValue::String("Alice".to_string()))
            );
            assert_eq!(obj.get("age"), Some(&JsonValue::Number(30.0)));
        } else {
            panic!("Expected object");
        }
        Ok(())
    }
    #[test]
    fn test_object_accessor() -> Result<()> {
        let mut parser = JsonParser::new(r#"{"name": "test"}"#)?;
        let value = parser.parse()?;
        assert_eq!(value.as_object().map(HashMap::len), Some(1));
        Ok(())
    }

    #[test]
    fn test_object_get() -> Result<()> {
        let mut parser = JsonParser::new(r#"{"name": "Alice", "age": 30}"#)?;
        let value = parser.parse()?;
        assert_eq!(
            value.get("name"),
            Some(&JsonValue::String("Alice".to_string()))
        );
        assert_eq!(value.get("missing"), None);
        Ok(())
    }
    #[test]
    fn test_error_leading_colon_object() -> Result<()> {
        let result = JsonParser::new("{: 1}")?.parse();
        assert!(matches!(result, Err(JsonError::UnexpectedToken { .. })));
        Ok(())
    }
}

#[cfg(test)]
mod error_tests {
    use super::*;

    /// Rejects a key without a colon after a comma instead of silently dropping it.
    #[test]
    fn test_error_key_without_colon_after_comma() -> Result<()> {
        let result = JsonParser::new(r#"{"a": 1, "b"}"#)?.parse();
        assert!(matches!(result, Err(JsonError::UnexpectedToken { .. })));
        Ok(())
    }

    /// Rejects input ending after an object key instead of inventing a null value.
    #[test]
    fn test_error_key_without_value() -> Result<()> {
        let result = JsonParser::new(r#"{"a""#)?.parse();
        assert!(matches!(
            result,
            Err(JsonError::UnexpectedEndOfInput { .. })
        ));
        Ok(())
    }

    /// Requires a closing brace even when the object has no entries.
    #[test]
    fn test_error_lone_open_brace() -> Result<()> {
        let result = JsonParser::new("{")?.parse();
        assert!(matches!(
            result,
            Err(JsonError::UnexpectedEndOfInput { .. })
        ));
        Ok(())
    }

    /// Rejects consecutive commas instead of skipping the missing array element.
    #[test]
    fn test_error_double_comma_array() -> Result<()> {
        let result = JsonParser::new("[1,,2]")?.parse();
        assert!(matches!(result, Err(JsonError::UnexpectedToken { .. })));
        Ok(())
    }

    /// Requires an array element before the first comma.
    #[test]
    fn test_error_leading_comma_array() -> Result<()> {
        let result = JsonParser::new("[,1]")?.parse();
        assert!(matches!(result, Err(JsonError::UnexpectedToken { .. })));
        Ok(())
    }

    /// Requires a comma between a nested array and the following element.
    #[test]
    fn test_error_missing_comma_after_nested_array() -> Result<()> {
        let result = JsonParser::new("[[1] 2]")?.parse();
        assert!(matches!(result, Err(JsonError::UnexpectedToken { .. })));
        Ok(())
    }

    /// Requires parse() to reject tokens after a complete top-level value.
    #[test]
    fn test_error_trailing_tokens() -> Result<()> {
        let result = JsonParser::new("[1] 2")?.parse();
        assert!(matches!(result, Err(JsonError::UnexpectedToken { .. })));
        Ok(())
    }
    #[test]
    fn test_parse_empty_array() -> Result<()> {
        let mut parser = JsonParser::new("[]")?;
        let value = parser.parse()?;
        assert_eq!(value, JsonValue::Array(vec![]));
        Ok(())
    }

    #[test]
    fn test_parse_array_single() -> Result<()> {
        let mut parser = JsonParser::new("[1]")?;
        let value = parser.parse()?;
        assert_eq!(value, JsonValue::Array(vec![JsonValue::Number(1.0)]));
        Ok(())
    }

    #[test]
    fn test_parse_array_multiple() -> Result<()> {
        let mut parser = JsonParser::new("[1, 2, 3]")?;
        let value = parser.parse()?;
        let expected = JsonValue::Array(vec![
            JsonValue::Number(1.0),
            JsonValue::Number(2.0),
            JsonValue::Number(3.0),
        ]);
        assert_eq!(value, expected);
        Ok(())
    }

    #[test]
    fn test_parse_array_mixed_types() -> Result<()> {
        let mut parser = JsonParser::new(r#"[1, "two", true, null]"#)?;
        let value = parser.parse()?;
        let expected = JsonValue::Array(vec![
            JsonValue::Number(1.0),
            JsonValue::String("two".to_string()),
            JsonValue::Boolean(true),
            JsonValue::Null,
        ]);
        assert_eq!(value, expected);
        Ok(())
    }
}
