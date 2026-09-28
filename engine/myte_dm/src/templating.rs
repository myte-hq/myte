//! Templating utilities for rendering agent context from campaign views
//!
//! - Campaign views that can be printed as documents, for use
//!   as structured agent context.
//!
use std::collections::HashMap;
use std::sync::Arc;

use myte_core::brief::Brief;
use myte_core::campaign::{Campaign, Label};
use myte_core::table::Table;
use tera::Tera;
use ts_rs::TS;

use crate::document::{Document, Print};
use crate::round::RoundState;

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

/// Create a new tera instance, providing view functions using [`RoundState`] as data source.
/// The instance is fresh for the duration of the engine prompting round.
pub fn create_tera_instance(templates: &Templates, state: &RoundState) -> tera::TeraResult<Tera> {
    let mut tera = Tera::new();
    tera.register_function("manifest", render(campaign_manifest, state));

    // Templates need function references etc to exist in the tera instance first.
    templates.register_all(&mut tera)?;
    Ok(tera)
}

/// Produce and print a campaign view as markdown using a shared [`RoundState`].
fn render<V>(view: V, state: &RoundState) -> impl tera::Function<String>
where
    V: CampaignView + Send + Sync + 'static,
{
    let state = state.clone();
    move |_, _: &tera::State| {
        state.with_campaign(|campaign| view.campaign_view(campaign).render_markdown())
        // let campaign_value = state
        //     .get::<tera::Value>("campaign")?
        //     .ok_or_else(|| tera::Error::message("missing campaign"))?;
        //
        // let campaign = Campaign::deserialize(&campaign_value)
        //     .map_err(|err| tera::Error::message(err.to_string()))?;
        //
        // Ok(view.campaign_view(&campaign).render_markdown())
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

pub fn campaign_manifest<'a>(c: &'a Campaign) -> Document<'a> {
    let mut doc = Document::new("Campaign manifest");
    doc.section("Brief");
    doc.print(&c.brief);

    doc.section("House Rules");
    doc.pairs(
        c.rules
            .iter()
            .map(|(_, rule)| (rule.name.as_str(), rule.summary.as_str())),
    );
    doc
}

impl Print for Brief {
    fn print<'a>(&'a self, doc: &mut Document<'a>) {
        doc.pairs(vec![
            ("Premise".into(), self.premise.label()),
            ("Genre".into(), self.genre.label()),
            ("Voice".into(), self.voice.label()),
        ]);
    }
}

impl<T: TS + Print> Print for Table<T> {
    fn print<'a>(&'a self, doc: &mut Document<'a>) {
        for (id, entry) in self.iter() {
            doc.section(id.as_str());
            entry.print(doc)
        }
    }
}
