use handlebars::{
    Context, Handlebars, Helper, HelperResult, Output, RenderContext, RenderErrorReason,
    Renderable, StringOutput,
};
use serde_json::{Value, json};

fn render(template: &str, data: &Value) -> String {
    let mut handlebars = Handlebars::new();
    handlebars.set_contextual_escape(true);
    handlebars.render_template(template, data).unwrap()
}

/// Renders each template with `x` set to the value
fn assert_values(cases: &[(&str, Value, &str)]) {
    for (template, value, expected) in cases {
        assert_eq!(
            render(template, &json!({ "x": value })),
            *expected,
            "{template} with {value}"
        );
    }
}

#[test]
fn is_off_by_default() {
    let handlebars = Handlebars::new();
    assert!(!handlebars.contextual_escape());
    assert_eq!(
        handlebars
            .render_template("<script>x = {{x}}</script>", &json!({"x": "<"}))
            .unwrap(),
        "<script>x = &lt;</script>"
    );
}

#[test]
fn text_and_plain_attributes() {
    assert_values(&[
        (
            "<p>{{x}}</p>",
            json!("<b> & \"q\""),
            "<p>&lt;b&gt; &amp; &quot;q&quot;</p>",
        ),
        ("a < b {{x}}", json!("<b>"), "a < b &lt;b&gt;"),
        (
            "<title>{{x}}</title>",
            json!("</title>"),
            "<title>&lt;/title&gt;</title>",
        ),
        (
            "<p title=\"{{x}}\">",
            json!("\" a='b'"),
            "<p title=\"&quot; a&#x3D;&#x27;b&#x27;\">",
        ),
        ("<p title='{{x}}'>", json!("' a"), "<p title='&#x27; a'>"),
        (
            "<p data-id=\"{{x}}\">",
            json!("a:b c"),
            "<p data-id=\"a:b c\">",
        ),
        (
            "<p title=\"onclick=\">{{x}}",
            json!("<"),
            "<p title=\"onclick=\">&lt;",
        ),
        ("{{{x}}}", json!("<b>"), "<b>"),
        (
            "<script>{{{x}}}</script>",
            json!("a('<')"),
            "<script>a('<')</script>",
        ),
        // the script has ended
        (
            "<script>a</SCRIPT >{{x}}",
            json!("<"),
            "<script>a</SCRIPT >&lt;",
        ),
        (
            "<!-- <script> -->{{x}}",
            json!("<"),
            "<!-- <script> -->&lt;",
        ),
        // Not the end of the comment
        ("<!--!>{{x}}", json!("-->"), "<!--!>&#45;&#45;&gt;"),
        ("<!-->{{x}}", json!("--"), "<!-->--"),
        ("<!--{{x}}-->", json!("-->"), "<!--&#45;&#45;&gt;-->"),
        ("<!-->{{x}}", json!("-"), "<!-->-"),
        ("<!DOCTYPE html>{{x}}", json!("-"), "<!DOCTYPE html>-"),
    ]);
}

#[test]
fn unquoted_attributes() {
    assert_values(&[
        ("<p title={{x}}>", json!("a b>c"), "<p title=a&#32;b&gt;c>"),
        ("<p title={{x}} id=i>", json!(""), "<p title=\"\" id=i>"),
        (
            "<p title=a{{x}}>",
            json!(" b=c"),
            "<p title=a&#32;b&#x3D;c>",
        ),
        (
            "<a href={{x}}>",
            json!("javascript:a"),
            "<a href=about:invalid#handlebars-blocked>",
        ),
    ]);
}

