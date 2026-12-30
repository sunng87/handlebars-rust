use std::io::{Error as IOError, Write};
use std::string::FromUtf8Error;

use crate::contextual::HtmlState;

/// The Output API.
///
/// Handlebars uses this trait to define rendered output.
pub trait Output {
    fn write(&mut self, seg: &str) -> Result<(), IOError>;

    /// Designed to be used with `write!` macro.
    /// for backward compatibility and to avoid breakage the default implementation
    /// uses `format!` this may be not what you want.
    fn write_fmt(&mut self, args: std::fmt::Arguments<'_>) -> Result<(), IOError> {
        // Check if there is nothing to format to avoid allocation on case like
        // write!(out, "hey")?;
        if let Some(content) = args.as_str() {
            self.write(content)
        } else {
            self.write(&std::fmt::format(args))
        }
    }

    /// The position in the HTML document after the last write, for contextual escaping. `start` is the
    /// position before the first write. `None` if this output does not know its position.
    #[doc(hidden)]
    fn html_state(&mut self, _start: &HtmlState) -> Option<&HtmlState> {
        None
    }
}

pub struct WriteOutput<W: Write> {
    write: W,
}

impl<W: Write> Output for WriteOutput<W> {
    fn write(&mut self, seg: &str) -> Result<(), IOError> {
        self.write.write_all(seg.as_bytes())
    }

    fn write_fmt(&mut self, args: std::fmt::Arguments<'_>) -> Result<(), IOError> {
        self.write.write_fmt(args)
    }
}

impl<W: Write> WriteOutput<W> {
    pub fn new(write: W) -> WriteOutput<W> {
        WriteOutput { write }
    }
}

/// The output of a whole template with contextual escaping
pub(crate) struct HtmlOutput<'a> {
    out: &'a mut dyn Output,
    state: HtmlState,
}

impl<'a> HtmlOutput<'a> {
    pub(crate) fn new(out: &'a mut dyn Output) -> HtmlOutput<'a> {
        HtmlOutput {
            out,
            state: HtmlState::default(),
        }
    }
}

impl Output for HtmlOutput<'_> {
    fn write(&mut self, seg: &str) -> Result<(), IOError> {
        self.state.advance(seg);
        self.out.write(seg)
    }

    fn html_state(&mut self, _start: &HtmlState) -> Option<&HtmlState> {
        Some(&self.state)
    }
}

pub struct StringOutput {
    buf: String,
    /// The position after the first bytes of `buf`, and their number
    html_state: Option<(HtmlState, usize)>,
}

impl Output for StringOutput {
    fn write(&mut self, seg: &str) -> Result<(), IOError> {
        self.buf.push_str(seg);
        Ok(())
    }

    fn write_fmt(&mut self, args: std::fmt::Arguments<'_>) -> Result<(), IOError> {
        std::fmt::Write::write_fmt(&mut self.buf, args).map_err(IOError::other)
    }

    fn html_state(&mut self, start: &HtmlState) -> Option<&HtmlState> {
        let (state, len) = self.html_state.get_or_insert_with(|| (start.clone(), 0));
        state.advance(&self.buf[*len..]);
        *len = self.buf.len();
        Some(state)
    }
}

impl StringOutput {
    pub fn new() -> StringOutput {
        StringOutput {
            buf: String::with_capacity(8 * 1024),
            html_state: None,
        }
    }

    pub fn into_string(self) -> Result<String, FromUtf8Error> {
        Ok(self.buf)
    }
}

impl Default for StringOutput {
    fn default() -> Self {
        StringOutput::new()
    }
}
