#[path = "provider_settings/io.rs"]
mod io;
use io::config;
#[cfg(target_arch = "wasm32")]
use io::decode_config;
#[cfg(not(target_arch = "wasm32"))]
pub use io::open_config;
pub use io::set_config_dir;
#[path = "provider_settings/policy.rs"]
mod policy;
use std::collections::{BTreeMap, BTreeSet};

use http::header::{HeaderMap, HeaderName, HeaderValue};
use serde::Deserialize;
use url::Url;

use super::thinking::{Levels, Thinking};
#[cfg(not(target_arch = "wasm32"))]
use crate::wingman::mcp::ServerConfig;
#[cfg(target_arch = "wasm32")]
#[path = "browser_settings.rs"]
pub(super) mod browser;

const SETTINGS_LIMIT: u64 = 1024 * 1024;
const EXAMPLE: &str = r#"{
  "language_models": {
    "openai_compatible": {
      "Local": {
        "api_url": "http://127.0.0.1:8000/v1",
        "auto_discover": true,
        "context_window": null,
        "available_models": []
      }
    }
  },
  "wingman": { "agents": {} }
}
"#;

#[derive(Default, Deserialize)]
#[serde(default)]
struct Config {
    language_models: Models,
    agent: DefaultAgent,
    wingman: Aliases,
    // ACP launch/registry entries are not model endpoints. Inspect presence only; never
    // interpret a command, argument or environment value as a Wingman setting.
    agent_servers: serde_json::Value,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Models {
    openai_compatible: BTreeMap<String, serde_json::Value>,
    ollama: Option<serde_json::Value>,
    #[serde(alias = "lm_studio")]
    lmstudio: Option<serde_json::Value>,
    #[serde(rename = "llama.cpp")]
    llama_cpp: Option<serde_json::Value>,
    openai: Option<serde_json::Value>,
}
#[derive(Default, Deserialize)]
struct DefaultAgent {
    default_model: Option<ModelRef>,
    default_profile: Option<String>,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Aliases {
    agents: BTreeMap<String, Alias>,
}
#[derive(Deserialize)]
struct Alias {
    #[serde(flatten)]
    target: ModelRef,
    default_profile: Option<String>,
    #[serde(default)]
    instructions: String,
}
#[derive(Deserialize)]
struct ModelRef {
    provider: String,
    model: String,
    enable_thinking: Option<bool>,
    effort: Option<String>,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Provider {
    api_url: Option<String>,
    available_models: Vec<Model>,
    custom_headers: BTreeMap<String, String>,
    api_key_env: Option<String>,
    auto_discover: Option<bool>,
    context_window: Option<u32>,
    low_speed_timeout_in_seconds: Option<u64>,
}
#[derive(Default, Clone, Deserialize)]
#[serde(default)]
struct Model {
    name: String,
    display_name: Option<String>,
    #[serde(alias = "context_window")]
    max_tokens: Option<u32>,
    max_output_tokens: Option<u32>,
    snap_tool_results: bool,
    supports_tools: Option<bool>,
    #[serde(alias = "image")]
    supports_images: Option<bool>,
    supports_thinking: Option<bool>,
    reasoning_effort: Option<Levels>,
    reasoning_effort_levels: Option<Levels>,
    capabilities: Caps,
}
#[derive(Default, Clone, Deserialize)]
#[serde(default)]
struct Caps {
    tools: Option<bool>,
    #[serde(alias = "vision", alias = "images")]
    image: Option<bool>,
    chat_completions: Option<bool>,
    parallel_tool_calls: bool,
    max_tokens_parameter: bool,
    interleaved_reasoning: bool,
}

#[derive(Clone)]
pub struct Agent {
    pub name: String,
    pub provider: String,
    pub model: String,
    pub endpoint: String,
    pub is_loopback: bool,
    pub credential_identity: [u8; 32],
    pub supports_tools: bool,
    pub supports_images: bool,
    pub max_tokens: Option<u32>,
    pub snap_tool_results: bool,
    pub(super) reported_context: Option<u32>,
    pub context_choice: Option<u32>,
    pub default_profile: Option<String>,
    pub instructions: String,
    pub(super) protocol: Protocol,
    pub(super) max_output_tokens: Option<u32>,
    pub thinking: Thinking,
    pub(super) parallel: bool,
    pub(super) legacy_limit: bool,
    pub(super) reasoning_history: bool,
    pub(super) completions: bool,
    pub(super) headers: std::sync::Arc<HeaderMap>,
    pub(super) idle_secs: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Protocol {
    Completions,
    Ollama,
}

#[derive(Clone)]
pub(super) struct Host {
    pub(super) template: Agent,
    pub(super) discover: bool,
    pub(super) config_digest: [u8; 32],
}

pub(super) struct Catalog {
    pub(super) hosts: Vec<Host>,
    pub(super) declared: Vec<Agent>,
    preferred: Option<ModelRef>,
}

#[cfg(any(target_arch = "wasm32", test))]
fn contains_credentials(v: &serde_json::Value) -> bool {
    match v {
        serde_json::Value::Object(fields) => fields.iter().any(|(k, v)| {
            let private = matches!(k.as_str(), "context_servers" | "agent_servers" | "custom_headers" | "api_key" | "token" | "password" | "env");
            (private && !(v.is_null() || v.as_object().is_some_and(|o| o.is_empty()))) || contains_credentials(v)
        }),
        serde_json::Value::Array(values) => values.iter().any(contains_credentials),
        _ => false,
    }
}

/// Parse MCP settings only when explicitly requested: a broken server definition cannot
/// stop ordinary workbook chat or start a subprocess while opening the panel.
#[cfg(not(target_arch = "wasm32"))]
pub(in super::super) fn mcp_servers() -> Result<BTreeMap<String, ServerConfig>, String> {
    #[derive(Default, Deserialize)]
    struct Servers {
        #[serde(default)]
        context_servers: BTreeMap<String, ServerConfig>,
    }
    Ok(config::<Servers>()?.context_servers)
}

fn headers(values: &BTreeMap<String, String>) -> Result<HeaderMap, String> {
    let mut out = HeaderMap::new();
    for (key, value) in values {
        let name = HeaderName::from_bytes(key.as_bytes()).map_err(|_| "Invalid custom header name.")?;
        if matches!(
            name.as_str(),
            "host"
                | "content-length"
                | "transfer-encoding"
                | "connection"
                | "content-type"
                | "accept"
                | "authorization"
                | "proxy-authorization"
                | "cookie"
        ) {
            return Err(format!("Header {name} cannot be overridden; use an API key environment variable for authentication."));
        }
        let mut val = HeaderValue::from_str(value).map_err(|_| "Invalid custom header value.")?;
        val.set_sensitive(true);
        out.insert(name, val);
    }
    Ok(out)
}

fn base_url(raw: &str, ollama: bool) -> Result<String, String> {
    let url = Url::parse(raw).map_err(|_| "Invalid provider api_url.")?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("Use an HTTP(S) base URL without credentials, query or fragment.".into());
    }
    let path = url.path().trim_end_matches('/');
    let prefix = if ollama {
        path.strip_suffix("/api/chat").or_else(|| path.strip_suffix("/api")).or_else(|| path.strip_suffix("/v1")).unwrap_or(path)
    } else if path.is_empty() {
        "/v1"
    } else {
        path.strip_suffix("/chat/completions").unwrap_or(path)
    };
    Ok(format!("{}{prefix}", url.origin().ascii_serialization()))
}

// Freeze the exact headers used on this catalog entry, rather than re-reading the account
// environment every round. Thread keys only retain the digest, never live bearer credentials.
fn auth_snapshot(custom: &BTreeMap<String, String>, key: Option<std::ffi::OsString>) -> Result<(std::sync::Arc<HeaderMap>, [u8; 32]), String> {
    use sha2::{Digest, Sha256};
    let mut result = headers(custom)?;
    if let Some(key) = key.filter(|s| !s.is_empty()) {
        let key = key.to_str().ok_or("The API key is not valid text.")?;
        let mut val = HeaderValue::from_str(&format!("Bearer {key}")).map_err(|_| "Invalid API key header value.")?;
        val.set_sensitive(true);
        result.insert(http::header::AUTHORIZATION, val);
    }
    let mut digest = Sha256::new();
    let mut ordered: Vec<_> = result.iter().collect();
    ordered.sort_unstable_by_key(|(key, _)| key.as_str());
    for (key, value) in ordered {
        for field in [key.as_str().as_bytes(), value.as_bytes()] {
            digest.update((field.len() as u64).to_be_bytes());
            digest.update(field);
        }
    }
    Ok((std::sync::Arc::new(result), digest.finalize().into()))
}

fn key_variable(name: &str) -> String {
    let prefix: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_uppercase() } else { '_' }).collect();
    format!("{prefix}_API_KEY")
}

impl Host {
    fn from_config(
        name: String,
        cfg: &Provider,
        default_url: Option<&str>,
        key_name: Option<&str>,
        protocol: Protocol,
        config_digest: [u8; 32],
        credentials: bool,
    ) -> Result<Self, String> {
        if name.trim().is_empty() {
            return Err("A provider name is empty.".into());
        }
        let raw = cfg.api_url.as_deref().or(default_url).ok_or_else(|| format!("Missing api_url for {name}."))?;
        let endpoint = base_url(raw, protocol == Protocol::Ollama)?;
        let derived = key_name.map_or_else(|| key_variable(&name), str::to_owned);
        // A redirected builtin (e.g. OpenAI settings pointed at a different service)
        // must not receive the user's cloud credential unless explicitly selected.
        let key_env = cfg.api_key_env.clone().or_else(|| {
            let url = Url::parse(raw).ok()?;
            let cloud_key = derived == "OPENAI_API_KEY";
            let cloud_origin = url.scheme() == "https" && url.host_str() == Some("api.openai.com") && url.port_or_known_default() == Some(443);
            (!cloud_key || cloud_origin).then_some(derived)
        });
        if key_env.as_ref().is_some_and(|key| key.is_empty() || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')) {
            return Err(format!("Invalid API key variable name for {name}."));
        }
        let idle_secs = cfg.low_speed_timeout_in_seconds.unwrap_or(120);
        if cfg.context_window == Some(0) {
            return Err(format!("The context window for {name} must be positive."));
        }
        if !(1..=1800).contains(&idle_secs) {
            return Err(format!("The read timeout for {name} must be 1–1800 seconds."));
        }
        #[cfg(not(target_arch = "wasm32"))]
        let secret = credentials.then(|| key_env.as_ref().and_then(std::env::var_os)).flatten();
        #[cfg(target_arch = "wasm32")]
        let secret = credentials.then(|| browser::credential(&name, &endpoint)).flatten();
        let (headers, credential_identity) = auth_snapshot(&cfg.custom_headers, secret)?;
        let url = Url::parse(&endpoint).map_err(|_| "Invalid provider endpoint.")?;
        let host = url.host_str().unwrap_or("").trim_matches(['[', ']']);
        let is_loopback = host == "localhost" || host.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback());
        let template = Agent {
            name: String::new(),
            provider: name,
            model: String::new(),
            endpoint,
            is_loopback,
            credential_identity,
            supports_tools: true,
            supports_images: false,
            max_tokens: cfg.context_window,
            snap_tool_results: false,
            reported_context: None,
            context_choice: None,
            default_profile: None,
            instructions: String::new(),
            protocol,
            max_output_tokens: None,
            thinking: Thinking::manual(protocol),
            parallel: false,
            legacy_limit: false,
            reasoning_history: false,
            completions: true,
            headers,
            idle_secs,
        };
        Ok(Self { template, discover: cfg.auto_discover.unwrap_or(true), config_digest })
    }