#[test]
fn names() {
    assert_values(&[
        ("<h{{x}}>a</h{{x}}>", json!(2), "<h2>a</h2>"),
        ("<{{x}}>", json!("em"), "<em>"),
        ("<{{x}}>", json!("script"), "<handlebars-blocked>"),
        ("<s{{x}}>", json!("CRIPT"), "<shandlebars-blocked>"),
        ("<{{x}}>", json!("a href"), "<handlebars-blocked>"),
        ("<input {{x}}>", json!("disabled"), "<input disabled>"),
        (
            "<input {{x}}>",
            json!("onfocus=a()"),
            "<input handlebars-blocked>",
        ),
        ("<p data-{{x}}=\"1\">", json!("a"), "<p data-a=\"1\">"),
        (
            "<p data-{{x}}=\"1\">",
            json!("a onclick"),
            "<p data-handlebars-blocked=\"1\">",
        ),
    ]);
    // the name decides how the value is escaped
    assert_eq!(
        render("<p {{n}}=\"{{x}}\">", &json!({"n": "onclick", "x": "a()"})),
        "<p onclick=\"&quot;a()&quot;\">"
    );
}

#[test]
fn urls() {
    const BLOCKED: &str = "<a href=\"about:invalid#handlebars-blocked\">";
    for url in [
        "javascript:alert(1)",
        " JavaScript:alert(1)",
        "\u{1}javascript:alert(1)",
        "java\nscript:alert(1)",
        "java\tscript\r:alert(1)",
        "vbscript:a",
        "data:text/html,<script>alert(1)</script>",
        "unknown:a",
    ] {
        assert_eq!(
            render("<a href=\"{{x}}\">", &json!({ "x": url })),
            BLOCKED,
            "{url}"
        );
    }
    assert_values(&[
        (
            "<a href=\"{{x}}\">",
            json!("https://example.com/a b?c=d&e=%20f#g"),
            "<a href=\"https://example.com/a%20b?c&#x3D;d&amp;e&#x3D;%20f#g\">",
        ),
        ("<a href=\"{{x}}\">", json!("/a:b"), "<a href=\"/a:b\">"),
        (
            "<a href=\"{{x}}\">",
            json!("?a=javascript:"),
            "<a href=\"?a&#x3D;javascript:\">",
        ),
        (
            "<a href=\"{{x}}\">",
            json!("é'()"),
            "<a href=\"%C3%A9%27%28%29\">",
        ),
        ("<a href=\"{{x}}\">", json!("100%"), "<a href=\"100%25\">"),
        (
            "<a href=\"/u/{{x}}\">",
            json!("a/b:c?d"),
            "<a href=\"/u/a/b:c?d\">",
        ),
        (
            "<a href=\"/?q={{x}}\">",
            json!("a&b=c/d"),
            "<a href=\"/?q=a%26b%3Dc%2Fd\">",
        ),
        ("<a href=\"/#{{x}}\">", json!("a b"), "<a href=\"/#a%20b\">"),
        ("<a href=\"app:{{x}}\">", json!("a"), "<a href=\"app:a\">"),
        (
            "<a href=\"java{{x}}\">",
            json!("script:a"),
            "<a href=\"javaabout:invalid#handlebars-blocked\">",
        ),
        (
            "<a href=\"javascript:a('{{x}}')\">",
            json!("b"),
            "<a href=\"javascript:a('about:invalid#handlebars-blocked')\">",
        ),
        (
            "<a href=\"javascript&colon;a('{{x}}')\">",
            json!("b"),
            "<a href=\"javascript&colon;a('about:invalid#handlebars-blocked')\">",
        ),
        (
            "<img src=\"data:image/png;base64,{{x}}\">",
            json!("a+/="),
            "<img src=\"data:image/png;base64,a+/&#x3D;\">",
        ),
        (
            "<svg><a xlink:href=\"{{x}}\">",
            json!("a:b"),
            "<svg><a xlink:href=\"about:invalid#handlebars-blocked\">",
        ),
        (
            "<img srcset=\"{{x}}\">",
            json!("a.png 1x, /b.png 2x"),
            "<img srcset=\"a.png 1x, /b.png 2x\">",
        ),
        (
            "<img srcset=\"a.png {{x}}w\">",
            json!(100),
            "<img srcset=\"a.png 100w\">",
        ),
        (
            "<img srcset=\"{{x}}\">",
            json!("a, b:c"),
            "<img srcset=\"about:invalid#handlebars-blocked\">",
        ),
        (
            "<meta content=\"0; URL={{x}}\">",
            json!("a:b"),
            "<meta content=\"0; URL=about:invalid#handlebars-blocked\">",
        ),
        (
            "<meta http-equiv=\"refresh\" content=\"0; {{x}}\">",
            json!("a:b"),
            "<meta http-equiv=\"refresh\" content=\"0; about:invalid#handlebars-blocked\">",
        ),
        (
            "<meta name=\"description\" content=\"10; {{x}}\">",
            json!("a:b c"),
            "<meta name=\"description\" content=\"10; a:b c\">",
        ),
        (
            "<meta content=\"{{x}}\">",
            json!("a:b"),
            "<meta content=\"a:b\">",
        ),
    ]);
    // two values make the scheme
    assert_eq!(
        render(
            "<a href=\"{{x}}{{y}}\">",
            &json!({"x": "javascript", "y": ":a"})
        ),
        "<a href=\"javascriptabout:invalid#handlebars-blocked\">"
    );
}

