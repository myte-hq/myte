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
        let (result, record) = self.env.state.invoke_command(
            &self.inner,
            args,
            self.env.worker_id.clone(),
            |output, record| {
                let mut doc = Document::new();
                doc.section(cmd_result_header(record), |doc| {
                    doc.print(output);
                });
                doc.render_markdown(0)
            },
        );

        let result = result.map_err(|error| {
            let mut doc = Document::new();
            doc.section(cmd_result_header(&record), |doc| {
                doc.paragraph(error.to_string());
            });
            ToolExecutionError::other(error.to_string())
                .with_model_feedback(doc.render_markdown(0))
                .with_source(error)
        });

        let sink = &self.env.sink;
        self.env
            .ledger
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
