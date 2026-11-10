//! The tools that personas hand to their agents: campaign commands ([`CmdTool`]),
//! session tools ([`CheckpointTool`], [`ChoicesTool`], [`ProposeTool`], [`EndTurnTool`],
//! [`KnifeTool`]) and worker agents ([`worker_tool`]).

mod checkpoint;
mod choices;
mod cmd;
mod knife;
mod propose;
mod turn;
mod worker;

use std::sync::Arc;

#[cfg(test)]
pub(crate) use checkpoint::CHECKPOINT_RESULT;
pub use checkpoint::{CheckpointMode, CheckpointTool, CheckpointToolArgs, play_blocker};
pub use checkpoint::{Debug as DebugMode, Edit as EditMode, Play as PlayMode};
#[cfg(test)]
pub(crate) use choices::CHOICES_RESULT;
pub use choices::{ChoicesTool, ChoicesToolArgs};
pub use cmd::{CmdTool, CmdToolEnv, cmd_stamp, find_cmd_stamp};
pub use knife::{KNIFE_CAP, KnifeTool, KnifeToolArgs};
pub use propose::{ProposeTool, ProposeToolArgs};
pub use turn::{EndTurnTool, EndTurnToolArgs};
pub use worker::{WorkerId, WorkerToolArgs, worker_tool};

use crate::event::{CallBook, EventSink};
use crate::extra::ExtraContext;
use crate::round::{AgentFactory, RoundLedger, RoundState};

/// Only master personas get session tools, see
/// [`Persona::session_tools`](crate::persona::Persona::session_tools).
#[derive(Clone)]
pub struct SessionToolEnv {
    state: RoundState,
    /// Runs the campaign commands of a session tool through the command path.
    cmd: CmdToolEnv,
    /// The extra context of the round, see [`crate::extra`].
    extra: Option<Arc<ExtraContext>>,
    /// The name of the master persona that owns the session tools.
    persona: &'static str,
}

impl SessionToolEnv {
    pub(crate) fn new(
        state: RoundState,
        cmd: CmdToolEnv,
        extra: Option<Arc<ExtraContext>>,
        persona: &'static str,
    ) -> Self {
        Self {
            state,
            cmd,
            extra,
            persona,
        }
    }
}

/// Tool result text of a session tool, which tells the agent what it set,
/// and when it replaced its earlier op.
fn set_op_result(result: &str, replaced: bool) -> String {
    if replaced {
        format!("{result} {REPLACED_NOTE}")
    } else {
        result.to_string()
    }
}

pub(crate) const REPLACED_NOTE: &str = "This op replaced your earlier session op.";

const SESSION_TOOLS_NOTE: &str = "One session op per round: this replaces an op you set earlier in the round. The op applies only when the round completes: a failed round drops it, and you can set it again in the recovery round.";

/// What the tools of one agent share. Each worker gets a child env, see [`AgentToolEnv::child_env`].
#[derive(Clone)]
pub struct AgentToolEnv {
    pub worker_id: Option<WorkerId>,
    pub sink: EventSink,
    pub factory: AgentFactory,
    pub ledger: RoundLedger,
    /// The tool calls of the agent that this env belongs to. Its stream mapper uses them.
    pub calls: CallBook,
}

impl AgentToolEnv {
    pub fn cmd_env(&self) -> CmdToolEnv {
        CmdToolEnv {
            worker_id: self.worker_id.clone(),
            sink: self.sink.clone(),
            state: self.factory.state().clone(),
            ledger: self.ledger.clone(),
        }
    }

    pub fn session_env(&self, persona: &'static str) -> SessionToolEnv {
        SessionToolEnv::new(
            self.factory.state().clone(),
            self.cmd_env(),
            self.factory.extra().cloned(),
            persona,
        )
    }

    pub fn child_env(&self, id: &WorkerId) -> Self {
        Self {
            worker_id: Some(id.clone()),
            sink: self.sink.clone(),
            factory: self.factory.clone(),
            ledger: self.ledger.clone(),
            calls: CallBook::default(),
        }
    }
}
