//! Escaping that depends on where a value is in an HTML document.
//!
//! [`HtmlState`] reads the output while it is written, with the states of the [HTML tokenizer] that
//! matter here, and with small lexers for JavaScript and CSS. So it always knows what comes next: text,
//! a quoted attribute, a string in a script and so on. [`HtmlState::escape`] picks the escaping for that
//! position. If no escaping can make the value safe there, a harmless placeholder replaces it.
//!
//! [HTML tokenizer]: https://html.spec.whatwg.org/multipage/parsing.html#tokenization

use serde_json::Value as Json;

use crate::json::value::JsonRender;
use crate::support::str::escape_html;

const BLOCKED: &str = "handlebars-blocked";
const BLOCKED_URL: &str = "about:invalid#handlebars-blocked";

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum State {
    #[default]
    Text,
    /// After `<`
    TagOpen,
    /// After `</`
    EndTagOpen,
    TagName,
    /// Also after an attribute, and after a `/` in a tag
    BeforeAttrName,
    AttrName,
    AfterAttrName,
    BeforeAttrValue,
    /// The quote is `None` in an unquoted value
    AttrValue(Option<char>),
    /// After `<!`
    MarkupDeclaration,
    Comment,
    /// `<!DOCTYPE`, `<?` and everything else that ends at the next `>`
    BogusComment,
    /// The content of an element that ends only at its end tag, such as `<script>`
    RawText,
}

/// How the content of an element without child elements is escaped
#[derive(Clone, Debug)]
enum RawText {
    Js(JsLexer),
    Css(CssLexer),
    /// A script with a type such as `text/template`, whose content becomes HTML later
    Html(Box<HtmlState>),
    Other,
}

/// The position in an HTML document
#[derive(Clone, Debug, Default)]
pub struct HtmlState {
    state: State,
    /// The name of the last tag, in lower case
    tag: String,
    is_end_tag: bool,
    /// The name of the last attribute, in lower case
    attr: String,
    /// The value of the last attribute as far as it is written, with character references
    value: String,
    /// The `type` attribute of the last tag, if it has one
    script_type: Option<String>,
    /// Whether the last tag has `http-equiv="refresh"`
    is_refresh: bool,
    raw_text: Option<RawText>,
    /// The last ASCII characters in lower case. They decide where a comment or raw text ends.
    tail: String,
    /// `<!--` in a script, and `<script` after it. `</script>` does not end the script then.
    is_script_escaped: bool,
    is_script_double_escaped: bool,
}

impl HtmlState {
    pub(crate) fn advance(&mut self, output: &str) {
        for c in output.chars() {
            self.step(c);
        }
    }

