use std::fs;
use std::path::{Path, PathBuf};

const KNOWN_FILES: [&str; 16] = [
    "src/home_view.rs",
    "src/title_logo.rs",
    "src/ui/screens.rs",
    "src/ui/settings_view.rs",
    "src/ui/tmdb_filters_view.rs",
    "src/ui/detail_view.rs",
    "src/ui/versions_view.rs",
    "src/ui/catalog_view.rs",
    "src/ui/login_view.rs",
    "src/ui/profiles_view.rs",
    "src/start_screen.rs",
    "src/theme.rs",
    "src/widgets.rs",
    "src/widgets/form.rs",
    "src/widgets/buttons.rs",
    "src/widgets/player.rs",
];

const CONTROL_METHODS: [&str; 17] = [
    "button",
    "small_button",
    "checkbox",
    "radio",
    "radio_value",
    "selectable_label",
    "selectable_value",
    "toggle_value",
    "text_edit_singleline",
    "text_edit_multiline",
    "menu_button",
    "separator",
    "spinner",
    "hyperlink",
    "hyperlink_to",
    "link",
    "collapsing",
];

const CONTROL_TYPES: [&str; 15] = [
    "Button",
    "Checkbox",
    "ComboBox",
    "Slider",
    "DragValue",
    "TextEdit",
    "Spinner",
    "ProgressBar",
    "Separator",
    "SelectableLabel",
    "RadioButton",
    "ImageButton",
    "Hyperlink",
    "Link",
    "CollapsingHeader",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Token {
    pub(super) text: String,
    pub(super) line: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Offence {
    line: usize,
    kind: &'static str,
    text: String,
}

/// Splits the source into tokens, dropping comments and the contents of string and char
/// literals, and keeping each token's 1-based source line.
pub(super) fn tokenize(src: &str) -> Vec<Token> {
    let chars: Vec<char> = src.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0usize;
    let mut line = 1usize;
    while i < chars.len() {
        let c = chars[i];
        if c == '\n' {
            line += 1;
            i += 1;
            continue;
        }
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
            i += 2;
            let mut depth = 1usize;
            while i < chars.len() && depth > 0 {
                if chars[i] == '\n' {
                    line += 1;
                    i += 1;
                } else if chars[i] == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
                    depth += 1;
                    i += 2;
                } else if chars[i] == '*' && i + 1 < chars.len() && chars[i + 1] == '/' {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            continue;
        }
        if let Some((end, end_line)) = raw_string_at(&chars, i, line) {
            tokens.push(Token {
                text: "LIT".to_owned(),
                line,
            });
            line = end_line;
            i = end;
            continue;
        }
        if c == 'b' && i + 1 < chars.len() && chars[i + 1] == '"' {
            let (end, end_line) = skip_quoted(&chars, i + 1, line);
            tokens.push(Token {
                text: "LIT".to_owned(),
                line,
            });
            line = end_line;
            i = end;
            continue;
        }
        if c == 'b' && i + 1 < chars.len() && chars[i + 1] == '\'' {
            if let Some((end, end_line)) = char_literal_at(&chars, i + 1, line) {
                tokens.push(Token {
                    text: "LIT".to_owned(),
                    line,
                });
                line = end_line;
                i = end;
                continue;
            }
        }
        if c == '"' {
            let (end, end_line) = skip_quoted(&chars, i, line);
            tokens.push(Token {
                text: "LIT".to_owned(),
                line,
            });
            line = end_line;
            i = end;
            continue;
        }
        if c == '\'' {
            if let Some((end, end_line)) = char_literal_at(&chars, i, line) {
                tokens.push(Token {
                    text: "LIT".to_owned(),
                    line,
                });
                line = end_line;
                i = end;
                continue;
            }
            // A lifetime: drop the tick and let the name be tokenized.
            i += 1;
            continue;
        }
        if c.is_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            tokens.push(Token {
                text: chars[start..i].iter().collect(),
                line,
            });
            continue;
        }
        if c.is_ascii_digit() {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            if i + 1 < chars.len() && chars[i] == '.' && chars[i + 1].is_ascii_digit() {
                i += 1;
                while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                    i += 1;
                }
            }
            tokens.push(Token {
                text: chars[start..i].iter().collect(),
                line,
            });
            continue;
        }
        if c == ':' && i + 1 < chars.len() && chars[i + 1] == ':' {
            tokens.push(Token {
                text: "::".to_owned(),
                line,
            });
            i += 2;
            continue;
        }
        if c == '-' && i + 1 < chars.len() && chars[i + 1] == '>' {
            tokens.push(Token {
                text: "->".to_owned(),
                line,
            });
            i += 2;
            continue;
        }
        tokens.push(Token {
            text: c.to_string(),
            line,
        });
        i += 1;
    }
    tokens
}

