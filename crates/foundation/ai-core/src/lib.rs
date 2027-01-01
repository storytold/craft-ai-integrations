//! Shared data model for AI in the Craft apps: connections, models, capabilities, roles,
//! requests, jobs, consent and the launcher's shared store.
//!
//! The initial contract has landed in `storytold/craft-libs`. This local copy retains newer
//! consent-term and model-folder additions until their upstream review; see `docs/CORE-SYNC.md`.
//! It has no I/O or async runtime and compiles for wasm. Apps test their adapters with
//! [`mock::MockProvider`].
//!
//! # Map
//!
//! | Module | What it holds |
//! |---|---|
//! | [`ids`] | validated ids; `validated_string!` and `open_enum!` |
//! | [`secret`] | [`SecretString`] (not printable, not serializable) and `redact` |
//! | [`error`] | [`AiError`] with an actionable [`ErrorKind`] |
//! | [`history`] | the request log: [`HistoryRecord`] lines and how they merge into [`HistoryEntry`] rows |
//! | [`capability`] | [`Modality`], [`CapabilityId`] (`image.inpaint`), the open well-known list |
//! | [`payload`] | [`Payload`] (text, inline, handle), limits, base64 |
//! | [`model`] | [`ModelInfo`], [`CapabilitySpec`], [`InputRole`], [`Features`] |
//! | [`request`] | [`Request`] and its validation against a spec |
//! | [`job`] | [`JobState`], [`Event`], [`JobSnapshot`], [`Usage`], [`CostEstimate`] |
//! | [`endpoint`] | strict endpoint parsing and loopback detection |
//! | [`connection`] | [`Connection`], [`Auth`], [`Billing`], [`Locality`] |
//! | [`role`] | [`Role`], [`Binding`], [`resolve`](role::resolve), [`eligible`](role::eligible) |
//! | [`consent`] | [`Disclosure`], [`ConsentLedger`], [`ConsentTerm`] |
//! | [`cost`] | [`estimate`](cost::estimate): a price worked out from a model's saved pricing |
//! | [`store`] | [`StoreFile`], the launcher's versioned shared store |
//! | [`picks`] | model presets: [`Pick`], the curated [`Catalog`], and [`picks::choose`] |
//! | [`jpeg`] | the Extended XMP fragment cap every JPEG decoder checks first |
//! | [`chat`] | conversations in `text.complete`: earlier replies, tool calls and their results |
//! | [`segment`] | the `image.segment` contract: clicks, a box, and what a selection found |
//! | [`spec`] | a provider described as data: types, checker and substitutions |
//! | [`provider`] | the [`Provider`] trait |
//! | [`mock`], [`conformance`] | scripted provider and reusable behaviour checks |

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

pub mod capability;
pub mod chat;
pub mod conformance;
pub mod connection;
pub mod consent;
mod consent_term;
pub mod cost;
pub mod draft;
pub mod endpoint;
pub mod error;
pub mod history;
pub mod ids;
pub mod job;
pub mod jpeg;
pub mod mock;
pub mod model;
pub mod model_folders;
pub mod payload;
pub mod picks;
pub mod provider;
pub mod request;
pub mod retry;
pub mod role;
pub mod secret;
pub mod segment;
pub mod spec;
pub mod store;

pub use capability::{CapabilityId, Modality};
pub use connection::{Auth, Billing, Connection, Locality};
pub use consent::{ConsentLedger, Disclosure};
pub use consent_term::ConsentTerm;
pub use draft::omni_models::documented as artcraft_omni_models;
pub use draft::{ConnectionDraft, DraftError, Field, KeyChange, PRESETS, Prepared, Preset};
pub use error::{AiError, ErrorKind};
pub use history::{EndRecord, HistoryEntry, HistoryLog, HistoryRecord, Outcome, StartRecord};
pub use ids::{AppId, ConnectionId, JobId, ModelId, RoleId, SecretRef};
pub use job::{CostEstimate, Event, JobSnapshot, JobState, Output, Usage};
pub use model::{CapabilitySpec, Features, InputRole, ModelInfo, Pricing};
pub use model_folders::{FolderError, FolderOrigin, ModelFolder};
pub use payload::{Limits, MediaType, Payload, PayloadHandle, PayloadKind};
pub use picks::{Catalog, Pick, PickedBy};
pub use provider::Provider;
pub use request::Request;
pub use retry::Backoff;
pub use role::{Binding, Role};
pub use secret::SecretString;
pub use store::StoreFile;