    fn step(&mut self, c: char) {
        use State::*;

        match self.state {
            Text => {
                if c == '<' {
                    self.state = TagOpen;
                }
            }
            TagOpen | EndTagOpen if c.is_ascii_alphabetic() => {
                self.is_end_tag = self.state == EndTagOpen;
                self.tag = c.to_ascii_lowercase().to_string();
                self.script_type = None;
                self.is_refresh = false;
                self.state = TagName;
            }
            TagOpen => match c {
                '!' => {
                    self.tail.clear();
                    self.state = MarkupDeclaration;
                }
                '/' => self.state = EndTagOpen,
                '?' => self.state = BogusComment,
                _ => {
                    self.state = Text;
                    self.step(c);
                }
            },
            EndTagOpen => self.state = if c == '>' { Text } else { BogusComment },
            TagName => match c {
                '>' => self.finish_tag(),
                '/' => self.state = BeforeAttrName,
                _ if is_html_space(c) => self.state = BeforeAttrName,
                _ => self.tag.push(c.to_ascii_lowercase()),
            },
            BeforeAttrName | AfterAttrName => match c {
                '>' => self.finish_tag(),
                '/' => self.state = BeforeAttrName,
                '=' if self.state == AfterAttrName => self.start_attr_value(),
                _ if is_html_space(c) => {}
                _ => {
                    self.attr = c.to_ascii_lowercase().to_string();
                    self.state = AttrName;
                }
            },
            AttrName => match c {
                '>' => self.finish_tag(),
                '/' => self.state = BeforeAttrName,
                '=' => self.start_attr_value(),
                _ if is_html_space(c) => self.state = AfterAttrName,
                _ => self.attr.push(c.to_ascii_lowercase()),
            },
            BeforeAttrValue => match c {
                '"' | '\'' => self.state = AttrValue(Some(c)),
                '>' => self.finish_tag(),
                _ if is_html_space(c) => {}
                _ => {
                    self.value.push(c);
                    self.state = AttrValue(None);
                }
            },
            AttrValue(quote) => {
                if quote == Some(c) || quote.is_none() && (is_html_space(c) || c == '>') {
                    if self.attr == "type" && self.script_type.is_none() {
                        self.script_type = Some(decode_references(&self.value));
                    } else if self.attr == "http-equiv" {
                        self.is_refresh |=
                            decode_references(&self.value).eq_ignore_ascii_case("refresh");
                    }
                    self.state = BeforeAttrName;
                    if quote.is_none() && c == '>' {
                        self.finish_tag();
                    }
                } else {
                    self.value.push(c);
                }
            }
            MarkupDeclaration => match c {
                '-' if self.tail == "-" => {
                    self.tail = "<!".to_owned();
                    self.state = Comment;
                }
                '-' if self.tail.is_empty() => self.tail.push(c),
                '>' => self.state = Text,
                _ => self.state = BogusComment,
            },
            Comment => {
                self.push_tail(c);
                // `<!-->` and `<!--->` are comments too
                if self.tail.ends_with("-->")
                    || self.tail.ends_with("--!>")
                    || self.tail == "<!>"
                    || self.tail == "<!->"
                {
                    self.state = Text;
                }
            }
            BogusComment => {
                if c == '>' {
                    self.state = Text;
                }
            }
            RawText => self.step_raw_text(c),
        }
    }

    fn start_attr_value(&mut self) {
        self.value.clear();
        self.state = State::BeforeAttrValue;
    }

    fn finish_tag(&mut self) {
        self.state = State::Text;
        if self.is_end_tag {
            return;
        }
        self.raw_text = Some(match self.tag.as_str() {
            "script" => match &self.script_type {
                Some(script_type) if is_template_type(script_type) => RawText::Html(Box::default()),
                _ => RawText::Js(JsLexer::default()),
            },
            "style" => RawText::Css(CssLexer::default()),
            "title" | "textarea" | "iframe" | "noembed" | "noframes" | "xmp" | "plaintext" => {
                RawText::Other
            }
            _ => return,
        });
        self.tail.clear();
        self.is_script_escaped = false;
        self.is_script_double_escaped = false;
        self.state = State::RawText;
    }

    fn step_raw_text(&mut self, c: char) {
        if c == '>' || c == '/' || is_html_space(c) {
            let is_script = self.tag == "script";
            if self
                .tail
                .strip_suffix(self.tag.as_str())
                .is_some_and(|tail| tail.ends_with("</"))
            {
                if self.is_script_double_escaped {
                    self.is_script_double_escaped = false;
                } else {
                    self.is_end_tag = true;
                    self.raw_text = None;
                    self.state = State::TagName;
                    self.step(c);
                    return;
                }
            } else if is_script && self.is_script_escaped && self.tail.ends_with("<script") {
                self.is_script_double_escaped = true;
            }
        }
        self.push_tail(c);
        if self.tail.ends_with("<!--") {
            self.is_script_escaped = true;
        }
        if self.tail.ends_with("-->") {
            self.is_script_escaped = false;
            self.is_script_double_escaped = false;
        }
        match &mut self.raw_text {
            Some(RawText::Js(lexer)) => lexer.step(c),
            Some(RawText::Css(lexer)) => lexer.step(c),
            Some(RawText::Html(html)) => html.step(c),
            _ => {}
        }
    }

    fn push_tail(&mut self, c: char) {
        // The longest text that is searched for is `</plaintext`
        if self.tail.len() == 11 {
            self.tail.remove(0);
        }
        self.tail.push(if c.is_ascii() {
            c.to_ascii_lowercase()
        } else {
            '?'
        });
    }

    /// Whether text that is escaped for the content of an element is safe here, too
    pub(crate) fn accepts_escaped_html(&self) -> bool {
        match self.state {
            State::Text => true,
            State::AttrValue(Some(_)) => attr_kind(&self.tag, &self.attr) == AttrKind::Plain,
            State::RawText => matches!(self.raw_text, Some(RawText::Other)),
            _ => false,
        }
    }

