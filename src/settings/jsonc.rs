//! Edits one member of a JSON-with-comments object, keeping comments and
//! layout: replaces in place, appends (or uncomments the template's line), or
//! removes with its line.

use std::ops::Range;

/// A top-level `"key": value,`.
struct Member {
    key: String,
    /// Key's opening quote.
    start: usize,
    value: Range<usize>,
    /// Trailing comma, if any.
    comma: Option<usize>,
}

/// The top-level object: braces, members, and line comments.
struct Object {
    close: usize,
    members: Vec<Member>,
    comments: Vec<Range<usize>>,
}

/// `text` with `key` set to `value` (raw JSON), or removed for `None`.
pub fn set_member(text: &str, key: &str, value: Option<&str>) -> Result<String, String> {
    let object = scan(text)?;
    let mut text = text.to_string();
    let found: Vec<&Member> = object.members.iter().filter(|m| m.key == key).collect();
    match (found.last(), value) {
        // The last duplicate wins.
        (Some(member), Some(value)) => {
            text.replace_range(member.value.clone(), value);
        }
        (Some(_), None) => {
            for member in found.iter().rev() {
                let range = removal(&text, member);
                text.replace_range(range, "");
            }
        }
        (None, None) => {}
        (None, Some(value)) => {
            let line = format!("{}: {value}", quoted(key));
            match commented_out(&text, &object, key) {
                Some(comment) => {
                    // The previous member needs a comma.
                    let before = object.members.iter().rfind(|m| m.value.end < comment.start);
                    text.replace_range(comment, &format!("{line},"));
                    add_comma(&mut text, before);
                }
                None => {
                    let indent = indent(&text, &object);
                    let at = text[..object.close].trim_end().len();
                    // `{}`: put the brace on its own line.
                    let close_line = if text[at..object.close].contains('\n') {
                        ""
                    } else {
                        "\n"
                    };
                    text.insert_str(at, &format!("\n{indent}{line}{close_line}"));
                    add_comma(&mut text, object.members.last());
                }
            }
        }
    }
    Ok(text)
}

/// `text` with `key` set to `value` (raw JSON), or removed for `None`, in the
/// object that the top-level `block` holds; the block is added if missing.
pub fn set_nested(
    text: &str,
    block: &str,
    key: &str,
    value: Option<&str>,
) -> Result<String, String> {
    let object = scan(text)?;
    let Some(member) = object.members.iter().rfind(|m| m.key == block) else {
        return match value {
            Some(value) => {
                let inner = format!("{{ {}: {value} }}", quoted(key));
                set_member(text, block, Some(&inner))
            }
            None => Ok(text.to_string()),
        };
    };
    let range = member.value.clone();
    let inner = set_member(&text[range.clone()], key, value)
        .map_err(|_| format!("{} is not an object", quoted(block)))?;
    let mut text = text.to_string();
    text.replace_range(range, &inner);
    Ok(text)
}

/// The byte where the top-level member `key` that applies (the last) starts.
pub fn member_start(text: &str, key: &str) -> Option<usize> {
    let object = scan(text).ok()?;
    object
        .members
        .iter()
        .rfind(|m| m.key == key)
        .map(|m| m.start)
}

fn quoted(key: &str) -> String {
    serde_json::Value::from(key).to_string()
}

/// Adds a comma after `member` if missing.
fn add_comma(text: &mut String, member: Option<&Member>) {
    if let Some(member) = member
        && member.comma.is_none()
    {
        text.insert(member.value.end, ',');
    }
}

/// Range to remove for `member`: it, its comma, and its line if otherwise
/// empty.
fn removal(text: &str, member: &Member) -> Range<usize> {
    let end = member.comma.map_or(member.value.end, |comma| comma + 1);
    let line_start = text[..member.start].rfind('\n').map_or(0, |i| i + 1);
    let line_end = text[end..].find('\n').map_or(text.len(), |i| end + i);
    let alone =
        text[line_start..member.start].trim().is_empty() && text[end..line_end].trim().is_empty();
    if alone {
        // Plus the line break (before, on the last line).
        if line_end < text.len() {
            line_start..line_end + 1
        } else {
            line_start.saturating_sub(1)..line_end
        }
    } else {
        // Plus trailing spaces.
        let spaces = text[end..line_end].len() - text[end..line_end].trim_start().len();
        member.start..end + spaces
    }
}

/// The template's `// "key": value,` line, maybe with a remark: alone on
/// its line, not a remark after a value.
fn commented_out(text: &str, object: &Object, key: &str) -> Option<Range<usize>> {
    let prefix = format!("{}:", quoted(key));
    object
        .comments
        .iter()
        .find(|comment| {
            let line_start = text[..comment.start].rfind('\n').map_or(0, |i| i + 1);
            let body = text[comment.start + 2..comment.end].trim_start();
            text[line_start..comment.start].trim().is_empty() && body.starts_with(&prefix)
        })
        .cloned()
}