#[test]
fn script_values() {
    assert_values(&[
        (
            "<script>x = [{{x}}, 1];</script>",
            json!("a\\"),
            "<script>x = [\"a\\\\\", 1];</script>",
        ),
        (
            "<script>x = {{x}};</script>",
            json!("</script>\u{2028}'\""),
            "<script>x = \"\\u003c/script\\u003e\\u2028\\u0027\\u0022\";</script>",
        ),
        (
            "<script>x = {{x}};</script>",
            json!({"a": ["<", 1]}),
            "<script>x = {\"a\":[\"\\u003c\",1]};</script>",
        ),
        (
            "<script>x = {{x}};</script>",
            json!(-1),
            "<script>x =  -1 ;</script>",
        ),
        (
            "<script>x = {{x}};</script>",
            json!(null),
            "<script>x =  null ;</script>",
        ),
        (
            "<script>x = {{y}};</script>",
            json!(1),
            "<script>x = ;</script>",
        ),
        (
            "<button onclick=\"a({{x}})\">",
            json!("'\""),
            "<button onclick=\"a(&quot;\\u0027\\u0022&quot;)\">",
        ),
        (
            "<button onclick=a({{x}})>",
            json!("b c"),
            "<button onclick=a(&quot;b&#32;c&quot;)>",
        ),
        (
            "<script type=\"application/json\">{{x}}</script>",
            json!(["<"]),
            "<script type=\"application/json\">[\"\\u003c\"]</script>",
        ),
    ]);
}

#[test]
fn script_strings() {
    let escaped = "\\u0027\\u0022\\u0060\\u005c\\u003c/\\u0024\\u007b".replace("/", "\\u002f");
    for (before, after) in [
        ("x = '", "'"),
        ("x = \"", "\""),
        ("x = `", "`"),
        ("x = `${a}", "`"),
        ("x = `${ {'}': '`'} }", "`"),
        ("x = '\\'", "'"),
        ("x = a / b; '", "'"),
        ("x = a++ / 2 + '/", "'"),
        ("x = (1) / 2 + '/", "'"),
        ("x = /['\"/]/.test(a) + '", "'"),
        ("return /'/.test('", "')"),
        ("if (a) /'/.test('", "')"),
        ("(a) / 1 + '/", "'"),
        ("a.delete / 1 + '/", "'"),
        ("#! it's\n'", "'"),
        ("// it's\n'", "'"),
        ("/* ' */ '", "'"),
        ("<!-- '\n'", "'"),
        ("a\n--> '\n'", "'"),
        ("x = /[/", "]/"),
        ("x = /", "/"),
    ] {
        assert_eq!(
            render(
                &format!("<script>{before}{{{{x}}}}{after}</script>"),
                &json!({"x": "'\"`\\</${"})
            ),
            format!("<script>{before}{escaped}{after}</script>")
        );
    }
    assert_values(&[
        (
            "<script>/{{x}}/</script>",
            json!(""),
            "<script>/(?:)/</script>",
        ),
        (
            "<script>/{{x}}/</script>",
            json!("a.b"),
            "<script>/a\\u002eb/</script>",
        ),
        (
            "<script>`${ {{x}} }`</script>",
            json!("a"),
            "<script>`${ \"a\" }`</script>",
        ),
        (
            "<script>// {{x}}\n/* {{x}} */</script>",
            json!("\n*/"),
            "<script>// \n/*  */</script>",
        ),
        (
            "<p onclick=\"a('{{x}}')\">",
            json!("');b("),
            "<p onclick=\"a('\\u0027);b(')\">",
        ),
        (
            "<p onclick=\"a(&quot;{{x}}&#34;)\">",
            json!("\""),
            "<p onclick=\"a(&quot;\\u0022&#34;)\">",
        ),
        // Not the end of a number, but a division
        (
            "<script>a = 1. / {{x}} / 2</script>",
            json!(3),
            "<script>a = 1. /  3  / 2</script>",
        ),
        // `</script>` ends only the inner script
        (
            "<script><!-- <script>'</script>{{x}}'--></script>{{x}}",
            json!("'"),
            "<script><!-- <script>'</script>'--></script>&#x27;",
        ),
    ]);
}