    pub(crate) fn escape(&self, value: &Json) -> String {
        match self.state {
            State::Text | State::MarkupDeclaration | State::BogusComment => {
                escape_html(&value.render())
            }
            State::Comment => escape_html(&value.render()).replace('-', "&#45;"),
            State::TagOpen | State::EndTagOpen => tag_name("", value.render()),
            State::TagName => tag_name(&self.tag, value.render()),
            State::BeforeAttrName | State::AttrName | State::AfterAttrName => {
                let name = value.render();
                if name
                    .chars()
                    .all(|c| is_name_char(c) || c == '.' || c == ':')
                {
                    name
                } else {
                    BLOCKED.to_owned()
                }
            }
            State::BeforeAttrValue | State::AttrValue(None) => {
                let value = escape_unquoted(&self.escape_attr_value(value));
                let value = close_reference(&self.value, value);
                if value.is_empty() && self.state == State::BeforeAttrValue {
                    // Otherwise the next attribute becomes the value
                    "\"\"".to_owned()
                } else {
                    value
                }
            }
            State::AttrValue(Some(_)) => {
                close_reference(&self.value, escape_html(&self.escape_attr_value(value)))
            }
            State::RawText => match &self.raw_text {
                Some(RawText::Js(lexer)) => lexer.escape(value),
                Some(RawText::Css(lexer)) => lexer.escape(&value.render()),
                Some(RawText::Html(html)) => html.escape(value),
                _ => escape_html(&value.render()),
            },
        }
    }

    /// Escapes for the language in the attribute, but not yet for HTML
    fn escape_attr_value(&self, value: &Json) -> String {
        let written = decode_references(&self.value);
        match attr_kind(&self.tag, &self.attr) {
            AttrKind::Plain => value.render(),
            AttrKind::Url => escape_url(&written, &value.render()),
            AttrKind::UrlList => escape_url_list(&written, &value.render()),
            AttrKind::Refresh => match refresh_url(&written, self.is_refresh) {
                Some(url) => escape_url(url, &value.render()),
                None => value.render(),
            },
            AttrKind::Js => {
                let mut lexer = JsLexer::default();
                written.chars().for_each(|c| lexer.step(c));
                lexer.escape(value)
            }
            AttrKind::Css => {
                let mut lexer = CssLexer::default();
                written.chars().for_each(|c| lexer.step(c));
                lexer.escape(&value.render())
            }
            AttrKind::Html => {
                let mut html = HtmlState::default();
                html.advance(&written);
                html.escape(value)
            }
        }
    }
}

fn is_html_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0c')
}

fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-' || c == '_'
}

/// Pages keep templates for the browser in a `<script>` with a type like `text/html` or
/// `text/x-handlebars-template`. All other types are treated as a script, because JSON is one, too, and
/// so are the languages that a script on the page compiles.
fn is_template_type(script_type: &str) -> bool {
    let script_type = script_type.to_ascii_lowercase();
    ["html", "template", "tmpl", "handlebars", "mustache"]
        .iter()
        .any(|name| script_type.contains(name))
}