fn raw_string_at(chars: &[char], i: usize, start_line: usize) -> Option<(usize, usize)> {
    let mut j = i;
    if chars[j] == 'b' {
        if j + 1 < chars.len() && chars[j + 1] == 'r' {
            j += 2;
        } else {
            return None;
        }
    } else if chars[j] == 'r' {
        j += 1;
    } else {
        return None;
    }
    let mut hashes = 0usize;
    while j < chars.len() && chars[j] == '#' {
        hashes += 1;
        j += 1;
    }
    if j >= chars.len() || chars[j] != '"' {
        return None;
    }
    j += 1;
    let mut line = start_line;
    while j < chars.len() {
        if chars[j] == '\n' {
            line += 1;
            j += 1;
            continue;
        }
        if chars[j] == '"' {
            let mut k = j + 1;
            let mut closing = 0usize;
            while closing < hashes && k < chars.len() && chars[k] == '#' {
                closing += 1;
                k += 1;
            }
            if closing == hashes {
                return Some((k, line));
            }
        }
        j += 1;
    }
    Some((chars.len(), line))
}

fn skip_quoted(chars: &[char], quote: usize, start_line: usize) -> (usize, usize) {
    let mut i = quote + 1;
    let mut line = start_line;
    while i < chars.len() {
        match chars[i] {
            '\\' => {
                i += 1;
                if i < chars.len() {
                    if chars[i] == '\n' {
                        line += 1;
                    }
                    i += 1;
                }
            }
            '"' => {
                i += 1;
                break;
            }
            '\n' => {
                line += 1;
                i += 1;
            }
            _ => i += 1,
        }
    }
    (i, line)
}

fn char_literal_at(chars: &[char], tick: usize, start_line: usize) -> Option<(usize, usize)> {
    let next = tick + 1;
    if next >= chars.len() {
        return None;
    }
    if chars[next] == '\\' {
        let mut j = next + 1;
        let limit = (tick + 16).min(chars.len());
        while j < limit {
            if chars[j] == '\'' {
                return Some((j + 1, start_line));
            }
            if chars[j] == '\n' {
                return None;
            }
            j += 1;
        }
        return None;
    }
    if next + 1 < chars.len()
        && chars[next] != '\n'
        && chars[next] != '\''
        && chars[next + 1] == '\''
    {
        return Some((next + 2, start_line));
    }
    None
}

fn is_cfg_test_at(tokens: &[Token], i: usize) -> bool {
    i + 6 < tokens.len()
        && tokens[i].text == "#"
        && tokens[i + 1].text == "["
        && tokens[i + 2].text == "cfg"
        && tokens[i + 3].text == "("
        && tokens[i + 4].text == "test"
        && tokens[i + 5].text == ")"
        && tokens[i + 6].text == "]"
}

/// Index just past the item marked `#[cfg(test)]` starting at `i`: up to its matching
/// closing brace, or to `;` for a declaration such as `#[cfg(test)] mod x;`.
fn cfg_test_item_end(tokens: &[Token], i: usize) -> usize {
    let mut j = i + 7;
    let mut round_depth = 0i32;
    while j < tokens.len() {
        let t = tokens[j].text.as_str();
        match t {
            "(" | "[" => {
                round_depth += 1;
                j += 1;
            }
            ")" | "]" => {
                if round_depth > 0 {
                    round_depth -= 1;
                }
                j += 1;
            }
            ";" if round_depth == 0 => {
                j += 1;
                break;
            }
            "{" if round_depth == 0 => {
                let mut brace_depth = 0i32;
                while j < tokens.len() {
                    match tokens[j].text.as_str() {
                        "{" => {
                            brace_depth += 1;
                            j += 1;
                        }
                        "}" => {
                            brace_depth -= 1;
                            j += 1;
                            if brace_depth == 0 {
                                break;
                            }
                        }
                        _ => j += 1,
                    }
                }
                break;
            }
            _ => j += 1,
        }
    }
    j
}

/// Drops every item marked `#[cfg(test)]`, up to its matching closing brace or to `;`
/// for a declaration such as `#[cfg(test)] mod x;`.
pub(super) fn strip_cfg_test(tokens: Vec<Token>) -> Vec<Token> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < tokens.len() {
        if is_cfg_test_at(&tokens, i) {
            i = cfg_test_item_end(&tokens, i);
        } else {
            out.push(tokens[i].clone());
            i += 1;
        }
    }
    out
}

/// 1-based inclusive line ranges covered by `#[cfg(test)]` items in `tokens`.
pub(super) fn cfg_test_line_ranges(tokens: &[Token]) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut i = 0usize;
    while i < tokens.len() {
        if is_cfg_test_at(tokens, i) {
            let end = cfg_test_item_end(tokens, i);
            let last = if end > i + 1 { end - 1 } else { i };
            ranges.push((tokens[i].line, tokens[last].line));
            i = end;
        } else {
            i += 1;
        }
    }
    ranges
}

fn matching_paren(tokens: &[Token], open: usize) -> Option<usize> {
    let mut depth = 0i32;
    for (k, token) in tokens.iter().enumerate().skip(open) {
        match token.text.as_str() {
            "(" => depth += 1,
            ")" => {
                depth -= 1;
                if depth == 0 {
                    return Some(k);
                }
            }
            _ => {}
        }
    }
    None
}

fn split_args(inner: &[Token]) -> Vec<&[Token]> {
    if inner.is_empty() {
        return Vec::new();
    }
    let mut args = Vec::new();
    let mut start = 0usize;
    let mut depth = 0i32;
    for (k, token) in inner.iter().enumerate() {
        match token.text.as_str() {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => {
                if depth > 0 {
                    depth -= 1;
                }
            }
            "," if depth == 0 => {
                args.push(&inner[start..k]);
                start = k + 1;
            }
            _ => {}
        }
    }
    args.push(&inner[start..]);
    if args.last().is_some_and(|last| last.is_empty()) {
        args.pop();
    }
    args
}