#[test]
fn test_character_references() {
    assert_values(&[
        // The value must not become the rest of a reference
        (
            "<p onclick=\"a('?b&{{x}}')\">",
            json!("#39;,c,&#39;"),
            "<p onclick=\"a('?b&&#35;39;,c,\\u0026#39;')\">",
        ),
        (
            "<p onclick=\"a('&#3{{x}}')\">",
            json!("9;"),
            "<p onclick=\"a('&#3&#57;;')\">",
        ),
        (
            "<a href=\"&{{x}}\">",
            json!("#106;avascript:a"),
            "<a href=\"&&#35;106;avascript:a\">",
        ),
        ("<p title=&am{{x}}>", json!("p;"), "<p title=&am&#112;;>"),
        (
            "<p title=\"&amp;{{x}}\">",
            json!("a"),
            "<p title=\"&amp;a\">",
        ),
        // `&quot=` is not a reference, but `&quot;` and `&lcub;` are
        (
            "<p onclick='a(\"?b&quot=1&amp;c={{x}}\")'>",
            json!("\""),
            "<p onclick='a(\"?b&quot=1&amp;c=\\u0022\")'>",
        ),
        (
            "<p onclick=\"a(&quot;{{x}}&quot)\">",
            json!("\""),
            "<p onclick=\"a(&quot;\\u0022&quot)\">",
        ),
        (
            "<p onclick=\"`$&lcub;{{x}}}`\">",
            json!(1),
            "<p onclick=\"`$&lcub; 1 }`\">",
        ),
    ]);
}

#[test]
fn styles() {
    assert_values(&[
        (
            "<p style=\"color: {{x}}\">",
            json!("#f00"),
            "<p style=\"color: #f00\">",
        ),
        (
            "<p style=\"width: {{x}}px\">",
            json!(1.5),
            "<p style=\"width: 1.5px\">",
        ),
        (
            "<p style=\"color: {{x}}\">",
            json!("red; top: 0"),
            "<p style=\"color: handlebars-blocked\">",
        ),
        (
            "<style>p { color: {{x}} }</style>",
            json!("url(a)"),
            "<style>p { color: handlebars-blocked }</style>",
        ),
        (
            "<style>p { content: '{{x}}' }</style>",
            json!("'</style>"),
            "<style>p { content: '\\27 \\3c \\2f style\\3e ' }</style>",
        ),
        // The quote belongs to the name, and `\75rl` is `url`
        (
            "<style>.a\\' { background: \\75rl('{{x}}') }</style>",
            json!("a) b"),
            "<style>.a\\' { background: \\75rl('a%29%20b') }</style>",
        ),
        (
            "<style>p { background: url({{x}}) }</style>",
            json!("a) b"),
            "<style>p { background: url(a%29%20b) }</style>",
        ),
        (
            "<p style=\"background: url('{{x}}')\">",
            json!("javascript:a"),
            "<p style=\"background: url('about:invalid#handlebars-blocked')\">",
        ),
        (
            "<style>/* {{x}} */ p { top: {{x}} }</style>",
            json!("*/"),
            "<style>/*  */ p { top: handlebars-blocked }</style>",
        ),
    ]);
}

