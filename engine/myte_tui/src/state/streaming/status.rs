use std::time::Duration;

use myte_dm::prompt::PromptEvent;
use myte_dm::tools::WorkerId;
use ratatui::style::{Color, Stylize};
use ratatui::text::Span;

use crate::state::streaming::StreamingState;

pub fn status_from_event(event: &PromptEvent) -> Option<StreamingStatus> {
    match event {
        PromptEvent::TextDelta { .. } => Some(StreamingStatus::Typing),
        PromptEvent::ReasoningDelta { .. } | PromptEvent::ReasoningBlock { .. } => {
            Some(StreamingStatus::Thinking)
        }
        PromptEvent::ToolCallBegin { .. } | PromptEvent::ToolCallDelta { .. } => {
            Some(StreamingStatus::Calling)
        }
        PromptEvent::ToolCall { .. } | PromptEvent::ToolExecution { .. } => {
            Some(StreamingStatus::Working)
        }
        PromptEvent::ToolResult { .. } => Some(StreamingStatus::Waiting),
        PromptEvent::Error { message } => Some(StreamingStatus::Error(message.clone())),
        _ => None,
    }
}

#[derive(Clone, Default, PartialEq, Eq)]
pub enum StreamingStatus {
    /// Nothing is happening
    #[default]
    Ready,
    /// Engine is executing tools
    Working,
    /// Provider streams reasoning
    Thinking,
    /// Provider streams text
    Typing,
    /// Provider streams tool call args
    Calling,
    /// Request in flight, no recent events
    Waiting,
    /// The stream is paused due to a worker being active.
    Paused,
    /// A worker finished streaming. The master never uses this.
    Done,
    Error(String),
}

impl StreamingStatus {
    /// Actively part of the ongoing stream; counts in the status line.
    pub fn is_running(&self) -> bool {
        matches!(
            self,
            StreamingStatus::Working
                | StreamingStatus::Thinking
                | StreamingStatus::Typing
                | StreamingStatus::Calling
                | StreamingStatus::Waiting
                | StreamingStatus::Paused
        )
    }

    pub fn is_active(&self) -> bool {
        matches!(
            self,
            StreamingStatus::Working
                | StreamingStatus::Thinking
                | StreamingStatus::Typing
                | StreamingStatus::Waiting
        )
    }

    pub fn is_paused(&self) -> bool {
        matches!(self, StreamingStatus::Paused)
    }

    pub fn short_label(&self) -> Option<&str> {
        match self {
            StreamingStatus::Ready => None,
            StreamingStatus::Working => Some("working"),
            StreamingStatus::Thinking => Some("thinking"),
            StreamingStatus::Typing => Some("typing"),
            StreamingStatus::Calling => Some("calling"),
            StreamingStatus::Waiting => Some("waiting"),
            StreamingStatus::Paused => Some("paused"),
            StreamingStatus::Done => Some("done"),
            StreamingStatus::Error(_) => Some("error"),
        }
    }

    pub fn displayed_message(&self) -> Option<Span<'_>> {
        match self {
            StreamingStatus::Ready => Some(Span::from("Ready.").fg(Color::Green).bold()),
            StreamingStatus::Working => Some(Span::from("Working…").fg(Color::Blue).italic()),
            StreamingStatus::Thinking => Some(Span::from("Thinking…").fg(Color::Gray).italic()),
            StreamingStatus::Typing => Some(Span::from("Typing…").fg(Color::LightBlue).italic()),
            StreamingStatus::Calling => Some(Span::from("Calling…").fg(Color::Magenta).italic()),
            StreamingStatus::Waiting => Some(Span::from("Waiting…").fg(Color::LightGreen).italic()),
            StreamingStatus::Paused => Some(Span::from("Paused…").fg(Color::Yellow).italic()),
            StreamingStatus::Done => Some(Span::from("Done.").fg(Color::DarkGray).italic()),
            StreamingStatus::Error(error) => Some(Span::from(error.as_str()).fg(Color::Red).bold()),
        }
    }
}

impl StreamingState {
    pub fn status_for(&self, agent: Option<&WorkerId>) -> &StreamingStatus {
        if self.is_delegated(agent) {
            return &StreamingStatus::Paused;
        }

        let base = match agent {
            None => &self.status,
            Some(id) => self
                .worker_status
                .get(id)
                .map(|s| &s.status)
                .unwrap_or(&StreamingStatus::Waiting),
        };

        const PROVIDER_SILENCE_AFTER: Duration = Duration::from_secs(1);
        match base {
            StreamingStatus::Typing | StreamingStatus::Thinking | StreamingStatus::Calling
                if self.last_activity(agent).elapsed() > PROVIDER_SILENCE_AFTER =>
            {
                &StreamingStatus::Waiting
            }
            other => other,
        }
    }
}
