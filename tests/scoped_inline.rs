use handlebars::Handlebars;
use handlebars::testing::TestHandlebars;

#[test]
fn test_inline_scope() {
    let mut hbs = Handlebars::new();
    hbs.register_partial(
        "test_partial",
        r#"{{#>nested_partial}}Inner Content{{/nested_partial}}"#,
    )
    .unwrap();
    hbs.assert_render_template(
        r#"{{>test_partial}}

{{#>test_partial}}
{{#*inline "nested_partial"}}Overwrite{{/inline}}
{{/test_partial}}

{{>test_partial}}"#,
        &(),
        "Inner Content\nOverwrite\nInner Content",
    );
}

#[test]
fn partial_block_parent_paths() {
    let mut hbs = Handlebars::new();
    hbs.register("layout", "[{{> @partial-block}}]");
    hbs.register("nested", "{{#> layout}}{{> @partial-block}}{{/layout}}");
    let data = serde_json::json!({
        "name": "site",
        "page": {"name": "page", "author": {"name": "author"}}
    });
    hbs.assert_render_template(
        concat!(
            "{{#with page as |p|}}",
            "{{#> layout}}{{../name}}/{{name}}{{/layout}}",
            "{{#> layout this}}{{#with author}}{{../../name}}{{/with}}{{/layout}}",
            "{{#> nested p}}{{../name}}{{/nested}}",
            "{{#> layout author}}{{../name}}/{{name}}{{/layout}}",
            "{{#> missing}}{{../name}}/{{name}}{{/missing}}",
            "{{/with}}"
        ),
        &data,
        "[site/page][site][site][page/author]site/page",
    );
}

#[test]
fn partial_block_uses_context_at_each_invocation() {
    let mut hbs = Handlebars::new();
    hbs.register(
        "layout",
        concat!(
            "{{#with author}}{{> @partial-block}}{{/with}}",
            "{{#each rows}}{{> @partial-block}}{{/each}}",
            "{{> @partial-block author}}",
            r#"{{> @partial-block name="override"}}"#,
        ),
    );
    let data = serde_json::json!({
        "name": "site",
        "page": {
            "name": "page",
            "author": {"name": "author"},
            "rows": [{"name": "a"}, {"name": "b"}]
        }
    });
    hbs.assert_render_template(
        "{{#with page}}{{#> layout}}{{name}}/{{../name}}/{{../../name}};{{/layout}}{{/with}}",
        &data,
        "author/page/site;a/page/site;b/page/site;author/page/site;override/page/site;",
    );
}

#[test]
fn partial_block_keeps_its_inline_partials() {
    let mut hbs = Handlebars::new();
    hbs.register(
        "layout",
        r#"{{#*inline "badge"}}layout{{/inline}}{{> badge}}:{{> @partial-block}}"#,
    );
    hbs.assert_render_template(
        r#"{{#> layout}}{{#*inline "badge"}}caller{{/inline}}{{> badge}}{{/layout}}"#,
        &(),
        "layout:caller",
    );
}

#[test]
fn partial_block_runs_helpers_only_when_rendered() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    handlebars::handlebars_helper!(tick: | | CALLS.fetch_add(1, Ordering::Relaxed));
    let mut hbs = Handlebars::new();
    hbs.register_helper("tick", Box::new(tick));
    hbs.register("skip", "skip");
    hbs.register("twice", "{{> @partial-block}}/{{> @partial-block}}");
    hbs.assert_render_template(
        "{{#> skip}}{{tick}}{{/skip}}:{{#> twice}}{{tick}}{{/twice}}",
        &(),
        "skip:0/1",
    );
}
