//! Token usage metadata reported by LLM providers.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Token usage of one or more completion requests, as reported by the provider.
///
/// Zero-valued usage is the sentinel for "the provider reported no usage
/// metrics" (e.g. Ollama). Check [`TokenUsage::has_values`] before displaying.
///
/// Provider semantics differ: Anthropic counts cache reads and writes
/// separately from `input_tokens`, OpenAI-compatible providers count cached
/// tokens as part of `input_tokens`. Display code picks the interpretation
/// per provider.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct TokenUsage {
    /// Input ("prompt") tokens.
    #[ts(type = "number")]
    pub input_tokens: u64,
    /// Output ("completion") tokens.
    #[ts(type = "number")]
    pub output_tokens: u64,
    /// Total tokens, as reported by the provider. Not derivable:
    /// providers count cache tokens differently.
    #[ts(type = "number")]
    pub total_tokens: u64,
    /// Input tokens read from a provider-managed cache.
    #[ts(type = "number")]
    pub cached_input_tokens: u64,
    /// Input tokens written to a provider-managed cache.
    #[ts(type = "number")]
    pub cache_creation_input_tokens: u64,
    /// Tokens spent on tool-use prompt segments, when reported separately.
    #[ts(type = "number")]
    pub tool_use_prompt_tokens: u64,
    /// Tokens spent on internal reasoning ("thinking").
    #[ts(type = "number")]
    pub reasoning_tokens: u64,
}

impl TokenUsage {
    /// Whether the provider reported any usage metrics.
    pub fn has_values(&self) -> bool {
        *self != Self::default()
    }
}

impl std::ops::Add for TokenUsage {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self {
            input_tokens: self.input_tokens + other.input_tokens,
            output_tokens: self.output_tokens + other.output_tokens,
            total_tokens: self.total_tokens + other.total_tokens,
            cached_input_tokens: self.cached_input_tokens + other.cached_input_tokens,
            cache_creation_input_tokens: self.cache_creation_input_tokens
                + other.cache_creation_input_tokens,
            tool_use_prompt_tokens: self.tool_use_prompt_tokens + other.tool_use_prompt_tokens,
            reasoning_tokens: self.reasoning_tokens + other.reasoning_tokens,
        }
    }
}

impl std::ops::AddAssign for TokenUsage {
    fn add_assign(&mut self, other: Self) {
        *self = *self + other;
    }
}

impl From<rig_core::completion::Usage> for TokenUsage {
    fn from(usage: rig_core::completion::Usage) -> Self {
        Self {
            input_tokens: usage.input_tokens,
            output_tokens: usage.output_tokens,
            total_tokens: usage.total_tokens,
            cached_input_tokens: usage.cached_input_tokens,
            cache_creation_input_tokens: usage.cache_creation_input_tokens,
            tool_use_prompt_tokens: usage.tool_use_prompt_tokens,
            reasoning_tokens: usage.reasoning_tokens,
        }
    }
}
