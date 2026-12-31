use std::fs;
use std::path::{Path, PathBuf};

/// Files still holding style written by hand, not yet cleaned. Each one must still have
/// offences: the test fails when an entry has none left, so it gets removed from this list.
const EXCEPTIONS: [&str; 2] = ["src/ui.rs", "src/start_screen.rs"];

const KNOWN_FILES: [&str; 9] = [
    "src/home_view.rs",
    "src/title_logo.rs",
    "src/ui/screens.rs",
    "src/ui/settings_view.rs",
    "src/ui/detail_view.rs",
    "src/ui/versions_view.rs",
    "src/ui/catalog_view.rs",
    "src/ui/login_view.rs",
    "src/ui/profiles_view.rs",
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
struct Token {
    text: String,
    line: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Offence {
    line: usize,
    kind: &'static str,
    text: String,
}

/// Splits the source into tokens, dropping comments and the contents of string and char
/// literals, and keeping each token's 1-based source line.
fn tokenize(src: &str) -> Vec<Token> {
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

/// Drops every item marked `#[cfg(test)]`, up to its matching closing brace or to `;`
/// for a declaration such as `#[cfg(test)] mod x;`.
fn strip_cfg_test(tokens: Vec<Token>) -> Vec<Token> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < tokens.len() {
        let is_cfg_test = i + 6 < tokens.len()
            && tokens[i].text == "#"
            && tokens[i + 1].text == "["
            && tokens[i + 2].text == "cfg"
            && tokens[i + 3].text == "("
            && tokens[i + 4].text == "test"
            && tokens[i + 5].text == ")"
            && tokens[i + 6].text == "]";
        if !is_cfg_test {
            out.push(tokens[i].clone());
            i += 1;
            continue;
        }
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
        i = j;
    }
    out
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
                            if !inner.is_empty() && !contains_font(inner) {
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

fn scan(src: &str) -> Vec<Offence> {
    find_offences(&strip_cfg_test(tokenize(src)))
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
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

fn is_skipped(rel: &str) -> bool {
    rel == "src/theme.rs"
        || rel == "src/widgets.rs"
        || rel.starts_with("src/widgets/")
        || rel.starts_with("src/ui/tests/")
}

#[test]
fn test_no_hand_written_style_outside_theme_and_widgets() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    collect_rs_files(&root.join("src"), &mut files);

    let mut scanned: Vec<String> = Vec::new();
    let mut seen_exceptions: Vec<&'static str> = Vec::new();
    let mut report: Vec<String> = Vec::new();

    for path in files {
        let rel = path
            .strip_prefix(root)
            .expect("source file under the project root")
            .to_string_lossy()
            .replace('\\', "/");
        if is_skipped(&rel) {
            continue;
        }
        let source =
            fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        let offences = scan(&source);
        if let Some(exception) = EXCEPTIONS.iter().copied().find(|e| *e == rel) {
            assert!(
                !offences.is_empty(),
                "{rel} is declared in EXCEPTIONS but has no style offences left — remove it from the list"
            );
            seen_exceptions.push(exception);
            continue;
        }
        scanned.push(rel.clone());
        for offence in offences {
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
    for exception in EXCEPTIONS {
        assert!(
            seen_exceptions.contains(&exception),
            "declared exception {exception} was not found under src/"
        );
    }
    assert!(
        report.is_empty(),
        "style written by hand ({} offences):\n{}\nStyle belongs in src/theme.rs or src/widgets.",
        report.len(),
        report.join("\n")
    );
}

fn assert_bad(src: &str, kind: &'static str) {
    let hits = scan(src);
    assert!(
        hits.iter().any(|hit| hit.kind == kind),
        "expected a {kind} offence for {src:?}, got {hits:?}"
    );
}

fn assert_good(src: &str) {
    let hits = scan(src);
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
    let hits = scan(sample);
    assert!(hits.is_empty(), "expected no offence, got {hits:?}");

    let sample = "let a = 1;\nlet quote = '\"';\nlet bad = Color32::WHITE;\n";
    let hits = scan(sample);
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
    let hits = scan(sample);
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
    let hits = scan(sample);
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
