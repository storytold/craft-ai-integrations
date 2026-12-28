//! Making a picture from a description with ArtCraft's models. Each picture costs credits.
//!
//! ```text
//! Records::open                    what the account asked for earlier; no network
//! ArtCraftAccount::generator       for one session and its records
//!   Generator::models, quote       the models to choose from, and the price of the settings
//!     Quote::approve               the person pressed the button with this price
//!       Generator::submit          checks everything again and sends one request
//!   Generator::advance, follow     waits, marks the picture private, downloads and saves it
//!   Generator::candidates, adopt   finds the picture of a request whose answer was lost
//! ```
//!
//! What this module promises:
//!
//! - One [`Approval`] sends at most one paid request. When it is not known whether ArtCraft acted on it,
//!   the result is [`Submitted::Unsure`]. Nothing here sends it again, and no other picture can start
//!   until the person has answered. A damaged record, or one of a later version, asks no question and
//!   holds up nothing, since nobody could answer it. A record whose file the system does not give now
//!   stops the next picture with [`NotSent::Record`]. [`JobList::unreadable`] counts both.
//! - The record of a request is on the disk before the request goes out. When it cannot be written,
//!   nothing is sent. A crash at any later moment leads to the job or to the question.
//! - A changed price, account or setting, an older press and a saved agreement that ended or was taken
//!   back all stop the request.
//! - The paid request sends the description, settings, and random local job ID. ArtCraft recognizes
//!   a repeat with the same `idempotency_token`. Only [`Actor::Person`] can approve.
//! - A finished picture is a file before an app gets to place it. This module never deletes a picture.
//! - No call sends anything while the log records whole addresses (`ureq::util` at trace level) or raw
//!   bytes (`ureq_proto::util`). An app's logger must always drop both targets.
//!
//! The person's agreement is in the consent file that the other AI features of the app use, so the
//! app's list of agreements shows it. [`Records::disclosure`] is what the consent prompt shows.
//!
//! An app runs these calls away from its interface thread. Those that use no network read or write
//! files, and a change can wait a few seconds for the disk or for another window. The exceptions are
//! [`Quote::credits`], [`Quote::settings`] and [`crate::account::ArtCraftAccount::generator`].
mod agreement;
mod candidates;
mod disk;
mod follow;
mod model;
mod quote;
mod record;
mod records;
mod run;
#[cfg(feature = "account-samples")]
pub mod sample;
mod save;
mod submit;

pub use candidates::{Candidate, Candidates};
pub use follow::Advanced;
pub use model::{MAX_DESCRIPTION, Model, ModelId, Settings, Shape, Size};
pub use quote::{Approval, NotSent, Quote, Submitted};
pub use record::{Failure, Job, JobId, JobState, Privacy, SaveProblem};
pub use records::{Actor, Folders, JobList, Records};

use crate::account::{
    clock::CancelToken,
    error::{Error, ErrorKind},
    http::{Fail, Reply},
    service::Core,
    session::AccountSession,
    signed::{SessionOf, Signed, other_account},
};
use run::Run;
use serde_json::Value;
use std::{
    collections::HashMap,
    fmt,
    sync::{Arc, Mutex, PoisonError},
};

/// Below this version of the catalog the offered models are not on the list.
const MODELS: &str = "/v1/omni_gen/models/image?catalog_version=3";
const COST: &str = "/v1/omni_gen/cost/image";

/// Makes pictures for one session. Clones share the model list and what was tried. Dropping it stops
/// nothing and loses nothing.
#[derive(Clone)]
pub struct Generator {
    inner: Arc<Inner>,
}

struct Inner {
    signed: Signed,
    records: Records,
    /// The last list that was read.
    models: Mutex<Vec<Model>>,
    /// What was tried for each job since this generator was made.
    runs: Mutex<HashMap<JobId, Run>>,
}

/// What a picture costs, as ArtCraft just said.
struct Price {
    model: Model,
    credits: u64,
    /// How many seconds ArtCraft's clock is ahead of this computer's, when it gave the time.
    clock_ahead: Option<i64>,
}

impl fmt::Debug for Generator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Generator").finish_non_exhaustive()
    }
}