    fn model(&self, m: &Model) -> Result<Agent, String> {
        if m.name.trim().is_empty() {
            return Err(format!("A model in {} has no name.", self.template.provider));
        }
        if m.max_output_tokens == Some(0) || m.max_tokens == Some(0) {
            return Err(format!("Token limits for {} must be positive.", m.name));
        }
        let mut a = self.template.clone();
        a.name = m.display_name.as_ref().filter(|n| !n.is_empty()).unwrap_or(&m.name).clone();
        a.model.clone_from(&m.name);
        a.max_tokens = m.max_tokens.or(a.max_tokens);
        a.supports_tools = m.supports_tools.or(m.capabilities.tools).unwrap_or(true);
        a.supports_images = m.supports_images.or(m.capabilities.image).unwrap_or(false);
        a.max_output_tokens = m.max_output_tokens;
        a.snap_tool_results = m.snap_tool_results;
        if a.input_token_budget() == 0 {
            return Err(format!(
                "For {}, max_output_tokens must leave room for input; lower it or configure the actual model context window.",
                m.name
            ));
        }
        a.thinking = Thinking::configured(a.protocol, m.supports_thinking, m.reasoning_effort.as_ref(), m.reasoning_effort_levels.as_ref())
            .map_err(|e| format!("{} / {}: {e}", a.provider, a.model))?;
        a.parallel = m.capabilities.parallel_tool_calls;
        a.legacy_limit = m.capabilities.max_tokens_parameter;
        a.reasoning_history = m.capabilities.interleaved_reasoning;
        a.completions = m.capabilities.chat_completions != Some(false);
        Ok(a)
    }
}