fn join_tokens(tokens: &[Token]) -> String {
    tokens.iter().map(|t| t.text.as_str()).collect::<Vec<_>>().join("")
}

fn contains_radius(tokens: &[Token]) -> bool {
    tokens
        .iter()
        .any(|t| t.text == "SQUARE" || t.text.starts_with("RADIUS_"))
}

fn contains_font(tokens: &[Token]) -> bool {
    tokens.iter().any(|t| t.text.starts_with("FONT_"))
}

/// True when the `.` at `dot` sits directly after `egui::Spinner::new()`.
fn is_spinner_new_chain(tokens: &[Token], dot: usize) -> bool {
    dot >= 7
        && tokens[dot - 1].text == ")"
        && tokens[dot - 2].text == "("
        && tokens[dot - 3].text == "new"
        && tokens[dot - 4].text == "::"
        && tokens[dot - 5].text == "Spinner"
        && tokens[dot - 6].text == "::"
        && tokens[dot - 7].text == "egui"
}

#[derive(Clone, Debug)]
struct StyleMark {
    line: usize,
    target: usize,
    reason: String,
}

/// Finds `// style-ok: <reason>` marks in real line comments, skipping string, char and
/// block-comment contents. A mark alone on a line applies to the line below it; a mark
/// after code applies to its own line.
fn find_style_marks(src: &str) -> Vec<StyleMark> {
    let chars: Vec<char> = src.chars().collect();
    let mut marks = Vec::new();
    let mut i = 0usize;
    let mut line = 1usize;
    let mut line_start = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if c == '\n' {
            line += 1;
            i += 1;
            line_start = i;
            continue;
        }
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            let start = i;
            let mut j = i + 2;
            while j < chars.len() && chars[j] != '\n' {
                j += 1;
            }
            let body: String = chars[i + 2..j].iter().collect();
            if let Some(reason) = body.trim_start().strip_prefix("style-ok:") {
                let alone = chars[line_start..start].iter().all(|ch| ch.is_whitespace());
                marks.push(StyleMark {
                    line,
                    target: if alone { line + 1 } else { line },
                    reason: reason.trim().to_owned(),
                });
            }
            i = j;
            continue;
        }
        if c == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
            i += 2;
            let mut depth = 1usize;
            while i < chars.len() && depth > 0 {
                if chars[i] == '\n' {
                    line += 1;
                    i += 1;
                    line_start = i;
                } else if chars[i] == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
                    depth += 1;
                    i += 2;
                } else if chars[i] == '*' && i + 1 < chars.len() && chars[i + 1] == '/' {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            continue;
        }
        if let Some((end, _)) = raw_string_at(&chars, i, line) {
            advance_position(&chars, i, end, &mut line, &mut line_start);
            i = end;
            continue;
        }
        if c == 'b' && i + 1 < chars.len() && chars[i + 1] == '"' {
            let (end, _) = skip_quoted(&chars, i + 1, line);
            advance_position(&chars, i, end, &mut line, &mut line_start);
            i = end;
            continue;
        }
        if c == 'b' && i + 1 < chars.len() && chars[i + 1] == '\'' {
            if let Some((end, _)) = char_literal_at(&chars, i + 1, line) {
                i = end;
                continue;
            }
        }
        if c == '"' {
            let (end, _) = skip_quoted(&chars, i, line);
            advance_position(&chars, i, end, &mut line, &mut line_start);
            i = end;
            continue;
        }
        if c == '\'' {
            if let Some((end, _)) = char_literal_at(&chars, i, line) {
                i = end;
                continue;
            }
            i += 1;
            continue;
        }
        i += 1;
    }
    marks
}

fn advance_position(
    chars: &[char],
    from: usize,
    to: usize,
    line: &mut usize,
    line_start: &mut usize,
) {
    for (k, ch) in chars[from..to].iter().enumerate() {
        if *ch == '\n' {
            *line += 1;
            *line_start = from + k + 1;
        }
    }
}

