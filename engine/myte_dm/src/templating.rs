//! Tera setup for agent context. Templates call campaign views as tera functions,
//! and read two values from the tera context:
//!
//! - `campaign`: the raw campaign JSON, as the agent starts.
//! - `mode`: the game mode of the round, `edit` or `play`.
//! - `session`: the session JSON of the [`PromptInput`],
//!   the same for each agent of the round. `null` when the session owner sends none.
//! - `extra`: the size and the outline of the extra context, see
//!   [`ExtraSummary`](crate::extra::ExtraSummary). `null` when the round has none.
//! - `table`: the [`TableView`](crate::table::TableView) of the round. `null` when the
//!   backend sends none. Only a play round has an active slot.
//!
//! `scene_view(dm=false, omniscient=false)` renders the [scene view](myte_core::view::scene)
//! for the active slot of the table: a seat slot sees as its character, the World slot and a
//! round with no slot see all. `dm` adds the Dungeon Master section, `omniscient` sees all.

use std::collections::HashMap;
use std::sync::Arc;

use myte_core::document::Document;
use myte_core::sight::Viewer;
use myte_core::view::scene::{SceneLens, scene_view};
use myte_core::view::{self, CampaignView};
use tera::Tera;

use crate::extra::ExtraContext;
use crate::prompt::PromptInput;
use crate::round::RoundState;

/// Create a new tera instance, providing view functions using [`RoundState`] as data source.
/// The instance is fresh for the duration of the harness prompting round.
pub fn create_tera_instance(templates: &Templates, state: &RoundState) -> tera::TeraResult<Tera> {
    let mut tera = Tera::new();
    tera.register_function("brief", render_campaign_view(view::brief, state));
    tera.register_function("clock", render_campaign_view(view::clock, state));
    tera.register_function("stats", render_campaign_view(view::stats, state));
    tera.register_function("metadata", render_campaign_view(view::metadata, state));
    tera.register_function(
        "house_rules",
        render_campaign_view(view::house_rules, state),
    );

    tera.register_function(
        "play_readiness",
        render_campaign_view(view::play_readiness, state),
    );
    tera.register_function("scene_view", render_scene_view(state));

    // Templates need function references etc to exist in the tera instance first.
    templates.register_all(&mut tera)?;
    Ok(tera)
}

/// Create the [`tera::Context`] that all agents of a round share: the game mode,
/// the session JSON of the input and the summary of its extra context.
pub fn create_round_context(input: &PromptInput, extra: Option<&ExtraContext>) -> tera::Context {
    let mut tera_cx = tera::Context::new();
    tera_cx.insert("mode", &input.mode);
    tera_cx.insert("session", &input.session);
    tera_cx.insert("extra", &extra.map(ExtraContext::summary));
    tera_cx.insert("table", &input.table);
    tera_cx
}

/// Create the [`tera::Context`] of one agent: the round context plus the current campaign.
/// Tera context is serialized, so the context is only fresh for the duration of a single agent
/// prompt, where it is used to render preamble + context docs.
pub fn create_tera_context(round_cx: &tera::Context, state: &RoundState) -> tera::Context {
    // Simple templates read campaign fields directly, with no campaign view.
    state.with_campaign(|c| {
        let mut tera_cx = round_cx.clone();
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

/// Return a Tera function that can produce and print a [`CampaignView`] as markdown using a shared [`RoundState`].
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

/// The tera function `scene_view`, see the [module docs](self).
fn render_scene_view(state: &RoundState) -> impl tera::Function<tera::TeraResult<String>> {
    let state = state.clone();
    move |args: tera::Kwargs, _: &tera::State| {
        let flag = |name: &str| -> tera::TeraResult<bool> {
            Ok(args.get::<bool>(name)?.unwrap_or(false))
        };
        let dm = flag("dm")?;
        let omniscient = flag("omniscient")?;
        let table = state.table();
        Ok(state.with_campaign(|campaign| {
            let slot = table.as_ref().and_then(|t| t.active.as_ref());
            let viewer = match slot.and_then(|s| s.character()) {
                Some(character) if !omniscient => Viewer::Character(character.clone()),
                _ => Viewer::Omniscient,
            };
            let heading = (table.as_ref().zip(slot)).map(|(t, slot)| {
                let next = crate::table::next_slot(t, campaign);
                format!("{} · next: {}", slot.label(campaign), next.label(campaign))
            });
            let lens = SceneLens {
                viewer,
                dm,
                seats: table.as_ref().map(|t| t.seats()),
                heading,
            };
            scene_view(campaign, &lens)
        }))
    }
}