pub(super) fn catalog() -> Result<Catalog, String> {
    build_catalog(config()?)
}

pub(super) fn fixture_catalog(config: serde_json::Value) -> Catalog {
    build_catalog_inner(serde_json::from_value(config).unwrap(), false).unwrap()
}

fn build_catalog(config: Config) -> Result<Catalog, String> {
    build_catalog_inner(config, true)
}

fn build_catalog_inner(config: Config, credentials: bool) -> Result<Catalog, String> {
    let global_profile = profile(config.agent.default_profile)?;
    let mut catalog = Catalog { hosts: Vec::new(), declared: Vec::new(), preferred: config.agent.default_model };
    let models = config.language_models;
    let mut providers = models.openai_compatible.into_iter().map(|(name, p)| (name, p, None, None, Protocol::Completions)).collect::<Vec<_>>();
    for (name, p, url, key, protocol) in [
        ("ollama", models.ollama, "http://localhost:11434", "OLLAMA_API_KEY", Protocol::Ollama),
        ("lmstudio", models.lmstudio, "http://localhost:1234", "LMSTUDIO_API_KEY", Protocol::Completions),
        ("llama.cpp", models.llama_cpp, "http://localhost:8080", "LLAMACPP_API_KEY", Protocol::Completions),
        ("openai", models.openai, "https://api.openai.com/v1", "OPENAI_API_KEY", Protocol::Completions),
    ] {
        if let Some(p) = p {
            providers.push((name.into(), p, Some(url), Some(key), protocol));
        }
    }
    if providers.is_empty() && config.agent_servers.as_object().is_some_and(|entries| !entries.is_empty()) {
        return Err("agent_servers configures external ACP agents, which Wingman does not launch. Add a language_models provider for chat or model discovery; context_servers adds MCP tools to a model.".into());
    }
    let mut provider_names = BTreeSet::new();
    for (name, p, url, key, protocol) in providers {
        if !provider_names.insert(name.clone()) {
            return Err(format!("Provider name {name} occurs twice."));
        }
        // Identify the exact discovery configuration without retaining another
        // copy of headers or credentials in the transient catalog cache.
        use sha2::{Digest, Sha256};
        let digest = Sha256::digest(p.to_string().as_bytes());
        let p: Provider = serde_json::from_value(p).map_err(|_| format!("Invalid settings for provider {name}."))?;
        let mut h = Host::from_config(name, &p, url, key, protocol, digest.into(), credentials)?;
        h.template.default_profile.clone_from(&global_profile);
        for m in &p.available_models {
            catalog.declared.push(h.model(m)?);
        }
        catalog.hosts.push(h);
    }
    // A default_model is itself an explicit model id; it does not require a
    // running discovery endpoint or a second entry in available_models.
    if let Some(r) = &catalog.preferred
        && !provider_names.contains(&r.provider)
    {
        return Err(format!("Unknown provider {} in agent.default_model.", r.provider));
    }
    if let Some(r) = &catalog.preferred
        && !catalog.declared.iter().any(|a| r.provider == a.provider && a.matches_model(&r.model))
        && let Some(h) = catalog.hosts.iter().find(|h| r.provider == h.template.provider)
    {
        catalog.declared.push(h.model(&Model { name: r.model.clone(), ..Model::default() })?);
    }
    if let Some(r) = &catalog.preferred {
        for a in catalog.declared.iter_mut().filter(|a| a.provider == r.provider && a.matches_model(&r.model)) {
            a.thinking.preference(a.protocol, r.enable_thinking, r.effort.as_deref()).map_err(|e| format!("agent.default_model: {e}"))?;
        }
    }
    let base_models = catalog.declared.len();
    for (name, alias) in config.wingman.agents {
        catalog.add_alias(name, alias, &global_profile, base_models)?;
    }
    let mut identities = BTreeSet::new();
    for agent in &catalog.declared {
        if !identities.insert((&agent.name, &agent.provider, &agent.model)) {
            return Err(format!("Agent identity {} / {} / {} occurs twice; choose a distinct alias name.", agent.name, agent.provider, agent.model));
        }
    }
    catalog.sort();
    Ok(catalog)
}