fn find_offences(tokens: &[Token]) -> Vec<Offence> {
    let mut out = Vec::new();
    let len = tokens.len();
    for i in 0..len {
        let t = tokens[i].text.as_str();
        let line = tokens[i].line;
        // Colours.
        if t == "Color32" && i + 1 < len {
            if tokens[i + 1].text == "::" {
                out.push(Offence {
                    line,
                    kind: "colour",
                    text: "Color32::".to_owned(),
                });
            } else if tokens[i + 1].text == "as" {
                out.push(Offence {
                    line,
                    kind: "colour",
                    text: "Color32 as".to_owned(),
                });
            }
        }
        if t == "Rgba" && i + 1 < len {
            let next = tokens[i + 1].text.as_str();
            if next == "::" || next == "(" {
                out.push(Offence {
                    line,
                    kind: "colour",
                    text: format!("Rgba{next}"),
                });
            }
        }
        if matches!(t, "Hsva" | "hex_color" | "gamma_multiply" | "linear_multiply") {
            out.push(Offence {
                line,
                kind: "colour",
                text: t.to_owned(),
            });
        }
        // Corners.
        if t == "Rounding" {
            if i + 2 < len && tokens[i + 1].text == "::" {
                match tokens[i + 2].text.as_str() {
                    "ZERO" => out.push(Offence {
                        line,
                        kind: "corner",
                        text: "Rounding::ZERO".to_owned(),
                    }),
                    "default" if i + 3 < len && tokens[i + 3].text == "(" => out.push(Offence {
                        line,
                        kind: "corner",
                        text: "Rounding::default()".to_owned(),
                    }),
                    "from" if i + 3 < len && tokens[i + 3].text == "(" => out.push(Offence {
                        line,
                        kind: "corner",
                        text: "Rounding::from(".to_owned(),
                    }),
                    "same" if i + 3 < len && tokens[i + 3].text == "(" => {
                        if let Some(close) = matching_paren(tokens, i + 3) {
                            let inner = &tokens[i + 4..close];
                            if !contains_radius(inner) {
                                out.push(Offence {
                                    line,
                                    kind: "corner",
                                    text: format!("Rounding::same({})", join_tokens(inner)),
                                });
                            }
                        }
                    }
                    _ => {}
                }
            } else if i + 1 < len && tokens[i + 1].text == "{" {
                let after_arrow = i > 0 && tokens[i - 1].text == "->";
                if !after_arrow {
                    out.push(Offence {
                        line,
                        kind: "corner",
                        text: "Rounding {".to_owned(),
                    });
                }
            }
        }
        // RectShape constructors: the second argument is the rounding.
        if t == "RectShape"
            && i + 3 < len
            && tokens[i + 1].text == "::"
            && matches!(tokens[i + 2].text.as_str(), "filled" | "stroke" | "new")
            && tokens[i + 3].text == "("
        {
            if let Some(close) = matching_paren(tokens, i + 3) {
                let inner = &tokens[i + 4..close];
                let args = split_args(inner);
                if args.len() >= 2 && !contains_radius(args[1]) {
                    out.push(Offence {
                        line,
                        kind: "corner",
                        text: format!("RectShape::{}", tokens[i + 2].text),
                    });
                }
            }
        }
        // A rounding field or assignment carrying a raw number instead of a name.
        if matches!(t, "rounding" | "window_rounding" | "menu_rounding") {
            let field = i + 1 < len && tokens[i + 1].text == ":";
            let assign = i + 1 < len
                && tokens[i + 1].text == "="
                && (t != "rounding" || (i >= 1 && tokens[i - 1].text == "."));
            if field || assign {
                let start = i + 2;
                let mut j = start;
                let mut depth = 0i32;
                while j < len {
                    let s = tokens[j].text.as_str();
                    match s {
                        "(" | "[" | "{" => {
                            depth += 1;
                            j += 1;
                        }
                        ")" | "]" | "}" => {
                            if depth == 0 {
                                break;
                            }
                            depth -= 1;
                            j += 1;
                        }
                        "," | ";" if depth == 0 => break,
                        _ => j += 1,
                    }
                }
                let expr = &tokens[start..j];
                let has_number = expr.iter().any(|tok| {
                    tok.text
                        .chars()
                        .next()
                        .is_some_and(|ch| ch.is_ascii_digit())
                });
                if has_number && !contains_radius(expr) {
                    out.push(Offence {
                        line,
                        kind: "corner",
                        text: format!(
                            "{t}{} {}",
                            if field { ":" } else { " =" },
                            join_tokens(expr)
                        ),
                    });
                }
            }
        }
        // Text sizes.
        if t == "FontId" && i + 3 < len && tokens[i + 1].text == "::" {
            let ctor = tokens[i + 2].text.as_str();
            if matches!(ctor, "new" | "proportional" | "monospace") && tokens[i + 3].text == "(" {
                if let Some(close) = matching_paren(tokens, i + 3) {
                    let inner = &tokens[i + 4..close];
                    let args = split_args(inner);
                    if let Some(size_arg) = args.first() {
                        if !contains_font(size_arg) {
                            out.push(Offence {
                                line,
                                kind: "text size",
                                text: format!("FontId::{ctor}({})", join_tokens(inner)),
                            });
                        }
                    }
                }
            }
        }
        if t == "TextStyle" && i + 1 < len && tokens[i + 1].text == "::" {
            out.push(Offence {
                line,
                kind: "text size",
                text: "TextStyle::".to_owned(),
            });
        }
        // egui controls.
        if i + 1 < len && tokens[i + 1].text == "::" && CONTROL_TYPES.contains(&t) {
            out.push(Offence {
                line,
                kind: "egui control",
                text: format!("{t}::"),
            });
        }
        if t == "egui"
            && i + 3 < len
            && tokens[i + 1].text == "::"
            && tokens[i + 2].text == "Window"
            && tokens[i + 3].text == "::"
        {
            out.push(Offence {
                line,
                kind: "egui control",
                text: "egui::Window::".to_owned(),
            });
        }
        if t == "." && i + 2 < len && tokens[i + 2].text == "(" {
            let method = tokens[i + 1].text.as_str();
            let open = i + 2;
            let interesting = matches!(
                method,
                "rounding" | "rect_filled" | "rect_stroke" | "rect" | "size" | "small" | "heading"
            ) || CONTROL_METHODS.contains(&method);
            if interesting {
                if let Some(close) = matching_paren(tokens, open) {
                    let inner = &tokens[open + 1..close];
                    match method {
                        "rounding" => {
                            if !contains_radius(inner) {
                                out.push(Offence {
                                    line,
                                    kind: "corner",
                                    text: format!(".rounding({})", join_tokens(inner)),
                                });
                            }
                        }
                        "rect_filled" | "rect_stroke" | "rect" => {
                            let args = split_args(inner);
                            let checked = if method == "rect" {
                                args.len() >= 4
                            } else {
                                args.len() >= 2
                            };
                            if checked && !contains_radius(args[1]) {
                                out.push(Offence {
                                    line,
                                    kind: "corner",
                                    text: format!(".{method}({})", join_tokens(inner)),
                                });
                            }
                        }
                        "size" => {
                            let spinner_name = is_spinner_new_chain(tokens, i)
                                && inner.iter().any(|tok| tok.text == "SPINNER");
                            if !inner.is_empty() && !contains_font(inner) && !spinner_name {
                                out.push(Offence {
                                    line,
                                    kind: "text size",
                                    text: format!(".size({})", join_tokens(inner)),
                                });
                            }
                        }
                        "small" => {
                            if inner.is_empty() {
                                out.push(Offence {
                                    line,
                                    kind: "text size",
                                    text: ".small()".to_owned(),
                                });
                            }
                        }
                        "heading" => {
                            out.push(Offence {
                                line,
                                kind: "text size",
                                text: format!(".heading({})", join_tokens(inner)),
                            });
                        }
                        _ => {
                            out.push(Offence {
                                line,
                                kind: "egui control",
                                text: format!(".{method}("),
                            });
                        }
                    }
                }
            }
        }
    }
    out
}

