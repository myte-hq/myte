//! Tera setup for agent context. Templates call campaign views as tera functions,
//! and read the raw campaign JSON from the tera context.

use std::collections::HashMap;
use std::sync::Arc;

use myte_core::document::Document;
use myte_core::view::{self, CampaignView};
use tera::Tera;

use crate::round::RoundState;

/// Create a new tera instance, providing view functions using [`RoundState`] as data source.
/// The instance is fresh for the duration of the harness prompting round.
pub fn create_tera_instance(templates: &Templates, state: &RoundState) -> tera::TeraResult<Tera> {
    let mut tera = Tera::new();
    tera.register_function("brief", render_campaign_view(view::brief, state));
    tera.register_function("stats", render_campaign_view(view::stats, state));
    tera.register_function(
        "house_rules",
        render_campaign_view(view::house_rules, state),
    );

    // Templates need function references etc to exist in the tera instance first.
    templates.register_all(&mut tera)?;
    Ok(tera)
}

/// Create a new [`tera::Context`] object from current round state.
/// Tera context is serialized, so the context is only fresh for the duration of a single agent
/// prompt, where it is used to render preamble + context docs.
pub fn create_tera_context(state: &RoundState) -> tera::Context {
    // Simple templates read campaign fields directly, with no campaign view.
    state.with_campaign(|c| {
        let mut tera_cx = tera::Context::new();
        tera_cx.insert("campaign", c);
        tera_cx
    })
}

/// Raw template sources. Each round compiles them into a fresh tera instance,
/// since the view functions capture the [`RoundState`] of the round.
#[derive(Clone)]
pub struct Templates(HashMap<String, Arc<str>>);

impl Templates {
    pub fn new() -> Self {
        Self(HashMap::new())
    }

    pub fn insert(&mut self, name: &str, content: &str) {
        self.0.insert(name.to_string(), Arc::from(content));
    }

    pub fn list_names(&self) -> impl Iterator<Item = &str> {
        self.0.keys().map(|s| s.as_str())
    }

    pub fn register_all(&self, tera: &mut Tera) -> tera::TeraResult<()> {
        for (name, content) in &self.0 {
            tera.add_raw_template(name, content)?;
        }
        Ok(())
    }
}

impl Default for Templates {
    fn default() -> Self {
        Self::new()
    }
}

/// Produce and print a campaign view as markdown using a shared [`RoundState`].
fn render_campaign_view<V>(view: V, state: &RoundState) -> impl tera::Function<String>
where
    V: CampaignView + Send + Sync + 'static,
{
    let state = state.clone();
    move |_, _: &tera::State| {
        // Depth 1: root sections become ## headers, under the # header of the template.
        state.with_campaign(|campaign| {
            let mut doc = Document::new();
            view.campaign_view(campaign, &mut doc);
            doc.render_markdown(1)
        })
    }
}
