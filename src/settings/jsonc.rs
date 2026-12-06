//! Changes to one member of a JSON-with-comments object, as VS Code makes
//! them to settings.json: the member's value replaced where it is, a new
//! one added at the end (or where the template has it commented out), one
//! taken out with its line. Everything else, comments and layout, stays
//! as it was.

use std::ops::Range;

/// A member of the top-level object: `"key": value,`.
struct Member {
    key: String,
    /// Where its key's opening quote is.
    start: usize,
    value: Range<usize>,
    /// Where the comma after it is, if one is.
    comma: Option<usize>,
}

/// The top-level object: its braces, members, and the line comments
/// among them (`// "editor.tabSize": 4,` in the template).
struct Object {
    close: usize,
    members: Vec<Member>,
    comments: Vec<Range<usize>>,
}

/// `text` with the member `key` set to `value` (JSON, as written), or
/// taken out with `None`.
pub fn set_member(text: &str, key: &str, value: Option<&str>) -> Result<String, String> {
    let object = scan(text)?;
    let mut text = text.to_string();
    let found: Vec<&Member> = object.members.iter().filter(|m| m.key == key).collect();
    match (found.last(), value) {
        // The last one is the one in force: it takes the value.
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
                    // The member before it needs its comma now.
                    let before = object.members.iter().rfind(|m| m.value.end < comment.start);
                    text.replace_range(comment, &format!("{line},"));
                    add_comma(&mut text, before);
                }
                None => {
                    let indent = indent(&text, &object);
                    let at = text[..object.close].trim_end().len();
                    // `{}`: the brace goes on a line of its own.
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

fn quoted(key: &str) -> String {
    serde_json::Value::from(key).to_string()
}

/// A comma after `member`'s value, unless it has one.
fn add_comma(text: &mut String, member: Option<&Member>) {
    if let Some(member) = member
        && member.comma.is_none()
    {
        text.insert(member.value.end, ',');
    }
}

/// What taking `member` out removes: it and its comma, and its whole line
/// where nothing else is on it.
fn removal(text: &str, member: &Member) -> Range<usize> {
    let end = member.comma.map_or(member.value.end, |comma| comma + 1);
    let line_start = text[..member.start].rfind('\n').map_or(0, |i| i + 1);
    let line_end = text[end..].find('\n').map_or(text.len(), |i| end + i);
    let alone =
        text[line_start..member.start].trim().is_empty() && text[end..line_end].trim().is_empty();
    if alone {
        // The line break too (the last line's, before it).
        if line_end < text.len() {
            line_start..line_end + 1
        } else {
            line_start.saturating_sub(1)..line_end
        }
    } else {
        // With the spaces after it, up to what follows on the line.
        let spaces = text[end..line_end].len() - text[end..line_end].trim_start().len();
        member.start..end + spaces
    }
}

/// The template's line for `key`: a comment of nothing but the member,
/// `// "key": value,`, possibly with a remark after.
fn commented_out(text: &str, object: &Object, key: &str) -> Option<Range<usize>> {
    let prefix = format!("{}:", quoted(key));
    object
        .comments
        .iter()
        .find(|comment| {
            let body = text[comment.start + 2..comment.end].trim_start();
            body.starts_with(&prefix)
        })
        .cloned()
}

/// The indentation of the object's first member or comment; four spaces
/// without one.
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

/// Past whitespace and comments from `i`; the line comments' ranges (from
/// `//` to the line's end) go into `comments`.
fn skip_trivia(bytes: &[u8], mut i: usize, comments: &mut Vec<Range<usize>>) -> usize {
    loop {
        match (bytes.get(i), bytes.get(i + 1)) {
            (Some(b' ' | b'\t' | b'\n' | b'\r'), _) => i += 1,
            (Some(b'/'), Some(b'/')) => {
                let end = bytes[i..]
                    .iter()
                    .position(|&b| b == b'\n')
                    .map_or(bytes.len(), |n| i + n);
                // Not the `\r` of a CRLF line.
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

/// Just past the string whose opening quote is at `i`.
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

/// Just past the value at `i`: a string, an object or array with all it
/// holds, or a number, `true`, `false` or `null`.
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
        // The last of two is the one in force.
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
        // A member before it gets its comma.
        let text = "{\n    \"a\": 1\n    // \"editor.tabSize\": 4,\n}\n";
        assert_eq!(
            set(text, "editor.tabSize", Some("2")),
            "{\n    \"a\": 1,\n    \"editor.tabSize\": 2,\n}\n"
        );
        // Only a comment that is the member: not one that names it.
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