/// Checks one file: `path` is project-relative with `/` separators. `src/theme.rs` is where
/// values get their name, so only egui control offences count there. `// style-ok: <reason>`
/// marks are accepted only under `src/widgets/`.
fn scan_file(path: &str, src: &str) -> Vec<Offence> {
    let mut offences = find_offences(&strip_cfg_test(tokenize(src)));
    if path == "src/theme.rs" {
        offences.retain(|o| o.kind == "egui control");
    }
    let in_widgets = path.starts_with("src/widgets/");
    let mut excused: Vec<usize> = Vec::new();
    let mut mark_offences = Vec::new();
    for mark in find_style_marks(src) {
        if !in_widgets {
            mark_offences.push(Offence {
                line: mark.line,
                kind: "style mark",
                text: "mark outside src/widgets/".to_owned(),
            });
            continue;
        }
        if mark.reason.split_whitespace().count() < 3 {
            mark_offences.push(Offence {
                line: mark.line,
                kind: "style mark",
                text: format!("reason shorter than 3 words: {}", mark.reason),
            });
            continue;
        }
        if !offences.iter().any(|o| o.line == mark.target) {
            mark_offences.push(Offence {
                line: mark.line,
                kind: "style mark",
                text: "mark excuses nothing".to_owned(),
            });
            continue;
        }
        excused.push(mark.target);
    }
    offences.retain(|o| !excused.contains(&o.line));
    offences.extend(mark_offences);
    offences.sort_by_key(|o| o.line);
    offences
}

pub(super) fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("read_dir {}: {e}", dir.display()))
        .map(|entry| entry.expect("source dir entry").path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

/// Names of the modules `src/widgets.rs` declares as `#[cfg(test)] mod x;` (test code).
fn cfg_test_widget_mod_names(widgets_src: &str) -> Vec<String> {
    let tokens = tokenize(widgets_src);
    let mut names = Vec::new();
    let mut i = 0usize;
    while i < tokens.len() {
        if is_cfg_test_at(&tokens, i) {
            let end = cfg_test_item_end(&tokens, i);
            if end == i + 10
                && tokens[i + 7].text == "mod"
                && tokens[i + 9].text == ";"
            {
                names.push(tokens[i + 8].text.clone());
            }
            i = end;
        } else {
            i += 1;
        }
    }
    names
}

pub(super) fn widget_test_mods(root: &Path) -> Vec<String> {
    let path = root.join("src/widgets.rs");
    let src = fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    cfg_test_widget_mod_names(&src)
}

/// Test code only: `src/ui/tests/` and the modules `src/widgets.rs` declares under
/// `#[cfg(test)]`.
pub(super) fn is_skipped(rel: &str, widget_test_mods: &[String]) -> bool {
    if rel.starts_with("src/ui/tests/") {
        return true;
    }
    if let Some(rest) = rel.strip_prefix("src/widgets/") {
        if let Some(name) = rest.strip_suffix(".rs") {
            return widget_test_mods.iter().any(|m| m == name);
        }
    }
    false
}

#[test]
fn test_no_hand_written_style_anywhere_in_src() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    collect_rs_files(&root.join("src"), &mut files);
    let test_mods = widget_test_mods(root);

    let mut scanned: Vec<String> = Vec::new();
    let mut report: Vec<String> = Vec::new();

    for path in files {
        let rel = path
            .strip_prefix(root)
            .expect("source file under the project root")
            .to_string_lossy()
            .replace('\\', "/");
        if is_skipped(&rel, &test_mods) {
            continue;
        }
        let source =
            fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        scanned.push(rel.clone());
        for offence in scan_file(&rel, &source) {
            report.push(format!(
                "{rel}:{}: {} `{}`",
                offence.line, offence.kind, offence.text
            ));
        }
    }

    for known in KNOWN_FILES {
        assert!(
            scanned.iter().any(|rel| rel == known),
            "expected to read {known}, scanned {scanned:?}"
        );
    }
    assert!(
        report.is_empty(),
        "style written by hand ({} offences):\n{}\nStyle values belong in src/theme.rs or src/widgets.",
        report.len(),
        report.join("\n")
    );
}

