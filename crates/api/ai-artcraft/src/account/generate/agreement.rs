//! The person's agreement to send descriptions, in the app's shared consent file.
use super::records::unix;
use crate::account::error::{Error, ErrorKind};
use craft_ai_core::consent::DisclosureItem;
use craft_ai_core::{
    AiError, AppId, CapabilityId, ConnectionId, ConsentTerm, Disclosure, InputRole, Locality,
    PayloadKind,
};
use craft_ai_native::ConsentFile;
use std::time::SystemTime;

/// What a request does, in the words of the shared consent.
const CAPABILITY: &str = "image.generate";
/// The settings that go out with a description. Only their names are disclosed.
const SETTINGS: [&str; 3] = ["model", "shape", "size"];

/// One app's agreement for one account.
pub(super) struct Agreement {
    file: ConsentFile,
    app: AppId,
    connection: ConnectionId,
    capability: CapabilityId,
}

impl Agreement {
    /// `key` stands for the account, so two accounts share no agreement.
    pub fn new(file: ConsentFile, app: AppId, key: &str) -> Result<Self, Error> {
        let unusable = || Error::new(ErrorKind::Internal, "the consent for ArtCraft has no name");
        Ok(Self {
            file,
            app,
            connection: ConnectionId::new(format!("artcraft-account-{key}"))
                .map_err(|_| unusable())?,
            capability: CapabilityId::parse(CAPABILITY).map_err(|_| unusable())?,
        })
    }

    /// What one request would send. It has the length of the description and not its text.
    pub fn disclosure(&self, description: &str) -> Disclosure {
        Disclosure {
            app: self.app.clone(),
            connection: self.connection.clone(),
            capability: self.capability.clone(),
            locality: Locality::Remote,
            destination: crate::account::config::SERVICE.to_owned(),
            items: vec![DisclosureItem {
                role: InputRole::Prompt,
                kind: PayloadKind::Text,
                bytes: u64::try_from(description.len()).ok(),
            }],
            param_names: SETTINGS.map(str::to_owned).to_vec(),
            unknown_steps: Vec::new(),
            key_in_clear: false,
        }
    }

    /// Whether a saved agreement covers a request at `now`. The file is read again each time, since
    /// another window or the settings of the app can have changed it.
    pub fn is_given(&self, now: SystemTime) -> bool {
        let ledger = self.file.load_or_empty();
        !ledger.needs_consent(&self.disclosure(""), seconds(now))
    }

    /// Saves an agreement that starts at `now`.
    pub fn save(&self, term: ConsentTerm, now: SystemTime) -> Result<(), Error> {
        let (disclosure, now) = (self.disclosure(""), seconds(now));
        self.change(|ledger| {
            // What was agreed before does not outlast the new choice.
            ledger.revoke(&self.app, &self.connection);
            ledger.agree(&disclosure, term, now);
        })
    }

    pub fn take_back(&self) -> Result<(), Error> {
        self.change(|ledger| ledger.revoke(&self.app, &self.connection))
    }

    fn change(&self, change: impl FnOnce(&mut craft_ai_core::ConsentLedger)) -> Result<(), Error> {
        let stored = |error: AiError| Error::new(ErrorKind::Storage, error.message);
        self.file.change(change).map(drop).map_err(stored)
    }
}

fn seconds(time: SystemTime) -> u64 {
    u64::try_from(unix(time)).unwrap_or(0)
}
