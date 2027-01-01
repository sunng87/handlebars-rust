use handlebars::Handlebars;
use handlebars::testing::TestHandlebars;
use serde_json::json;

#[test]
fn test_partial_with_blocks() {
    let hbs = Handlebars::new();

    let data = json!({
        "a": [
            {"b": 1},
            {"b": 2},
        ],
    });

    let template = "{{#*inline \"test\"}}{{b}};{{/inline}}{{#each a as |z|}}{{> test z}}{{/each}}";
    hbs.assert_render_template(template, &data, "1;2;");
}

#[test]
fn test_root_with_blocks() {
    let hbs = Handlebars::new();

    let data = json!({
        "a": [
            {"b": 1},
            {"b": 2},
        ],
        "b": 3,
    });

    let template =
        "{{#*inline \"test\"}}{{b}}:{{@root.b}};{{/inline}}{{#each a}}{{> test}}{{/each}}";
    hbs.assert_render_template(template, &data, "1:3;2:3;");
}

#[test]
fn test_singular_and_pair_block_params() {
    let hbs = Handlebars::new();

    let data = json!([
        {"value": 11},
        {"value": 22},
    ]);

    let template = "{{#each this as |b index|}}{{b.value}}{{#each this as |value key|}}:{{key}},{{/each}}{{/each}}";
    hbs.assert_render_template(template, &data, "11:value,22:value,");
}

#[test]
fn test_nested_each() {
    let hbs = Handlebars::new();

    let data = json!({
        "classes": [
            {
                "methods": [
                    {"id": 1},
                    {"id": 2}
                ]
            },
            {
                "methods": [
                    {"id": 3},
                    {"id": 4}
                ]
            },
        ],
    });

    let template = "{{#each classes as |class|}}{{#each class.methods as |method|}}{{method.id}};{{/each}}{{/each}}";
    hbs.assert_render_template(template, &data, "1;2;3;4;");
}

#[test]
fn test_referencing_block_param_from_upper_scope() {
    let hbs = Handlebars::new();

    let data = json!({
        "classes": [
            {
                "methods": [
                    {"id": 1},
                    {"id": 2}
                ],
                "private": false
            },
            {
                "methods": [
                    {"id": 3},
                    {"id": 4}
                ],
                "private": true
            },
        ],
    });

    let template = "{{#each classes as |class|}}{{#each class.methods as |method|}}{{class.private}}|{{method.id}};{{/each}}{{/each}}";
    hbs.assert_render_template(template, &data, "false|1;false|2;true|3;true|4;");
}

#[test]
fn nested_path_lookup() {
    let input = r"
{{#each bar as |x|}}
{{#each ../foo as |y|}}
{{../../foo.0}}: {{x}}
{{/each}}
{{/each}}
";
    let output = "
42: 1
42: 2
42: 3
";
    let hbs = Handlebars::new();

    hbs.assert_render_template(input, &json!({"foo": [42], "bar": [1,2,3]}), output);
}

#[test]
fn test_explicit_path_is_not_shadowed_by_block_param() {
    let hbs = Handlebars::new();
    let data = json!({
        "name": "root",
        "users": [{"name": "Ann"}, {"name": "Bob"}],
        "tags": ["x", "y"],
    });

    // `./`, `this.` and `../` always look at the context
    assert_eq!(
        hbs.render_template(
            "{{#each users as |name|}}{{name.name}} {{this.name}} {{this/name}} {{./name}} {{../name}};{{/each}}",
            &data
        )
        .unwrap(),
        "Ann Ann Ann Ann root;Bob Bob Bob Bob root;"
    );
    // the same when the block param holds a value instead of a path
    assert_eq!(
        hbs.render_template(
            "{{#each (lookup this \"tags\") as |name|}}{{name}} {{../name}};{{/each}}",
            &data
        )
        .unwrap(),
        "x root;y root;"
    );
    // hash arguments of a partial are part of its context
    assert_eq!(
        hbs.render_template(
            "{{#*inline \"p\"}}{{./x}}{{this.x}}{{#each tags}}{{../x}}{{/each}}{{/inline}}{{> p x=1}}",
            &data
        )
        .unwrap(),
        "1111"
    );
    // `./` in front of a local variable is still accepted
    assert_eq!(
        hbs.render_template(
            "{{#each tags}}{{./@index}}{{lookup ./@root \"name\"}};{{/each}}",
            &data
        )
        .unwrap(),
        "0root;1root;"
    );
}

#[test]
fn test_explicit_current_path_is_not_looked_up_recursively() {
    let mut hbs = Handlebars::new();
    hbs.set_recursive_lookup(true);

    assert_eq!(
        hbs.render_template(
            "{{#with a}}{{x}},{{./x}},{{this.x}},{{./y}}{{/with}}",
            &json!({"x": "outer", "a": {"y": "inner"}})
        )
        .unwrap(),
        "outer,,,inner"
    );
}

#[test]
fn test_parent_path_does_not_fall_back_to_block_param() {
    let mut hbs = Handlebars::new();
    let data = json!({"users": [{"name": "Ann"}], "tags": ["x"]});

    // the parent context has no such value, so there is nothing to render
    for template in [
        "{{#each users as |user|}}{{user.name}}[{{../user}}{{../user.name}}]{{/each}}",
        "{{#each users as |user|}}{{#with this}}{{user.name}}[{{../user.name}}]{{/with}}{{/each}}",
        "{{#each users as |user i|}}{{user.name}}[{{../i}}]{{/each}}",
        // the block param holds a value instead of a path
        "{{#each (lookup this \"users\") as |user|}}{{user.name}}[{{../user.name}}]{{/each}}",
    ] {
        assert_eq!(
            hbs.render_template(template, &data).unwrap(),
            "Ann[]",
            "{template}"
        );
    }

    hbs.set_strict_mode(true);
    assert!(
        hbs.render_template("{{#each tags as |tag|}}{{../tag}}{{/each}}", &data)
            .is_err()
    );
}