fn assert_bad(src: &str, kind: &'static str) {
    let hits = scan_file("src/ui/new_view.rs", src);
    assert!(
        hits.iter().any(|hit| hit.kind == kind),
        "expected a {kind} offence for {src:?}, got {hits:?}"
    );
}

fn assert_good(src: &str) {
    let hits = scan_file("src/ui/new_view.rs", src);
    assert!(hits.is_empty(), "expected no offence for {src:?}, got {hits:?}");
}

#[test]
fn test_style_scanner_colours() {
    for bad in [
        "let c = Color32::WHITE;",
        "let c = Rgba::new(1.0, 1.0, 1.0, 1.0);",
        "let c = Rgba(1.0, 1.0, 1.0, 1.0);",
        "let c = Hsva::new(0.0, 0.0, 0.0, 1.0);",
        "let c = hex_color!(\"#fff\");",
        "let c = tint.gamma_multiply(0.5);",
        "let c = tint.linear_multiply(0.5);",
        "let x = Color32 as u32;",
    ] {
        assert_bad(bad, "colour");
    }
    for good in [
        "let c: Color32 = theme::TEXT_PRIMARY;",
        "let img = ColorImage::new([1, 1], [0, 0, 0, 0]);",
        "let tint = theme::IMAGE_TINT;",
        "let c = Rgba;",
    ] {
        assert_good(good);
    }
}

#[test]
fn test_style_scanner_corners() {
    for bad in [
        "let r = Rounding::ZERO;",
        "let r = Rounding { nw: 1.0, ne: 1.0, sw: 1.0, se: 1.0 };",
        "let r = Rounding::same(8.0);",
        "frame.rounding(4.0);",
        "ui.painter().rect_filled(rect, 8.0, color);",
        "ui.painter().rect_filled(rect, Rounding::ZERO, color);",
        "ui.painter().rect_stroke(rect, 8.0, stroke);",
        "ui.painter().rect(rect, 8.0, stroke, color);",
    ] {
        assert_bad(bad, "corner");
    }
    for good in [
        "let r = Rounding::same(RADIUS_BTN);",
        "let r = Rounding::same(SQUARE);",
        "fn corner() -> Rounding { Rounding::same(SQUARE) }",
        "ui.painter().rect_filled(rect, Rounding::same(RADIUS_BTN), color);",
        "ui.painter().rect_filled(rect, theme::SQUARE, color);",
        "ui.painter().rect_stroke(rect, SQUARE, stroke);",
        "ui.painter().rect(rect, SQUARE, stroke, color);",
        "ui.painter().rect(rect, 8.0, color);",
        "frame.rounding(RADIUS_CARD);",
        "let r = Rounding;",
    ] {
        assert_good(good);
    }
}

#[test]
fn test_style_scanner_text_sizes() {
    for bad in [
        "ui.label(RichText::new(\"x\").size(16.0));",
        "let f = FontId::new(16.0, family);",
        "let f = FontId::proportional(16.0);",
        "let f = FontId::monospace(16.0);",
        "ui.label(RichText::new(\"x\").small());",
        "ui.label(RichText::new(\"x\").heading(\"Title\"));",
        "let s = TextStyle::Body;",
    ] {
        assert_bad(bad, "text size");
    }
    for good in [
        "ui.label(RichText::new(\"x\").size(FONT_BODY));",
        "let s = name.size();",
        "let f = FontId::new(FONT_BODY, family);",
        "let f = FontId::proportional(FONT_SECTION);",
        "let f = FontId::monospace(FONT_META);",
        "let f: FontId = FONT_ID;",
    ] {
        assert_good(good);
    }
}

