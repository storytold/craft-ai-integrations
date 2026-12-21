//! Native Wingman provider settings and I/O. Reading settings never contacts a server.
//! Settings vocabulary: https://zed.dev/docs/ai/use-a-local-model and
//! https://zed.dev/docs/ai/use-api-access#openai-compatible (public documentation).
#[path = "provider_settings.rs"]
mod settings;
#[path = "provider_stream.rs"]
mod stream;
#[cfg(test)]
#[path = "provider_tests.rs"]
mod tests;
#[path = "provider_thinking.rs"]
mod thinking;
#[path = "provider_transport.rs"]
mod transport;

#[cfg(target_arch = "wasm32")]
pub(super) use settings::browser::{BrowserSettings, revision as settings_revision, set_browser_app};
#[cfg(not(target_arch = "wasm32"))]
pub(super) use settings::mcp_servers;
#[cfg(not(target_arch = "wasm32"))]
pub use settings::open_config;
pub use settings::set_config_dir;
pub use settings::{Agent, load};
pub use stream::{Reply, ToolCall};
pub use transport::{Discovery, Event, Job, discover, start, summarize};

/// Memory-only identity of the destination approved for a thread.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct AgentKey {
    name: String,
    provider: String,
    model: String,
    endpoint: String,
    protocol: settings::Protocol,
    account: [u8; 32],
}

impl From<&Agent> for AgentKey {
    fn from(agent: &Agent) -> Self {
        Self {
            name: agent.name.clone(),
            provider: agent.provider.clone(),
            model: agent.model.clone(),
            endpoint: agent.endpoint.clone(),
            protocol: agent.protocol,
            account: agent.credential_identity,
        }
    }
}

impl AgentKey {
    pub(super) fn matches(&self, agent: &Agent) -> bool {
        self.name == agent.name
            && self.provider == agent.provider
            && self.model == agent.model
            && self.endpoint == agent.endpoint
            && self.protocol == agent.protocol
            && self.account == agent.credential_identity
    }
}

pub(super) fn fixture_agent() -> Agent {
    settings::fixture_catalog(serde_json::json!({"language_models":{"openai_compatible":{"fixture":{
        "api_url":"http://127.0.0.1:9/v1","available_models":[{"name":"fixture"}]
    }}}}))
    .declared
    .remove(0)
}

impl<S: Default> super::Wingman<S> {
    /// In-memory editor UI fixture for local commands such as /help; never loads a user profile.
    #[doc(hidden)]
    pub fn offline_test_fixture() -> Self {
        let mut agent = fixture_agent();
        agent.completions = false;
        let mut panel = Self { loaded: true, offline_fixture: true, ..Self::default() };
        panel.catalog(vec![agent]);
        panel
    }
}