impl Generator {
    pub(crate) fn new(core: Arc<Core>, session: Arc<dyn AccountSession>, records: Records) -> Self {
        let inner = Inner {
            signed: Signed::new(core, session),
            records,
            models: Mutex::default(),
            runs: Mutex::default(),
        };
        Self {
            inner: Arc::new(inner),
        }
    }

    /// Reads the models a person can choose. There is at least one. A model is left out when it is
    /// disabled, when it takes no description, or when this module does not know it.
    ///
    /// # Errors
    /// [`ErrorKind::Provider`] when no model is left, and the errors of a request.
    pub fn models(&self, cancel: &CancelToken) -> Result<Vec<Model>, Error> {
        self.run(cancel, Inner::read_models)
    }

    /// Asks what a picture with these settings costs. No description is sent, and the price is asked for
    /// without the session. A generator that has read no model list yet reads it first, with the session.
    ///
    /// # Errors
    /// [`ErrorKind::InvalidRequest`] when the last model list does not have these settings, and then the
    /// price is not asked for. [`ErrorKind::Provider`] when ArtCraft names no price, and the errors of a
    /// request.
    pub fn quote(&self, settings: &Settings, cancel: &CancelToken) -> Result<Quote, Error> {
        let asked = settings.clone();
        let Price { model, credits, .. } =
            self.run(cancel, move |inner, cancel| inner.price(&asked, cancel))?;
        Ok(Quote {
            settings: settings.clone(),
            limit: model.description_limit.unwrap_or(MAX_DESCRIPTION),
            model_name: model.name,
            credits,
            records: self.inner.records.clone(),
            clock: Arc::clone(&self.inner.signed.core.clock),
        })
    }

    /// Runs `work` on a thread of its own, so that a cancel returns at once.
    fn run<T: Send + 'static>(
        &self,
        cancel: &CancelToken,
        work: impl FnOnce(&Inner, &CancelToken) -> Result<T, Error> + Send + 'static,
    ) -> Result<T, Error> {
        let inner = Arc::clone(&self.inner);
        cancel.run(move |cancel| work(&inner, cancel))
    }
}

impl Inner {
    fn read_models(&self, cancel: &CancelToken) -> Result<Vec<Model>, Error> {
        let reply = self
            .signed
            .core
            .http
            .get_list(MODELS, &self.session().with_cancel(cancel))
            .map_err(|fail| fail.error)?;
        let models = model::offered(&reply.body)?;
        self.models
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone_from(&models);
        Ok(models)
    }

    /// The model of these settings and what a picture costs now.
    fn price(&self, settings: &Settings, cancel: &CancelToken) -> Result<Price, Error> {
        let known = self
            .models
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let models = if known.is_empty() {
            self.read_models(cancel)?
        } else {
            known
        };
        let model = model::find(&models, settings)?.clone();
        cancel.check()?;
        self.read_price(settings, model)
    }

    fn read_price(&self, settings: &Settings, model: Model) -> Result<Price, Error> {
        let reply = self
            .signed
            .core
            .http
            .post(COST, &Value::Object(settings.body()), None)
            .map_err(|fail| fail.error)?;
        let unknown = || Error::new(ErrorKind::Provider, "ArtCraft gave no price");
        let credits = reply
            .body
            .get("cost_in_credits")
            .and_then(Value::as_u64)
            .ok_or_else(unknown)?;
        Ok(Price {
            model,
            credits,
            clock_ahead: self.clock_ahead(&reply),
        })
    }

    /// Asks with the session.
    fn get(&self, path: &str) -> Result<Reply, Fail> {
        self.signed.core.http.get(path, &self.session())
    }

    /// The session, for as long as it belongs to the account of the records.
    fn session(&self) -> SessionOf<'_> {
        self.signed.of(self.records.disk.account())
    }

    /// The session still belongs to the account of the records. It is asked again after a minute.
    fn same_account(&self) -> Result<(), Error> {
        self.is_ours(&self.signed.account()?)
    }

    fn is_ours(&self, account: &crate::account::Account) -> Result<(), Error> {
        if account.id == self.records.disk.account() {
            Ok(())
        } else {
            Err(other_account())
        }
    }
}

#[cfg(test)]
mod tests;