#[test]
fn test_style_scanner_egui_controls() {
    for bad in [
        "ui.button(\"x\");",
        "ui.small_button(\"x\");",
        "ui.checkbox(&mut v, \"x\");",
        "ui.radio(&mut v, \"x\");",
        "ui.radio_value(&mut v, 1, \"x\");",
        "ui.selectable_label(sel, \"x\");",
        "ui.selectable_value(&mut v, 1, \"x\");",
        "ui.toggle_value(&mut v, \"x\");",
        "ui.text_edit_singleline(&mut s);",
        "ui.text_edit_multiline(&mut s);",
        "ui.menu_button(\"x\", |ui| {});",
        "ui.separator();",
        "ui.spinner();",
        "ui.hyperlink(\"x\");",
        "ui.hyperlink_to(\"x\", \"y\");",
        "ui.link(\"x\");",
        "ui.collapsing(\"x\", |ui| {});",
        "let b = egui::Button::new(\"x\");",
        "let b = Checkbox::new(&mut v, \"x\");",
        "let c = ComboBox::from_label(\"x\");",
        "let s = Slider::new(&mut v, 0.0..=1.0);",
        "let d = DragValue::new(&mut v);",
        "let e = TextEdit::singleline(&mut s);",
        "let s = Spinner::new();",
        "let p = ProgressBar::new(0.5);",
        "let s = Separator::default();",
        "let l = SelectableLabel::new(sel, \"x\");",
        "let r = RadioButton::new(sel, \"x\");",
        "let i = ImageButton::new(id);",
        "let h = Hyperlink::from_label_and_url(\"x\", \"y\");",
        "let l = Link::new(\"x\");",
        "let c = CollapsingHeader::new(\"x\");",
        "egui::Window::new(\"x\").show(ctx, |ui| {});",
    ] {
        assert_bad(bad, "egui control");
    }
    for good in [
        "let p = egui::PointerButton::Primary;",
        "let x = PointerButton::Primary;",
        "let f = egui::FontId::proportional(FONT_BODY);",
        "ui.label(\"x\");",
        "let w = MyButton::new();",
        "Window::new(\"x\");",
    ] {
        assert_good(good);
    }
}

#[test]
fn test_style_scanner_skips_comments_strings_and_lifetimes() {
    let sample = r####"
// Color32::WHITE .button("x") Rounding::ZERO
/* TextStyle::Body /* nested hex_color!("#fff") */ .size(16.0) */
let a = "Color32::WHITE .button(\"x\")";
let b = r#"Color32::WHITE FontId::proportional(16.0) .heading("x")"#;
let c = br##"Color32::WHITE hex_color!("#fff")"##;
let d = '"';
let e = 'x';
let f: &'static str = "ok";
"####;
    let hits = scan_file("src/ui/new_view.rs", sample);
    assert!(hits.is_empty(), "expected no offence, got {hits:?}");

    let sample = "let a = 1;\nlet quote = '\"';\nlet bad = Color32::WHITE;\n";
    let hits = scan_file("src/ui/new_view.rs", sample);
    assert_eq!(hits.len(), 1, "got {hits:?}");
    assert_eq!(hits[0].line, 3);
}

#[test]
fn test_style_scanner_skips_cfg_test_items_only() {
    let sample = concat!(
        "#[cfg(test)]\n",
        "fn helper() {\n",
        "    let c = Color32::WHITE;\n",
        "    if true { let b = ui.button(\"x\"); }\n",
        "}\n",
        "let after_fn = Color32::WHITE;\n",
        "#[cfg(test)]\n",
        "mod probe;\n",
        "let after_mod = ui.button(\"x\");\n",
    );
    let hits = scan_file("src/ui/new_view.rs", sample);
    assert_eq!(hits.len(), 2, "got {hits:?}");
    assert_eq!(hits[0].line, 6);
    assert_eq!(hits[1].line, 9);
}

#[test]
fn test_style_scanner_matches_tokens_across_lines() {
    let sample = concat!(
        "ui\n",
        "    .button(\"x\");\n",
        "egui::Button\n",
        "    ::new(\"y\");\n",
        "let x = PointerButton::Primary;\n",
        "let y = Button::new(\"z\");\n",
    );
    let hits = scan_file("src/ui/new_view.rs", sample);
    assert_eq!(hits.len(), 3, "got {hits:?}");
    assert_eq!(
        (hits[0].line, hits[0].kind, hits[0].text.as_str()),
        (2, "egui control", ".button(")
    );
    assert_eq!(
        (hits[1].line, hits[1].kind, hits[1].text.as_str()),
        (3, "egui control", "Button::")
    );
    assert_eq!(
        (hits[2].line, hits[2].kind, hits[2].text.as_str()),
        (6, "egui control", "Button::")
    );
}

#[test]
fn test_style_scanner_new_corner_patterns() {
    for bad in [
        "let s = RectShape::filled(rect, 8.0, fill);",
        "let s = RectShape::stroke(rect, rounding, 1.0, color);",
        "let s = RectShape::new(rect, 4.0, fill, stroke);",
        "let r = Rounding::default();",
        "let r = Rounding::from(8.0);",
        "let s = Shape { rounding: 8.0 };",
        "w.rounding = 8.0;",
        "w.rounding = Rounding::same(8.0);",
        "visuals.window_rounding = 4.0;",
        "let v = Visuals { menu_rounding: 2.0 };",
    ] {
        assert_bad(bad, "corner");
    }
    for good in [
        "let s = RectShape::filled(rect, SQUARE, fill);",
        "let s = RectShape::filled(rect, Rounding::same(RADIUS_CARD), fill);",
        "let s = RectShape::new(rect, Rounding::same(RADIUS_BTN), fill, stroke);",
        "fn f(rounding: f32) {}",
        "let s = Shape { rounding: Rounding::same(RADIUS_BTN) };",
        "w.rounding = rounding;",
        "w.rounding = Rounding::same(RADIUS_BTN);",
        "visuals.window_rounding = Rounding::same(RADIUS_WINDOW);",
        "visuals.menu_rounding = Rounding::same(RADIUS_BTN);",
    ] {
        assert_good(good);
    }
}

