//! Templating utilities for rendering agent context from campaign views
//!
//! - Campaign views that can be printed as documents, for use
//!   as structured agent context.
//!
use std::sync::Arc;

use myte_core::brief::Brief;
use myte_core::campaign::{Campaign, Label};
use myte_core::table::Table;
use serde::Deserialize;
use tera::Tera;
use ts_rs::TS;

use crate::document::{Document, Print};
use crate::round::RoundState;

pub fn create_tera_context(_state: &RoundState) -> tera::Context {
    tera::Context::new()
    // state.with_campaign(|c| {
    //     let mut tera_cx = tera::Context::new();
    //     tera_cx.insert("campaign", c);
    //     tera_cx
    // })
}

pub fn create_tera_instance() -> Tera {
    // Put config etc here.
    Tera::new()
}

/// Prepare for an agent loop round by registering functions that make use of the shared round state.
pub fn prepare_round(tera: &Tera, state: &RoundState) -> Arc<Tera> {
    let mut tera = tera.clone();
    tera.register_function("manifest", render(campaign_manifest, state));
    Arc::new(tera)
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