/// Indent of the first member or comment; else four spaces.
fn indent(text: &str, object: &Object) -> String {
    let first = object
        .members
        .iter()
        .map(|m| m.start)
        .chain(object.comments.iter().map(|c| c.start))
        .min();
    let Some(first) = first else {
        return "    ".into();
    };
    let line_start = text[..first].rfind('\n').map_or(0, |i| i + 1);
    let indent = &text[line_start..first];
    if indent.trim().is_empty() && !indent.is_empty() {
        indent.to_string()
    } else {
        "    ".into()
    }
}

fn scan(text: &str) -> Result<Object, String> {
    let bytes = text.as_bytes();
    let broken = || "settings.json is not an object".to_string();
    let mut comments = Vec::new();
    let mut i = skip_trivia(bytes, 0, &mut Vec::new());
    if bytes.get(i) != Some(&b'{') {
        return Err(broken());
    }
    i += 1;
    let mut members = Vec::new();
    loop {
        i = skip_trivia(bytes, i, &mut comments);
        match bytes.get(i) {
            Some(b'}') => {
                return Ok(Object {
                    close: i,
                    members,
                    comments,
                });
            }
            Some(b'"') => {}
            _ => return Err(broken()),
        }
        let start = i;
        i = string_end(bytes, i).ok_or_else(broken)?;
        let key: String = serde_json::from_str(&text[start..i]).map_err(|_| broken())?;
        i = skip_trivia(bytes, i, &mut comments);
        if bytes.get(i) != Some(&b':') {
            return Err(broken());
        }
        let value_start = skip_trivia(bytes, i + 1, &mut comments);
        let value_end = value_end(bytes, value_start).ok_or_else(broken)?;
        i = skip_trivia(bytes, value_end, &mut comments);
        let comma = (bytes.get(i) == Some(&b',')).then_some(i);
        if comma.is_some() {
            i += 1;
        }
        members.push(Member {
            key,
            start,
            value: value_start..value_end,
            comma,
        });
    }
}

/// Skips whitespace and comments; collects line comment ranges.
fn skip_trivia(bytes: &[u8], mut i: usize, comments: &mut Vec<Range<usize>>) -> usize {
    loop {
        match (bytes.get(i), bytes.get(i + 1)) {
            (Some(b' ' | b'\t' | b'\n' | b'\r'), _) => i += 1,
            (Some(b'/'), Some(b'/')) => {
                let end = bytes[i..]
                    .iter()
                    .position(|&b| b == b'\n')
                    .map_or(bytes.len(), |n| i + n);
                // Exclude a CRLF's `\r`.
                let end = if end > i && bytes[end - 1] == b'\r' {
                    end - 1
                } else {
                    end
                };
                comments.push(i..end);
                i = end;
            }
            (Some(b'/'), Some(b'*')) => {
                i = bytes[i + 2..]
                    .windows(2)
                    .position(|w| w == b"*/")
                    .map_or(bytes.len(), |n| i + 2 + n + 2);
            }
            _ => return i,
        }
    }
}

/// Just past the string opening at `i`.
fn string_end(bytes: &[u8], mut i: usize) -> Option<usize> {
    i += 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'"' => return Some(i + 1),
            _ => i += 1,
        }
    }
    None
}