#[test]
fn test_style_scanner_theme_reports_only_egui_controls() {
    let src = concat!(
        "let c = Color32::WHITE;\n",
        "let r = Rounding::same(8.0);\n",
        "ui.button(\"x\");\n",
    );
    let theme = scan_file("src/theme.rs", src);
    assert_eq!(theme.len(), 1, "got {theme:?}");
    assert_eq!(theme[0].kind, "egui control");
    let ui = scan_file("src/ui/new_view.rs", src);
    assert_eq!(ui.len(), 3, "got {ui:?}");
    for kind in ["colour", "corner", "egui control"] {
        assert!(ui.iter().any(|hit| hit.kind == kind), "got {ui:?}");
    }
}

#[test]
fn test_style_scanner_one_file_reports_all_kinds_for_both_paths() {
    let src = concat!(
        "let c = Color32::WHITE;\n",
        "let r = Rounding::same(8.0);\n",
        "ui.button(\"x\");\n",
    );
    for path in ["src/ui/new_view.rs", "src/widgets/new.rs"] {
        let hits = scan_file(path, src);
        for kind in ["colour", "corner", "egui control"] {
            assert!(
                hits.iter().any(|hit| hit.kind == kind),
                "{path}: expected a {kind} offence, got {hits:?}"
            );
        }
    }
}

#[test]
fn test_style_scanner_style_ok_marks() {
    let widgets = "src/widgets/new.rs";
    for good in [
        "let c = Color32::WHITE; // style-ok: widget needs a literal colour\n",
        "// style-ok: corner radius taken from the caller\nlet r = Rounding::same(8.0);\n",
        "let c = Color32::WHITE; // style-ok: one two three\n",
        concat!(
            "let c = Color32::WHITE; ui.button(\"x\"); ",
            "// style-ok: colour and button restyle both needed\n",
        ),
    ] {
        let hits = scan_file(widgets, good);
        assert!(hits.is_empty(), "expected no offence for {good:?}, got {hits:?}");
    }

    let outside = "let c = Color32::WHITE; // style-ok: this mark is not allowed here\n";
    let hits = scan_file("src/ui/new_view.rs", outside);
    assert!(
        hits.iter().any(|hit| hit.kind == "style mark"),
        "mark outside src/widgets/ must be an offence, got {hits:?}"
    );
    assert!(
        hits.iter().any(|hit| hit.kind == "colour"),
        "mark outside src/widgets/ must not excuse the colour, got {hits:?}"
    );

    let short = "let c = Color32::WHITE; // style-ok: too short\n";
    let hits = scan_file(widgets, short);
    assert!(
        hits.iter().any(|hit| hit.kind == "style mark"),
        "short reason must be an offence, got {hits:?}"
    );
    assert!(
        hits.iter().any(|hit| hit.kind == "colour"),
        "short reason must not excuse the colour, got {hits:?}"
    );

    let useless = "// style-ok: excuses nothing at all here\nlet a = 1;\n";
    let hits = scan_file(widgets, useless);
    assert!(
        hits.iter().any(|hit| hit.kind == "style mark"),
        "mark that excuses nothing must be an offence, got {hits:?}"
    );

    let in_string = concat!(
        "let s = \"// style-ok: not a real comment at all\";\n",
        "let c = Color32::WHITE;\n",
    );
    let hits = scan_file(widgets, in_string);
    assert_eq!(hits.len(), 1, "got {hits:?}");
    assert_eq!(hits[0].kind, "colour");
    assert_eq!(hits[0].line, 2);

    let in_block = concat!(
        "/* // style-ok: inside block comment text */\n",
        "let c = Color32::WHITE;\n",
    );
    let hits = scan_file(widgets, in_block);
    assert_eq!(hits.len(), 1, "got {hits:?}");
    assert_eq!(hits[0].kind, "colour");
}

#[test]
fn test_style_scanner_spinner_size_allows_spinner_name() {
    let hits = scan_file(
        "src/widgets/new.rs",
        "egui::Spinner::new().size(SPINNER);",
    );
    assert!(
        !hits.iter().any(|hit| hit.kind == "text size"),
        "SPINNER on a Spinner chain must be allowed, got {hits:?}"
    );
    assert!(
        hits.iter().any(|hit| hit.kind == "egui control"),
        "Spinner itself is still an egui control, got {hits:?}"
    );
    for bad in [
        "egui::Spinner::new().size(16.0);",
        "Spinner::new().size(SPINNER);",
        "ui.label(RichText::new(\"x\").size(SPINNER));",
    ] {
        assert_bad(bad, "text size");
    }
}

#[test]
fn test_style_check_skips_only_test_code() {
    let widgets_src = concat!(
        "mod shown;\n",
        "#[cfg(test)]\n",
        "mod probe;\n",
        "#[cfg(test)]\n",
        "mod tests;\n",
    );
    let mods = cfg_test_widget_mod_names(widgets_src);
    assert_eq!(mods, vec!["probe".to_string(), "tests".to_string()]);
    assert!(is_skipped("src/ui/tests/foo.rs", &mods));
    assert!(is_skipped("src/widgets/probe.rs", &mods));
    assert!(is_skipped("src/widgets/tests.rs", &mods));
    assert!(!is_skipped("src/widgets/shown.rs", &mods));
    assert!(!is_skipped("src/widgets.rs", &mods));
    assert!(!is_skipped("src/theme.rs", &mods));
}
