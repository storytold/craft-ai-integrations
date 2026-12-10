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
