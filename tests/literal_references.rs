use handlebars::Handlebars;
use handlebars::testing::TestHandlebars;
use serde_json::json;

#[test]
fn test_quoted_literal_references() {
    let hbs = Handlebars::new();

    hbs.assert_render_template(
        "Goodbye {{[foo bar]}} world!",
        &json!({"foo bar": "beautiful"}),
        "Goodbye beautiful world!",
    );
    hbs.assert_render_template(
        "Goodbye {{\"foo bar\"}} world!",
        &json!({"foo bar": "beautiful"}),
        "Goodbye beautiful world!",
    );
    hbs.assert_render_template(
        "Goodbye {{'foo bar'}} world!",
        &json!({"foo bar": "beautiful"}),
        "Goodbye beautiful world!",
    );
    hbs.assert_render_template(
        "Goodbye {{\"foo[bar\"}} world!",
        &json!({"foo[bar": "beautiful"}),
        "Goodbye beautiful world!",
    );
    hbs.assert_render_template(
        "Goodbye {{\"foo'bar\"}} world!",
        &json!({"foo'bar": "beautiful"}),
        "Goodbye beautiful world!",
    );
    hbs.assert_render_template(
        "Goodbye {{'foo\"bar'}} world!",
        &json!({"foo\"bar": "beautiful"}),
        "Goodbye beautiful world!",
    );
    hbs.assert_render_template(
        r#"Goodbye {{"foo\"bar"}} world!"#,
        &json!({"foo\"bar": "beautiful"}),
        "Goodbye beautiful world!",
    );
    hbs.assert_render_template(
        r#"Goodbye {{'foo\'bar'}} world!"#,
        &json!({"foo'bar": "beautiful"}),
        "Goodbye beautiful world!",
    );
    hbs.assert_render_template(
        "Goodbye {{\"foo/bar\"}} world!",
        &json!({"foo/bar": "beautiful"}),
        "Goodbye beautiful world!",
    );
    hbs.assert_render_template(
        "Goodbye {{\"foo.bar\"}} world!",
        &json!({"foo.bar": "beautiful"}),
        "Goodbye beautiful world!",
    );
}

#[test]
fn test_unescaped_quoted_literal_references() {
    let hbs = Handlebars::new();
    let data = json!({"foo bar": "<beautiful>"});

    hbs.assert_render_template(
        "Goodbye {{{\"foo bar\"}}} world!",
        &data,
        "Goodbye <beautiful> world!",
    );
    hbs.assert_render_template(
        "Goodbye {{&\"foo bar\"}} world!",
        &data,
        "Goodbye <beautiful> world!",
    );
}

#[test]
fn test_quoted_partial_names() {
    let mut hbs = Handlebars::new();
    hbs.register("user card", "{{name}} {{role}}");
    hbs.register("page layout", "[{{> @partial-block}}]");
    let data = json!({"user": {"name": "Ada"}});

    hbs.assert_render_template(
        r#"{{> "user card" user role="editor"}}"#,
        &data,
        "Ada editor",
    );
    hbs.assert_render_template(
        r#"{{> 'user card' user role="editor"}}"#,
        &data,
        "Ada editor",
    );
    hbs.assert_render_template(
        r#"{{#> "page layout"}}content{{/"page layout"}}"#,
        &(),
        "[content]",
    );
    hbs.assert_render_template(
        r#"{{#*inline "Bob's card"}}hello{{/inline}}{{> 'Bob\'s card'}}"#,
        &(),
        "hello",
    );
    hbs.assert_render_template_err(r#"{{#> "a"}}body{{/"b"}}"#, &(), None);
    hbs.assert_render_template_err(r#"{{#> a}}body{{/""}}"#, &(), None);
}
