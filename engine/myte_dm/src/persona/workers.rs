use myte_core::{graph, lore};

use crate::persona::{Persona, TemplateRef};

pub fn worldsmith() -> Persona {
    Persona::new(
        "Worldsmith",
        "Worldbuilding expert. Forges lore entries and links them together",
        TemplateRef::from("preamble/worldsmith.md"),
    )
    .with_doc(TemplateRef::from("docs/engine.md"))
    .with_doc(TemplateRef::from("docs/campaign.md"))
    .with_doc(TemplateRef::from("docs/workers.md"))
    .with_cmd_group(lore::commands)
    .with_cmd_group(graph::commands)
}

pub fn director() -> Persona {
    todo!()
}

pub fn judge() -> Persona {
    todo!()
}

pub fn porter() -> Persona {
    todo!()
}

pub fn storywriter() -> Persona {
    todo!()
}

pub fn timekeeper() -> Persona {
    todo!()
}

pub fn insight() -> Persona {
    // Meh idea: tool available to other workers or something,
    // used to go deeper when needed.
    Persona::new(
        "Insight",
        "Deep dive into lore and come up with an insight from beyond.",
        TemplateRef::from("preamble/worldsmith.md"),
    )
    .with_doc(TemplateRef::from("docs/engine.md"))
    .with_doc(TemplateRef::from("docs/campaign.md"))
}
