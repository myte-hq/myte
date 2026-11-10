use myte_core::campaign::clock::{AdvanceClock, TimeSpan};
use myte_core::command::Command;
use myte_core::document::Document;
use rig::tool::{Tool, ToolContext, ToolExecutionError};

use super::WorkerId;
use crate::event::EventSink;
use crate::round::{CommandRecord, RoundLedger, RoundState};

#[derive(Clone)]
pub struct CmdToolEnv {
    pub(super) worker_id: Option<WorkerId>,
    pub(super) sink: EventSink,
    pub(super) state: RoundState,
    pub(super) ledger: RoundLedger,
}

/// Adapter that exposes a campaign [`Command`] as a `rig` tool.
///
/// Commands are added to personas with [`Persona::with_cmd`](crate::persona::Persona::with_cmd).
pub struct CmdTool<T> {
    inner: T,
    env: CmdToolEnv,
}

impl<T> CmdTool<T> {
    pub fn new(cmd: T, env: &CmdToolEnv) -> Self {
        Self {
            inner: cmd,
            env: env.clone(),
        }
    }
}

impl<T: Command> Tool for CmdTool<T> {
    const NAME: &'static str = T::CMD_NAME;

    type Output = String;
    type Error = ToolExecutionError;
    type Args = T::Args;

    fn description(&self) -> String {
        self.inner.description()
    }

    fn parameters(&self) -> serde_json::Value {
        self.inner.parameters().into()
    }

    async fn call(
        &self,
        _context: &mut ToolContext,
        args: Self::Args,
    ) -> Result<Self::Output, Self::Error> {
        self.env.run_with(&self.inner, args, true)
    }
}

impl CmdToolEnv {
    /// An env for the master agent of a round with no ledger of its own and no stream.
    #[cfg(test)]
    pub(crate) fn detached(state: RoundState) -> Self {
        Self {
            worker_id: None,
            sink: EventSink::mute(),
            state,
            ledger: RoundLedger::new(),
        }
    }

    /// The viewer of the lookup commands of the round, see
    /// [`PlayFacts::lookup`](crate::round::PlayFacts::lookup).
    pub fn lookup_viewer(&self) -> myte_core::sight::Viewer {
        self.state.play().lookup
    }

    /// Run a command for the agent of this env: record it in the ledger, send its event, and
    /// return its tool result. Session tools that write the campaign use this path too, so
    /// their changes show in the command log.
    pub fn run<T: Command>(&self, cmd: &T, args: T::Args) -> Result<String, ToolExecutionError> {
        self.run_with(cmd, args, false)
    }

    /// [`CmdToolEnv::run`]. With `note`, an `advance_clock` result warns when the round
    /// advanced the clock already.
    fn run_with<T: Command>(
        &self,
        cmd: &T,
        args: T::Args,
        note: bool,
    ) -> Result<String, ToolExecutionError> {
        let advanced = if note { self.state.clock_advance() } else { 0 };
        let (result, record) =
            self.state
                .invoke_command(cmd, args, self.worker_id.clone(), |output, record| {
                    let mut doc = Document::new();
                    doc.section(cmd_result_header(record), |doc| {
                        doc.print(output);
                        if T::CMD_NAME == AdvanceClock::CMD_NAME && advanced > 0 {
                            doc.paragraph(format!(
                                "Note: other commands of this round advanced the clock by {} already. \
                                 Check that this advance does not count the same time twice.",
                                TimeSpan::from_seconds(advanced)
                            ));
                        }
                    });
                    doc.render_markdown(0)
                });

        let result = result.map_err(|error| {
            let mut doc = Document::new();
            doc.section(cmd_result_header(&record), |doc| {
                doc.paragraph(error.to_string());
            });
            ToolExecutionError::other(error.to_string())
                .with_model_feedback(doc.render_markdown(0))
                .with_source(error)
        });

        let sink = &self.sink;
        self.ledger
            .record_command(record.clone(), || sink.command(record));

        result
    }
}

/// Header of a command tool result, shared by success and failure.
fn cmd_result_header(record: &CommandRecord) -> String {
    format!(
        "{0} {1} {2}",
        record.icon,
        record.summary,
        cmd_stamp(&record.cmd_id)
    )
}

/// The text before the command ID in a stamp.
const STAMP_MARK: &str = "· ⌁";

/// The mark of a command in its tool result text.
///
/// The timeline joins a command event to its tool-call block by reading this
/// mark back with [`find_cmd_stamp`], so both sides must use these functions.
pub fn cmd_stamp(cmd_id: &str) -> String {
    format!("{STAMP_MARK}{cmd_id}")
}

/// The command ID of the first [`cmd_stamp`] in `text`. `None` when `text` has no stamp.
pub fn find_cmd_stamp(text: &str) -> Option<&str> {
    let (_, rest) = text.split_once(STAMP_MARK)?;
    rest.split_whitespace().next()
}