/// Allows parts of names such as `<h{{level}}>`, but no element whose content or attributes can run
/// scripts, and none that changes how the rest of the document is read.
fn tag_name(written: &str, name: String) -> String {
    const BLOCKED_ELEMENTS: [&str; 21] = [
        "applet",
        "base",
        "embed",
        "frame",
        "frameset",
        "iframe",
        "link",
        "math",
        "meta",
        "noembed",
        "noframes",
        "noscript",
        "object",
        "plaintext",
        "script",
        "style",
        "svg",
        "template",
        "textarea",
        "title",
        "xmp",
    ];
    let full_name = format!("{written}{}", name.to_ascii_lowercase());
    if name.chars().all(is_name_char) && !BLOCKED_ELEMENTS.contains(&full_name.as_str()) {
        name
    } else {
        BLOCKED.to_owned()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum AttrKind {
    Plain,
    Url,
    /// `srcset`
    UrlList,
    /// `content` in `<meta>`
    Refresh,
    Js,
    Css,
    Html,
}

fn attr_kind(tag: &str, attr: &str) -> AttrKind {
    let is_url_name = ["src", "uri", "url"].iter().any(|name| attr.contains(name));
    if let Some(attr) = attr.strip_prefix("data-") {
        // Scripts often use `data-href` or `data-src` like the attribute without `data-`
        return if is_url_name || attr == "href" {
            AttrKind::Url
        } else {
            AttrKind::Plain
        };
    }
    // `xlink:href`
    match attr.rsplit(':').next().unwrap_or_default() {
        "style" => AttrKind::Css,
        "srcdoc" => AttrKind::Html,
        "srcset" | "imagesrcset" => AttrKind::UrlList,
        "content" if tag == "meta" => AttrKind::Refresh,
        "action" | "archive" | "background" | "cite" | "classid" | "codebase" | "data"
        | "formaction" | "href" | "icon" | "longdesc" | "manifest" | "ping" | "poster"
        | "profile" | "src" | "usemap" => AttrKind::Url,
        // `<set attributeName="href" to="...">`
        "by" | "from" | "to" | "values" if tag == "animate" || tag == "set" => AttrKind::Url,
        name if name.starts_with("on") => AttrKind::Js,
        _ if is_url_name => AttrKind::Url,
        _ => AttrKind::Plain,
    }
}

/// The URL in the content of `<meta http-equiv="refresh">`, such as `0; url='/`, as far as it is
/// written. The `url=` is optional there, but needed here if `http-equiv` comes later.
fn refresh_url(content: &str, is_refresh: bool) -> Option<&str> {
    let is_digit = |c: char| c.is_ascii_digit() || c == '.';
    let is_separator = |c: char| c == ';' || c == ',' || is_html_space(c);
    let content = content.trim_start_matches(is_html_space);
    let rest = content.trim_start_matches(is_digit);
    let url = rest.trim_start_matches(is_separator);
    if rest.len() == content.len() || url.len() == rest.len() {
        return None;
    }
    url.get(..3)
        .filter(|name| name.eq_ignore_ascii_case("url"))
        .and_then(|_| url[3..].trim_start_matches(is_html_space).strip_prefix('='))
        .map(|value| value.trim_start_matches(is_html_space))
        .or(is_refresh.then_some(url))
        .map(|value| value.trim_start_matches(['"', '\'']))
}

/// Decodes the character references for ASCII characters in an attribute value. Other characters have
/// no special meaning in a URL, a script or a style.
fn decode_references(value: &str) -> String {
    const NAMES: [(&str, char); 46] = [
        ("Tab", '\t'),
        ("NewLine", '\n'),
        ("excl", '!'),
        ("quot", '"'),
        ("QUOT", '"'),
        ("num", '#'),
        ("dollar", '$'),
        ("percnt", '%'),
        ("amp", '&'),
        ("AMP", '&'),
        ("apos", '\''),
        ("lpar", '('),
        ("rpar", ')'),
        ("ast", '*'),
        ("midast", '*'),
        ("plus", '+'),
        ("comma", ','),
        ("period", '.'),
        ("sol", '/'),
        ("colon", ':'),
        ("semi", ';'),
        ("lt", '<'),
        ("LT", '<'),
        ("equals", '='),
        ("gt", '>'),
        ("GT", '>'),
        ("quest", '?'),
        ("commat", '@'),
        ("lsqb", '['),
        ("lbrack", '['),
        ("bsol", '\\'),
        ("rsqb", ']'),
        ("rbrack", ']'),
        ("Hat", '^'),
        ("lowbar", '_'),
        ("UnderBar", '_'),
        ("grave", '`'),
        ("DiacriticalGrave", '`'),
        ("lcub", '{'),
        ("lbrace", '{'),
        ("verbar", '|'),
        ("vert", '|'),
        ("VerticalLine", '|'),
        ("rcub", '}'),
        ("rbrace", '}'),
        ("nbsp", '\u{a0}'),
    ];
    // These also work without a semicolon, but not before a `=`
    const OLD_NAMES: [&str; 9] = ["quot", "QUOT", "amp", "AMP", "lt", "LT", "gt", "GT", "nbsp"];

    let mut decoded = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(start) = rest.find('&') {
        decoded.push_str(&rest[..start]);
        rest = &rest[start + 1..];
        let (c, len) = if let Some(number) = rest.strip_prefix('#') {
            let (digits, radix) = match number.strip_prefix(['x', 'X']) {
                Some(digits) => (digits, 16),
                None => (number, 10),
            };
            let len = digits.chars().take_while(|c| c.is_digit(radix)).count();
            let c = u32::from_str_radix(&digits[..len], radix)
                .ok()
                .and_then(char::from_u32)
                .unwrap_or(char::REPLACEMENT_CHARACTER);
            ((len > 0).then_some(c), rest.len() - digits.len() + len)
        } else {
            let len = rest.chars().take_while(char::is_ascii_alphanumeric).count();
            let is_complete = match rest[len..].chars().next() {
                Some(';') => true,
                Some('=') => false,
                _ => OLD_NAMES.contains(&&rest[..len]),
            };
            let name = NAMES
                .iter()
                .find(|(name, _)| is_complete && *name == &rest[..len]);
            (name.map(|(_, c)| *c), len)
        };
        if let Some(c) = c {
            decoded.push(c);
            rest = &rest[len..];
            rest = rest.strip_prefix(';').unwrap_or(rest);
        } else {
            decoded.push('&');
        }
    }
    decoded.push_str(rest);
    decoded
}

/// After a part of a character reference, such as `&` or `&#`, the value must not become the rest of it
fn close_reference(written: &str, value: String) -> String {
    let is_open = written
        .rsplit_once('&')
        .is_some_and(|(_, part)| part.chars().all(|c| c.is_ascii_alphanumeric() || c == '#'));
    match value.chars().next() {
        Some(c) if is_open && (c.is_ascii_alphanumeric() || c == '#' || c == ';') => {
            format!("&#{};{}", c as u32, &value[1..])
        }
        _ => value,
    }
}

/// `escape_html`, and also the characters that end an unquoted value
fn escape_unquoted(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for c in escape_html(value).chars() {
        if is_html_space(c) {
            escaped.push_str(&format!("&#{};", c as u32));
        } else {
            escaped.push(c);
        }
    }
    escaped
}

/// Whether following the URL cannot run a script
fn is_safe_url(url: &str) -> bool {
    // Browsers ignore these characters in a scheme
    let url: String = url
        .trim_start_matches(|c: char| c <= ' ')
        .chars()
        .filter(|c| !matches!(c, '\t' | '\n' | '\r'))
        .collect();
    match url.find([':', '/', '?', '#']) {
        Some(end) if url[end..].starts_with(':') => {
            let scheme = url[..end].to_ascii_lowercase();
            ["http", "https", "mailto", "tel", "ftp"].contains(&scheme.as_str())
        }
        _ => true,
    }
}

/// A template can start a URL with any scheme, but in these a value can be code
fn has_script_scheme(written: &str) -> bool {
    let start: String = written
        .chars()
        .filter(|c| *c > ' ')
        .take(80)
        .collect::<String>()
        .to_ascii_lowercase();
    start.starts_with("javascript:")
        || start.starts_with("vbscript:")
        || start.starts_with("data:")
            && ["html", "xml", "script"]
                .iter()
                .any(|name| start.contains(name))
}

fn escape_url(written: &str, value: &str) -> String {
    let has_scheme = written.find([':', '/', '?', '#']).is_some();
    if has_script_scheme(written) || !has_scheme && !is_safe_url(&format!("{written}{value}")) {
        BLOCKED_URL.to_owned()
    } else if written.contains(['?', '#']) {
        percent_encode(value, "-._~")
    } else {
        percent_encode(value, "-._~!#$&*+,/:;=?@[]%")
    }
}

fn escape_url_list(written: &str, value: &str) -> String {
    let start = written.rsplit(',').next().unwrap_or_default().trim_start();
    let urls = format!("{start}{value}");
    if has_script_scheme(start) || !urls.split(',').all(|url| is_safe_url(url.trim_start())) {
        BLOCKED_URL.to_owned()
    } else {
        percent_encode(value, "-._~!#$&*+,/:;=?@[]% ")
    }
}

/// Quotes, parentheses and backslashes are always encoded, so the result can also be in `url()`.
fn percent_encode(value: &str, allowed: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for (i, byte) in value.bytes().enumerate() {
        let c = byte as char;
        let is_encoded = |value: &str| {
            let digits = value.as_bytes().get(i + 1..i + 3);
            digits.is_some_and(|digits| digits.iter().all(u8::is_ascii_hexdigit))
        };
        if c.is_ascii_alphanumeric()
            || allowed.contains(c) && c.is_ascii() && (c != '%' || is_encoded(value))
        {
            encoded.push(c);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum JsMode {
    #[default]
    Code,
    Str(char),
    Template,
    Regex {
        in_class: bool,
    },
    LineComment,
    BlockComment,
}

/// Knows whether a script is in a string, a template literal, a regular expression, a comment or in
/// none of them. It does not need a parser for that, except to tell a division from a regular
/// expression. This looks at the last token, which is right in all but contrived code.
#[derive(Clone, Debug, Default)]
struct JsLexer {
    mode: JsMode,
    /// The last character in the current mode, or `None` if it was escaped
    last: Option<char>,
    /// After a `/` in code whose meaning depends on the next character
    is_after_slash: bool,
    /// The last word, if it is the last token
    word: String,
    is_in_word: bool,
    /// Whether the last token is a value, such as `)` or a string. A `/` after it is a division.
    is_after_value: bool,
    /// Open `{` in each open `${`
    braces: Vec<usize>,
    /// For each open `(` whether it belongs to a statement such as `if`
    parens: Vec<bool>,
    /// The first characters of the line. `-->` is a comment there.
    line: String,
    tail: String,
}

impl JsLexer {
    fn step(&mut self, c: char) {
        let last = self.last.replace(c);
        match self.mode {
            JsMode::Code => self.step_code(c, last),
            JsMode::Str(quote) => {
                if last == Some('\\') {
                    self.last = None;
                } else if c == quote || c == '\n' {
                    self.enter_code(true);
                }
            }
            JsMode::Template => {
                if last == Some('\\') {
                    self.last = None;
                } else if c == '`' {
                    self.enter_code(true);
                } else if c == '{' && last == Some('$') {
                    self.braces.push(0);
                    self.enter_code(false);
                }
            }
            JsMode::Regex { in_class } => {
                if last == Some('\\') {
                    self.last = None;
                } else if c == '/' && !in_class || c == '\n' {
                    self.enter_code(true);
                } else if c == '[' || c == ']' {
                    self.mode = JsMode::Regex { in_class: c == '[' };
                }
            }
            JsMode::LineComment => {
                if matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}') {
                    self.line.clear();
                    self.enter(JsMode::Code);
                }
            }
            JsMode::BlockComment => {
                if last == Some('*') && c == '/' {
                    self.enter(JsMode::Code);
                }
            }
        }
    }

    fn enter(&mut self, mode: JsMode) {
        self.mode = mode;
        self.last = None;
        self.is_in_word = false;
        self.tail.clear();
    }

    fn enter_code(&mut self, is_after_value: bool) {
        self.enter(JsMode::Code);
        self.word.clear();
        self.is_after_value = is_after_value;
    }

    fn step_code(&mut self, c: char, last: Option<char>) {
        if self.is_after_slash {
            self.is_after_slash = false;
            match c {
                '/' => return self.enter(JsMode::LineComment),
                '*' => return self.enter(JsMode::BlockComment),
                _ if self.is_regex_next() => {
                    self.enter(JsMode::Regex { in_class: false });
                    return self.step(c);
                }
                _ => {
                    self.word.clear();
                    self.is_after_value = false;
                }
            }
        }

        if matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}') {
            self.line.clear();
        } else if !is_js_space(c) && self.line.len() < 8 {
            self.line.push(c);
        }
        if self.tail.chars().count() == 4 {
            self.tail.remove(0);
        }
        self.tail.push(c);
        if self.tail == "<!--" || self.tail == "#!" || self.line == "-->" {
            return self.enter(JsMode::LineComment);
        }

        // The point in `1. / 2` belongs to the number
        let is_in_number = self.is_in_word && self.word.starts_with(|c: char| c.is_ascii_digit());
        if c.is_alphanumeric() || c == '_' || c == '$' || c == '.' && is_in_number {
            if !self.is_in_word {
                self.word.clear();
                self.is_in_word = true;
                if last == Some('.') {
                    // `a.delete` is not a keyword
                    self.word.push('.');
                }
            }
            self.word.push(c);
            return;
        }
        self.is_in_word = false;
        match c {
            '/' => {
                self.is_after_slash = true;
                return;
            }
            '"' | '\'' => return self.enter(JsMode::Str(c)),
            '`' => return self.enter(JsMode::Template),
            '{' => {
                if let Some(braces) = self.braces.last_mut() {
                    *braces += 1;
                }
                self.is_after_value = false;
            }
            '}' => {
                match self.braces.last_mut() {
                    Some(0) => {
                        self.braces.pop();
                        return self.enter(JsMode::Template);
                    }
                    Some(braces) => *braces -= 1,
                    None => {}
                }
                self.is_after_value = false;
            }
            '(' => {
                let is_statement = ["for", "if", "while", "with"].contains(&self.word.as_str());
                self.parens.push(is_statement);
                self.is_after_value = false;
            }
            ')' => self.is_after_value = !self.parens.pop().unwrap_or_default(),
            ']' => self.is_after_value = true,
            // `a++ / 2` is a division, `a + /b/` is not
            '+' | '-' if last == Some(c) => {
                self.last = None;
                self.is_after_value = true;
            }
            _ if is_js_space(c) => return,
            _ => self.is_after_value = false,
        }
        self.word.clear();
    }

    /// Whether a `/` that is not a comment starts a regular expression
    fn is_regex_next(&self) -> bool {
        if self.word.is_empty() {
            !self.is_after_value
        } else {
            matches!(
                self.word.as_str(),
                "await"
                    | "break"
                    | "case"
                    | "continue"
                    | "delete"
                    | "do"
                    | "else"
                    | "finally"
                    | "in"
                    | "instanceof"
                    | "new"
                    | "of"
                    | "return"
                    | "throw"
                    | "try"
                    | "typeof"
                    | "void"
                    | "yield"
            )
        }
    }

    fn escape(&self, value: &Json) -> String {
        match self.mode {
            JsMode::Code if self.is_after_slash && self.is_regex_next() => {
                let value = escape_js(&value.render(), "");
                if value.is_empty() {
                    // `//` is a comment
                    "(?:)".to_owned()
                } else {
                    value
                }
            }
            JsMode::Code => {
                let json = escape_json(&value.to_string());
                if json.starts_with(['"', '[', '{']) {
                    json
                } else {
                    // The words and signs around it must not become a part of the value
                    format!(" {json} ")
                }
            }
            JsMode::Str(_) | JsMode::Template => escape_js(&value.render(), " !#%()*,.:;?@[]^_|~"),
            JsMode::Regex { .. } => escape_js(&value.render(), ""),
            JsMode::LineComment | JsMode::BlockComment => String::new(),
        }
    }
}

fn is_js_space(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}

/// JSON is JavaScript, but some of its characters are special in HTML or in another string. They are
/// only in the strings of the JSON text, where `\uXXXX` can replace them.
fn escape_json(json: &str) -> String {
    let mut escaped = String::with_capacity(json.len());
    let mut chars = json.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('"') => escaped.push_str("\\u0022"),
                next => {
                    escaped.push(c);
                    escaped.extend(next);
                }
            },
            '\'' | '`' | '<' | '>' | '&' | '\u{2028}' | '\u{2029}' => {
                escaped.push_str(&format!("\\u{:04x}", c as u32));
            }
            _ => escaped.push(c),
        }
    }
    escaped
}