/// Just past the value at `i`.
fn value_end(bytes: &[u8], i: usize) -> Option<usize> {
    match bytes.get(i)? {
        b'"' => string_end(bytes, i),
        b'{' | b'[' => {
            let mut depth = 0;
            let mut at = i;
            while at < bytes.len() {
                match bytes[at] {
                    b'"' => {
                        at = string_end(bytes, at)?;
                        continue;
                    }
                    b'/' if matches!(bytes.get(at + 1), Some(b'/' | b'*')) => {
                        at = skip_trivia(bytes, at, &mut Vec::new());
                        continue;
                    }
                    b'{' | b'[' => depth += 1,
                    b'}' | b']' => {
                        depth -= 1;
                        if depth == 0 {
                            return Some(at + 1);
                        }
                    }
                    _ => {}
                }
                at += 1;
            }
            None
        }
        _ => {
            let len = bytes[i..]
                .iter()
                .position(|b| matches!(b, b',' | b'}' | b']' | b'/' | b' ' | b'\t' | b'\r' | b'\n'))
                .unwrap_or(bytes.len() - i);
            (len > 0).then_some(i + len)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(text: &str, key: &str, value: Option<&str>) -> String {
        set_member(text, key, value).unwrap()
    }

    #[test]
    fn sets_in_a_language_block() {
        let text = "{\n    \"[md]\": {\n        \"a\": 1, // mine\n    },\n}\n";
        let set = |text: &str, value| set_nested(text, "[md]", "a", value).unwrap();
        assert_eq!(
            set(text, Some("2")),
            "{\n    \"[md]\": {\n        \"a\": 2, // mine\n    },\n}\n"
        );
        let added = set_nested(text, "[md]", "b", Some("3")).unwrap();
        assert_eq!(
            added,
            "{\n    \"[md]\": {\n        \"a\": 1, // mine\n        \"b\": 3\n    },\n}\n"
        );
        let block = set_nested("{\n}\n", "[md]", "a", Some("1")).unwrap();
        assert_eq!(block, "{\n    \"[md]\": { \"a\": 1 }\n}\n");
        assert_eq!(set_nested("{}", "[md]", "a", None).unwrap(), "{}");
        assert!(set_nested("{\"[md]\": 4}", "[md]", "a", Some("1")).is_err());
    }

    #[test]
    fn replaces_a_value_where_it_is() {
        let text = "{\n    // mine\n    \"a\": 1, // one\n    \"b\": [1, {\"x\": \"}\"}]\n}\n";
        assert_eq!(
            set(text, "a", Some("2")),
            "{\n    // mine\n    \"a\": 2, // one\n    \"b\": [1, {\"x\": \"}\"}]\n}\n"
        );
        assert_eq!(
            set(text, "b", Some("[80, 100]")),
            "{\n    // mine\n    \"a\": 1, // one\n    \"b\": [80, 100]\n}\n"
        );
        // The last duplicate wins.
        assert_eq!(
            set("{\"a\": 1, \"a\": 2}", "a", Some("3")),
            "{\"a\": 1, \"a\": 3}"
        );
    }

    #[test]
    fn adds_at_the_end_with_a_comma_before() {
        assert_eq!(set("{}", "a", Some("1")), "{\n    \"a\": 1\n}");
        assert_eq!(set("{\n}\n", "a", Some("1")), "{\n    \"a\": 1\n}\n");
        assert_eq!(
            set("{\n\t\"a\": 1 // one\n}\n", "b", Some("true")),
            "{\n\t\"a\": 1, // one\n\t\"b\": true\n}\n",
            "the file's tabs, the comment kept after the comma"
        );
        assert_eq!(
            set("{\n  \"a\": 1,\n  // the end\n}", "b", Some("2")),
            "{\n  \"a\": 1,\n  // the end\n  \"b\": 2\n}"
        );
        assert_eq!(
            set("// a \"b\": {\n{\"s\": \"{//}\"}", "b", Some("2")),
            "// a \"b\": {\n{\"s\": \"{//}\",\n    \"b\": 2\n}",
            "braces in comments and strings are not the object's"
        );
    }

    #[test]
    fn uncomments_the_templates_line() {
        let text = "{\n    // Tab Size: ...\n    // \"editor.tabSize\": 4,\n\n    // \"files.autoSave\": \"off\", // or \"onFocusChange\"\n}\n";
        assert_eq!(
            set(text, "files.autoSave", Some("\"onFocusChange\"")),
            "{\n    // Tab Size: ...\n    // \"editor.tabSize\": 4,\n\n    \"files.autoSave\": \"onFocusChange\",\n}\n"
        );
        // The previous member gets a comma.
        let text = "{\n    \"a\": 1\n    // \"editor.tabSize\": 4,\n}\n";
        assert_eq!(
            set(text, "editor.tabSize", Some("2")),
            "{\n    \"a\": 1,\n    \"editor.tabSize\": 2,\n}\n"
        );
        // Only a comment that is the member, not one naming it.
        let text = "{\n    // see \"editor.tabSize\": below\n}";
        assert_eq!(
            set(text, "editor.tabSize", Some("2")),
            "{\n    // see \"editor.tabSize\": below\n    \"editor.tabSize\": 2\n}"
        );
    }

    #[test]
    fn takes_a_member_out_with_its_line() {
        let text = "{\n    // keep\n    \"a\": 1,\n    \"b\": 2 // two\n}\n";
        assert_eq!(
            set(text, "a", None),
            "{\n    // keep\n    \"b\": 2 // two\n}\n"
        );
        assert_eq!(
            set(text, "b", None),
            "{\n    // keep\n    \"a\": 1,\n    // two\n}\n",
            "not the comment after it"
        );
        assert_eq!(set("{\"a\": 1, \"b\": 2}", "a", None), "{\"b\": 2}");
        assert_eq!(
            set("{\n\"a\": 1,\n\"a\": 2\n}", "a", None),
            "{\n}",
            "every one"
        );
        assert_eq!(set(text, "zzz", None), text, "nothing to take");
    }

    #[test]
    fn says_when_it_is_not_an_object() {
        assert!(set_member("[1]", "a", Some("1")).is_err());
        assert!(set_member("{\"a\" 1}", "a", Some("1")).is_err());
        assert!(set_member("{\"a\": \"open", "a", Some("1")).is_err());
    }
}
