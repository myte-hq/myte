use std::borrow::Cow;

/// Target line width for in-engine formatting.
/// Mostly improves legibility in agent context (and thus output), and command messages etc.
/// Also the hard cap for [`LineField`] input, enforced by validation.
pub(crate) const LINE_WIDTH: usize = 80;

/// Types that can produce a short display label.
/// Used for user-facing and agent-facing text, for example in
/// [`EditReport`](crate::crud::EditReport).
pub trait Label {
    /// Produce a full text label for this type.
    fn label(&self) -> Cow<'_, str>;

    /// Produce a label truncated to fit on one line.
    fn short_label(&self) -> Cow<'_, str> {
        let width = LINE_WIDTH;
        match self.label() {
            Cow::Borrowed(s) => unicode_ellipsis::truncate_str(s, width),
            Cow::Owned(s) => match unicode_ellipsis::truncate_str(&s, width) {
                Cow::Borrowed(_) => Cow::Owned(s),
                Cow::Owned(t) => Cow::Owned(t),
            },
        }
    }
}

impl<T: Label + ?Sized> Label for &T {
    fn label(&self) -> Cow<'_, str> {
        (**self).label()
    }
}

pub const NONE: &str = "<none>";
impl<T: Label> Label for Option<T> {
    fn label(&self) -> Cow<'_, str> {
        match self {
            Some(val) => val.label(),
            None => NONE.into(),
        }
    }
}

/// Capacity to match a case-insensitive substring search.
///
/// The `needle` argument must already be lowercase.
/// [`Search`](crate::search::Search) lowercases the needle once, so implementors only lowercase their own text.
pub trait Mentions {
    /// Returns `true` if `needle` is a substring of any text in `self`.
    fn mentions(&self, needle: &str) -> bool;
}

impl Mentions for str {
    fn mentions(&self, needle: &str) -> bool {
        self.to_lowercase().contains(needle)
    }
}

impl Mentions for String {
    fn mentions(&self, needle: &str) -> bool {
        self.as_str().mentions(needle)
    }
}

impl<T: Mentions> Mentions for Option<T> {
    fn mentions(&self, needle: &str) -> bool {
        self.as_ref().is_some_and(|t| t.mentions(needle))
    }
}
