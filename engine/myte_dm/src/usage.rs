//! Token usage metadata reported by LLM providers.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Token usage of one or more completion requests, as reported by the provider.
///
/// Zero-valued usage is the sentinel for "the provider reported no usage
/// metrics" (e.g. Ollama). Check [`TokenUsage::has_values`] before displaying.
///
/// One meaning on every provider: `input_tokens` counts every prompt token,
/// cache reads and writes included; `cached_input_tokens` and
/// `cache_creation_input_tokens` are the parts of it served from a
/// provider-managed cache.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct TokenUsage {
    /// Input ("prompt") tokens: every prompt token of the request,
    /// including tokens served from a provider cache.
    #[ts(type = "number")]
    pub input_tokens: u64,
    /// Output ("completion") tokens.
    #[ts(type = "number")]
    pub output_tokens: u64,
    /// Total tokens, as reported by the provider. Not derivable:
    /// providers count cache tokens differently.
    #[ts(type = "number")]
    pub total_tokens: u64,
    /// The part of `input_tokens` read from a provider-managed cache.
    #[ts(type = "number")]
    pub cached_input_tokens: u64,
    /// The part of `input_tokens` written to a provider-managed cache.
    #[ts(type = "number")]
    pub cache_creation_input_tokens: u64,
    /// The part of `input_tokens` spent on tool-use prompt segments,
    /// when reported separately.
    #[ts(type = "number")]
    pub tool_use_prompt_tokens: u64,
    /// The part of `output_tokens` spent on internal reasoning ("thinking").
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

impl From<rig::completion::Usage> for TokenUsage {
    fn from(usage: rig::completion::Usage) -> Self {
        let rig::completion::Usage {
            input_tokens,
            output_tokens,
            total_tokens,
            cached_input_tokens,
            cache_creation_input_tokens,
            tool_use_prompt_tokens,
            reasoning_tokens,
            ..
        } = usage;
        Self {
            input_tokens: input_tokens.unwrap_or(0),
            output_tokens: output_tokens.unwrap_or(0),
            total_tokens: total_tokens.unwrap_or(0),
            cached_input_tokens: cached_input_tokens.unwrap_or(0),
            cache_creation_input_tokens: cache_creation_input_tokens.unwrap_or(0),
            tool_use_prompt_tokens: tool_use_prompt_tokens.unwrap_or(0),
            reasoning_tokens: reasoning_tokens.unwrap_or(0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rig::completion::Usage;

    #[test]
    fn absent_counters_map_to_zero() {
        let usage = Usage::new().input_tokens(120).output_tokens(3);
        let mirror = TokenUsage::from(usage);
        assert_eq!(mirror.input_tokens, 120);
        assert_eq!(mirror.cached_input_tokens, 0);
        assert!(mirror.has_values());
    }

    #[test]
    fn cached_tokens_survive_the_mirror() {
        let usage = Usage::new()
            .input_tokens(120)
            .output_tokens(3)
            .total_tokens(123)
            .cached_input_tokens(84);
        let mirror = TokenUsage::from(usage);
        assert_eq!(mirror.input_tokens, 120);
        assert_eq!(mirror.cached_input_tokens, 84);
        assert_eq!(mirror.total_tokens, 123);
    }
}
