use super::{Agent, Protocol};

impl Protocol {
    pub(in super::super) fn model_key(self, id: &str) -> &str {
        if self == Self::Ollama {
            id.strip_suffix(":latest")
                .filter(|base| base.rsplit('/').next().is_some_and(|name| !name.is_empty() && !name.contains(':')))
                .unwrap_or(id)
        } else {
            id
        }
    }
}

impl Agent {
    pub(crate) fn chat_url(&self) -> String {
        format!("{}/{}", self.endpoint, if self.protocol == Protocol::Ollama { "api/chat" } else { "chat/completions" })
    }

    pub(in super::super) fn matches_model(&self, id: &str) -> bool {
        self.protocol.model_key(&self.model) == self.protocol.model_key(id)
    }

    pub(in super::super) fn output_limit(&self) -> Option<u32> {
        self.max_output_tokens.map(|configured| match self.reported_context {
            Some(cap) if cap > 1 && configured >= cap => (cap / 4).max(1),
            _ => configured,
        })
    }

    pub(crate) fn max_output_for_summary(&self, limit: u32) -> u32 {
        self.output_limit().unwrap_or(limit).min(limit)
    }
    pub(in super::super) fn retain_reasoning(&self) -> bool {
        self.thinking.supports_reasoning_history() && (self.reasoning_history || self.protocol == Protocol::Ollama)
    }

    pub fn known_context(&self) -> Option<u32> {
        // num_ctx on the native request is an actual window, even without discovery metadata.
        self.max_tokens.or((self.protocol == Protocol::Ollama).then_some(4096)).into_iter().chain(self.reported_context).min()
    }

    pub fn default_context(&self) -> u32 {
        self.known_context().unwrap_or_else(|| 32768.max(self.max_output_tokens.unwrap_or(0).saturating_mul(2)))
    }

    pub fn context_tokens(&self) -> u32 {
        self.context_choice.map_or_else(|| self.default_context(), |n| n.min(self.known_context().unwrap_or(u32::MAX)))
    }

    pub fn input_token_budget(&self) -> usize {
        let context = self.context_tokens();
        context.saturating_sub(self.output_limit().unwrap_or(context / 4)) as usize
    }

    /// Include the actual served window even when it is not a power of two.
    /// These choices describe the whole window; compaction reserves room for a reply.
    pub fn context_choices(&self) -> Vec<u32> {
        let mut choices: Vec<_> = [2048, 4096, 8192, 16384, 32768, 65536, 131072, 262144, 524288, 1048576, 2097152]
            .into_iter()
            .chain(self.known_context())
            .filter(|&n| self.allows_context_choice(n))
            .collect();
        choices.sort_unstable();
        choices.dedup();
        choices
    }

    pub fn allows_context_choice(&self, n: u32) -> bool {
        n > self.output_limit().unwrap_or(0) && self.known_context().is_none_or(|cap| n <= cap)
    }
}