#[test]
fn nested_html() {
    assert_values(&[
        (
            "<iframe srcdoc=\"<p>{{x}}</p>\">",
            json!("<b>"),
            "<iframe srcdoc=\"<p>&amp;lt;b&amp;gt;</p>\">",
        ),
        (
            "<iframe srcdoc=\"&lt;script>a({{x}})\">",
            json!("b"),
            "<iframe srcdoc=\"&lt;script>a(&quot;b&quot;)\">",
        ),
        (
            "<script type=\"text/x-template\"><a href=\"{{x}}\">{{x}}</script>",
            json!("a:<"),
            "<script type=\"text/x-template\"><a href=\"about:invalid#handlebars-blocked\">a:&lt;</script>",
        ),
    ]);
}

#[test]
fn blocks_and_partials() {
    let mut handlebars = Handlebars::new();
    handlebars.set_contextual_escape(true);
    handlebars.register_partial("value", "{{x}}").unwrap();
    handlebars
        .register_partial("layout", "<body>{{> @partial-block}}</body>")
        .unwrap();
    handlebars
        .register_partial("script", "<script>{{> @partial-block}}</script>")
        .unwrap();
    let data = json!({"x": "<", "list": ["a", "<"]});

    for (template, expected) in [
        (
            "{{> value}}<script>{{> value}}</script>{{> value}}",
            "&lt;<script>\"\\u003c\"</script>&lt;",
        ),
        (
            "<script>x = [{{#each list}}{{this}}, {{/each}}];</script>",
            "<script>x = [\"a\", \"\\u003c\", ];</script>",
        ),
        (
            "<script>{{#if x}}'{{else}}\"{{/if}}{{x}}",
            "<script>'\\u003c",
        ),
        (
            "{{#> layout}}{{x}}<script>{{x}}</script>{{/layout}}{{x}}",
            "<body>&lt;<script>\"\\u003c\"</script></body>&lt;",
        ),
        (
            "{{#> script}}{{#if x}}a(){{/if}}{{/script}}",
            "<script>a()</script>",
        ),
        (
            "{{lookup list 1}}<script>{{lookup list 1}}",
            "&lt;<script>\"\\u003c\"",
        ),
    ] {
        assert_eq!(
            handlebars.render_template(template, &data).unwrap(),
            expected
        );
    }

    // The block is escaped before its position is known
    let error = handlebars
        .render_template("{{#> script}}a({{x}}){{/script}}", &data)
        .unwrap_err();
    assert!(matches!(
        error.reason(),
        RenderErrorReason::UnknownHtmlPosition("@partial-block")
    ));
}

#[test]
fn helpers() {
    fn upper<'reg, 'rc>(
        h: &Helper<'rc>,
        r: &'reg Handlebars<'reg>,
        ctx: &'rc Context,
        rc: &mut RenderContext<'reg, 'rc>,
        out: &mut dyn Output,
    ) -> HelperResult {
        let mut block = StringOutput::new();
        h.template().unwrap().render(r, ctx, rc, &mut block)?;
        out.write(&block.into_string()?.replace('a', "A"))?;
        Ok(())
    }

    let mut handlebars = Handlebars::new();
    handlebars.set_contextual_escape(true);
    handlebars.register_helper("upper", Box::new(upper));
    assert_eq!(
        handlebars
            .render_template(
                "{{#upper}}a{{x}}{{/upper}}<script>'{{#upper}}{{x}}'; a = {{x}};{{/upper}}</script>{{x}}",
                &json!({"x": "'"})
            )
            .unwrap(),
        "A&#x27;<script>'\\u0027'; A = \"\\u0027\";</script>&#x27;"
    );
}

#[test]
fn output_to_a_writer() {
    let mut handlebars = Handlebars::new();
    handlebars.set_contextual_escape(true);
    let mut written = Vec::new();
    handlebars
        .render_template_to_write(
            "<script>{{x}}</script>{{x}}",
            &json!({"x": "<"}),
            &mut written,
        )
        .unwrap();
    assert_eq!(written, b"<script>\"\\u003c\"</script>&lt;");
}
