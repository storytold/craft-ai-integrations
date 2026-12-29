//! The app-facing entry point of the Craft AI layer.
//!
//! An app declares its [`Role`](craft_ai_core::Role)s, builds one [`AiClient`], and for each
//! feature runs: `status` (can it run?), `plan` (what would be sent?), consent if needed, `start`
//! (go), then polls the [`Job`]. Everything underneath (the launcher's shared store, the key
//! stores, the provider adapters) is reached through that one type.
//!
//! ```no_run
//! use craft_ai_client::AiClient;
//! use craft_ai_core::{AppId, CapabilityId, ConsentLedger, InputRole, Payload, Request, Role, RoleId};
//!
//! let client = AiClient::standard(AppId::new("wordcraft")?)?;
//! let rewrite = Role {
//!     id: RoleId::new("rewrite")?,
//!     label: "Rewrite".into(),
//!     capability: CapabilityId::parse("text.complete")?,
//!     inputs: vec![InputRole::Prompt],
//! };
//! if let craft_ai_client::RoleStatus::Unavailable { reason } = client.status(&rewrite) {
//!     println!("Rewrite is off: {reason}");
//!     return Ok(());
//! }
//! let request = Request::new(rewrite.capability.clone())
//!     .with_input(InputRole::Prompt, Payload::text("Tighten this paragraph."));
//! let plan = client.plan(&rewrite, request)?;
//! let ledger = ConsentLedger::default(); // load the app's saved ledger instead
//! if plan.needs_consent(&ledger) {
//!     // show plan.disclosure(), then ledger.grant(plan.disclosure()) if the user agrees
//! }
//! let job = client.start(&plan, &ledger)?;
//! # let _ = job;
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

mod app_tools;
mod assignments;
mod client;
mod client_memory;
mod declarative;
mod disclosed_size;
mod engine;
mod engines;
mod factory;
mod folders;
mod history;
mod local;
mod manage;
mod picker;
mod picker_groups;
mod picker_presets;
mod popup;
mod route_support;
mod run_record;
mod runner;
mod setup_flow;
mod tools;

pub use app_tools::{AppTools, Canceller, ToolReport};
pub use assignments::{
    Ability, Assigned, ChoiceScope, ToolChoiceState, UnavailableChoice, Withdraw, Withdrawn,
};
pub use client::{AiClient, Choice, Finished, Job, PickedChoice, Plan, RoleReady, RoleStatus};
/// File transfer and progress types, so a host does not depend on the local server crate.
pub use craft_ai_comfy_env::{
    DownloadConfig as ModelDownloadConfig, Downloader as ModelDownloader, Phase as SetupPhase,
    Progress as SetupProgress,
};
pub use craft_ai_engine::{
    EngineRegistry, FreeMemory, LoadedModel, LoadedModelInfo, ModelRunner, RunContext, Unloaded,
};
/// Enlarging a small picture on this computer. Its model comes from
/// [`FolderDesk::ready_native`] with `craft_ai_features::enlarge_picture`.
#[cfg(feature = "rten")]
pub use craft_ai_engine_rten::enlarge;
pub use engines::LoadedEngineModel;
pub use factory::{BuildFn, ProviderFactory};
pub use folders::{
    CheckedNative, FolderAdded, FolderDesk, NativeFiles, NativeInstall, NativeSetupPlan,
};
pub use local::{Adopted, LocalEnabled, LocalRoute};
pub use manage::{
    Confirmed, ConnectionManager, ConnectionView, KeyState, MAX_DECLARED, ModelChoice, ProbeReport,
    ProbedModel, Removed, SaveError, Saved, TestReport, Unconfirmed, declare_models,
};
pub use picker::{
    CurrentChoice, GroupState, PickerGroup, PickerModel, PickerPreset, PickerView, SetupLink,
};
pub use picker_presets::pick_label;
pub use popup::MissingModel;
pub use route_support::{RouteFacts, RouteQuery, RouteSupport, SupportFn};
pub use run_record::{Digested, RUN_RECORD_VERSION, RunError, RunOutcome, RunOutput, RunRecord};
pub use runner::{TestRunner, TestTarget};
pub use setup_flow::{SetupBlock, SetupRequest, SetupSession, SetupTask, SetupTicket};
pub use tools::{Accepted, SampleReport, Skipped, TestStart, ToolDesk, ToolView};