/// Writes all characters except letters, digits and the allowed ones as `\uXXXX`. This is the same
/// character in a string, a template literal and a regular expression.
fn escape_js(value: &str, allowed: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for c in value.chars() {
        let is_plain = c.is_ascii_alphanumeric() || allowed.contains(c);
        if is_plain || !c.is_ascii() && !matches!(c, '\u{2028}' | '\u{2029}') {
            escaped.push(c);
        } else {
            escaped.push_str(&format!("\\u{:04x}", c as u32));
        }
    }
    escaped
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum CssMode {
    #[default]
    Code,
    Str(char),
    /// After `url(`
    BeforeUrl,
    Url(Option<char>),
    Comment,
}

#[derive(Clone, Debug, Default)]
struct CssLexer {
    mode: CssMode,
    /// The last character in the current mode, or `None` if it was escaped
    last: Option<char>,
    /// The number of digits of the escape sequence at the end, such as `\75`
    hex_digits: usize,
    word: String,
    url: String,
}

impl CssLexer {
    fn step(&mut self, c: char) {
        let last = self.last.replace(c);
        // A space after the digits belongs to the escape sequence
        let is_escaped = last == Some('\\') || self.hex_digits > 0 && is_html_space(c);
        let is_hex_digit =
            c.is_ascii_hexdigit() && (last == Some('\\') || (1..6).contains(&self.hex_digits));
        self.hex_digits = if is_hex_digit { self.hex_digits + 1 } else { 0 };
        match self.mode {
            CssMode::Code => match c {
                _ if is_escaped && (last != Some('\\') || c != '\n') => {
                    self.last = None;
                    self.word.push(c);
                }
                '"' | '\'' => self.enter(CssMode::Str(c)),
                '*' if last == Some('/') => self.enter(CssMode::Comment),
                '(' if unescape_css_name(&self.word).eq_ignore_ascii_case("url") => {
                    self.url.clear();
                    self.enter(CssMode::BeforeUrl);
                }
                // `<!--` is a token, and the next name starts after it
                '-' if self.word == "<!-" => self.word.clear(),
                '!' if last == Some('<') => self.word = "<!".to_owned(),
                _ if is_name_char(c) || c == '\\' || !c.is_ascii() => {
                    if self.word == "<!" && c != '-' {
                        self.word.clear();
                    }
                    self.word.push(c);
                }
                // `#url(` and `@url(` are not a URL
                '#' | '@' => self.word = c.to_string(),
                _ => self.word.clear(),
            },
            CssMode::BeforeUrl => match c {
                '"' | '\'' => self.enter(CssMode::Url(Some(c))),
                _ if is_html_space(c) => {}
                _ => {
                    self.enter(CssMode::Url(None));
                    self.step(c);
                }
            },
            CssMode::Str(_) | CssMode::Url(_) if is_escaped => {
                self.last = None;
                self.url.push(c);
            }
            CssMode::Str(quote) | CssMode::Url(Some(quote)) => {
                if c == quote || c == '\n' {
                    self.enter(CssMode::Code);
                } else {
                    self.url.push(c);
                }
            }
            CssMode::Url(None) => {
                if c == ')' {
                    self.enter(CssMode::Code);
                } else {
                    self.url.push(c);
                }
            }
            CssMode::Comment => {
                if last == Some('*') && c == '/' {
                    self.enter(CssMode::Code);
                }
            }
        }
    }

    fn enter(&mut self, mode: CssMode) {
        self.mode = mode;
        self.last = None;
        self.word.clear();
    }

    fn escape(&self, value: &str) -> String {
        match self.mode {
            CssMode::Code => {
                // Names, numbers, units and colors, but nothing that starts another declaration or a
                // function
                if value
                    .chars()
                    .all(|c| is_name_char(c) || !c.is_ascii() || " #%+,.!".contains(c))
                {
                    value.to_owned()
                } else {
                    BLOCKED.to_owned()
                }
            }
            CssMode::Str(_) => {
                let mut escaped = String::with_capacity(value.len());
                for c in value.chars() {
                    if is_name_char(c) || !c.is_ascii() || " ,.".contains(c) {
                        escaped.push(c);
                    } else {
                        escaped.push_str(&format!("\\{:x} ", c as u32));
                    }
                }
                escaped
            }
            CssMode::BeforeUrl | CssMode::Url(_) => escape_url(&self.url, value),
            CssMode::Comment => String::new(),
        }
    }
}

/// `\75rl` is `url`
fn unescape_css_name(name: &str) -> String {
    let mut unescaped = String::with_capacity(name.len());
    let mut rest = name;
    while let Some((start, escape)) = rest.split_once('\\') {
        unescaped.push_str(start);
        let len = escape
            .chars()
            .take(6)
            .take_while(char::is_ascii_hexdigit)
            .count();
        rest = &escape[len..];
        if let Ok(code) = u32::from_str_radix(&escape[..len], 16) {
            unescaped.push(char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER));
            rest = rest.strip_prefix(is_html_space).unwrap_or(rest);
        } else {
            let mut chars = rest.chars();
            unescaped.extend(chars.next());
            rest = chars.as_str();
        }
    }
    unescaped.push_str(rest);
    unescaped
}