impl Catalog {
    fn add_alias(&mut self, name: String, alias: Alias, global_profile: &Option<String>, base_models: usize) -> Result<(), String> {
        if name.trim().is_empty() {
            return Err("An agent name is empty.".into());
        }
        if alias.instructions.len() > 8192 {
            return Err(format!("Instructions for {name} exceed 8 KiB."));
        }
        let r = alias.target;
        // An alias inherits model settings, never a preceding alias's instructions or thinking preference.
        let mut a = if let Some(a) = self.declared[..base_models].iter().find(|a| r.provider == a.provider && a.matches_model(&r.model)) {
            a.clone()
        } else {
            self.hosts
                .iter()
                .find(|h| r.provider == h.template.provider)
                .ok_or_else(|| format!("Unknown provider for agent {name}."))?
                .model(&Model { name: r.model, ..Model::default() })?
        };
        a.name = name;
        a.thinking.preference(a.protocol, r.enable_thinking, r.effort.as_deref()).map_err(|e| format!("wingman.agents / {}: {e}", a.name))?;
        a.instructions = alias.instructions;
        a.default_profile = profile(alias.default_profile)?.or_else(|| global_profile.clone());
        self.declared.push(a);
        Ok(())
    }
    pub(super) fn sort(&mut self) {
        self.declared.sort_by_key(|a| !self.preferred.as_ref().is_some_and(|m| m.provider == a.provider && a.matches_model(&m.model)));
    }
}
fn profile(name: Option<String>) -> Result<Option<String>, String> {
    if name.as_deref().is_some_and(|s| !matches!(s, "ask" | "write" | "write_mcp" | "minimal")) {
        return Err("Wingman default_profile must be ask, write, write_mcp or minimal.".into());
    }
    Ok(name)
}

pub fn load() -> Result<Vec<Agent>, String> {
    Ok(catalog()?.declared)
}

#[cfg(test)]
#[path = "provider_settings/tests.rs"]
mod tests;
