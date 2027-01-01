use crate::context::Context;
use crate::helpers::{HelperDef, HelperResult};
use crate::output::Output;
use crate::registry::Registry;
use crate::render::{Helper, RenderContext, Renderable};

#[derive(Clone, Copy)]
pub struct RawHelper;

impl HelperDef for RawHelper {
    fn call<'reg: 'rc, 'rc>(
        &self,
        h: &Helper<'rc>,
        r: &'reg Registry<'reg>,
        ctx: &'rc Context,
        rc: &mut RenderContext<'reg, 'rc>,
        out: &mut dyn Output,
    ) -> HelperResult {
        let tpl = h.template();
        if let Some(t) = tpl {
            t.render(r, ctx, rc, out)
        } else {
            Ok(())
        }
    }
}

pub static RAW_HELPER: RawHelper = RawHelper;

#[cfg(test)]
mod test {
    use crate::registry::Registry;

    #[test]
    fn test_raw_block_preserves_backslashes() {
        let handlebars = Registry::new();

        let r = handlebars.render_template(
            r"{{{{raw}}}}plain \{{escaped}} and \\{{escaped}}{{{{/raw}}}}",
            &(),
        );
        assert_eq!(r.ok().unwrap(), r"plain \{{escaped}} and \\{{escaped}}");

        // four braces need the backslash, because they would end the block
        let r = handlebars.render_template(r"{{{{raw}}}}a \{{{{b}}}}{{{{/raw}}}}", &());
        assert_eq!(r.ok().unwrap(), "a {{{{b}}}}");
    }

    #[test]
    fn test_raw_helper() {
        let mut handlebars = Registry::new();
        assert!(
            handlebars
                .register_template_string("t0", "a{{{{raw}}}}{{content}}{{else}}hello{{{{/raw}}}}")
                .is_ok()
        );

        let r = handlebars.render("t0", &());
        assert_eq!(r.ok().unwrap(), "a{{content}}{{else}}hello");
    }

    #[test]
    fn test_nested_raw_block() {
        let handlebars = Registry::new();

        // raw blocks nested in raw block content are kept as text, like handlebars.js
        for (template, expected) in [
            (
                "{{{{raw}}}} {{{{b}}}} {{{{/b}}}} {{{{/raw}}}}",
                " {{{{b}}}} {{{{/b}}}} ",
            ),
            (
                "{{{{raw}}}} {{{{raw}}}} {{{{/raw}}}} {{{{/raw}}}}",
                " {{{{raw}}}} {{{{/raw}}}} ",
            ),
            (
                "{{{{raw}}}}{{{{a}}}}{{{{b c}}}}{{x}}{{{{/b}}}}{{{{/a}}}}{{{{/raw}}}}",
                "{{{{a}}}}{{{{b c}}}}{{x}}{{{{/b}}}}{{{{/a}}}}",
            ),
        ] {
            assert_eq!(handlebars.render_template(template, &()).unwrap(), expected);
        }

        // a nested raw block left open, or closers in the wrong order, are errors
        for template in [
            "{{{{raw}}}} {{{{b}}}} {{{{/raw}}}}",
            "{{{{raw}}}} {{{{b}}}} {{{{/raw}}}} {{{{/b}}}}",
        ] {
            assert!(handlebars.render_template(template, &()).is_err());
        }
    }
}
