//! Templating utilities for rendering agent context from campaign views
//!
//! - Campaign views that can be printed as documents, for use
//!   as structured agent context.
//!
use std::collections::HashMap;
use std::sync::Arc;

use myte_core::campaign::Campaign;
use myte_core::document::Document;
use myte_core::manifest;
use tera::Tera;

use crate::round::RoundState;

/// Create a new tera instance, providing view functions using [`RoundState`] as data source.
/// The instance is fresh for the duration of the engine prompting round.
pub fn create_tera_instance(templates: &Templates, state: &RoundState) -> tera::TeraResult<Tera> {
    let mut tera = Tera::new();
    tera.register_function("campaign", render_campaign_view(manifest::campaign, state));

    // Templates need function references etc to exist in the tera instance first.
    templates.register_all(&mut tera)?;
    Ok(tera)
}

/// Create a new [`tera::Context`] object from current round state.
/// Tera context is serialized, so the context is only fresh for the duration of a single agent
/// prompt, where it is used to render preamble + context docs.
pub fn create_tera_context(state: &RoundState) -> tera::Context {
    // Always insert full campaign JSON for use in templates.
    // This allows templates to look up any field in the JSON output;
    // simple templating does not need to make use of the campaign view machinery.
    state.with_campaign(|c| {
        let mut tera_cx = tera::Context::new();
        tera_cx.insert("campaign", c);
        tera_cx
    })
}

/// Holder of raw template contents loaded by the engine.
/// The template strings are stored as [`Arc<str>`] so that cloning the [`Templates`] object is cheap.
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

/// Trait implemented for "views" of the campaign used for creating markdown text for agent context and tool results.
pub trait CampaignView {
    /// Create a [`Document`] using data borrowed from the campaign.
    fn campaign_view<'a>(&'a self, campaign: &'a Campaign) -> Document<'a>;
}

impl<F> CampaignView for F
where
    F: for<'a> Fn(&'a Campaign) -> Document<'a>,
{
    fn campaign_view<'a>(&'a self, campaign: &'a Campaign) -> Document<'a> {
        self(campaign)
    }
}

/// Produce and print a campaign view as markdown using a shared [`RoundState`].
fn render_campaign_view<V>(view: V, state: &RoundState) -> impl tera::Function<String>
where
    V: CampaignView + Send + Sync + 'static,
{
    let state = state.clone();
    move |_, _: &tera::State| {
        state.with_campaign(|campaign| view.campaign_view(campaign).render_markdown())
    }
}
