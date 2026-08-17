use crate::lore::naming::Name;

/// This is a lore.
/// Acts as a junction point of types and behaviour to drive the use of a single lore category in the lorebook.
pub trait Lore {
    // Hard coding plurality into the engine is kinda useful. As long as we is english

    /// Name of the lore category for labels etc.
    const NAME: &str;
    /// Name of the lore category in plural for listings etc.
    const NAME_PLURAL: &str;

    /// Returns the name of the category this item belongs to, for display.
    fn category_name(plural: bool, title_case: bool) -> String {
        let mut s = if plural {
            Self::NAME_PLURAL
        } else {
            Self::NAME
        }
        .to_string();

        if title_case && let Some(c) = s.get_mut(0..1) {
            c.make_ascii_uppercase();
        }

        s
    }

    fn name(&self) -> &Name;
    fn name_mut(&mut self) -> &mut Name;

    /// Produce a text label for this lore entry.
    fn label(&self) -> String {
        self.name().to_string()
    }

    // TODO: Produce str refs of all search-able text for querying
}

/// Dyn-compatible surface for any kind of lore item, useful in query listings etc.
pub trait LoreDyn {
    fn category(&self, plural: bool, title_case: bool) -> String;
    fn label(&self) -> String;
}

impl<T: Lore> LoreDyn for T {
    fn category(&self, plural: bool, title_case: bool) -> String {
        <T as Lore>::category_name(plural, title_case)
    }

    fn label(&self) -> String {
        Lore::label(self)
    }
}
