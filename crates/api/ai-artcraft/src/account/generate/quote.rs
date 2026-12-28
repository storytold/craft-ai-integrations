//! A price, and the person's word that one picture may be paid for.
use super::{
    model::Settings,
    record::{Job, JobId},
    records::{Actor, Records},
};
use crate::account::{clock::Clock, error::Error};
use craft_ai_core::ConsentTerm;
use std::{
    fmt,
    sync::Arc,
    time::{Duration, SystemTime},
};

/// How long after the press a request can go out.
const APPROVAL_LASTS: Duration = Duration::from_secs(60);

/// The price of one picture with these settings, for the account of the records. It allows nothing by
/// itself.
#[derive(Clone)]
pub struct Quote {
    pub(super) settings: Settings,
    pub(super) model_name: String,
    /// The longest description, in characters.
    pub(super) limit: usize,
    pub(super) credits: u64,
    pub(super) records: Records,
    pub(super) clock: Arc<dyn Clock>,
}

impl fmt::Debug for Quote {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Quote")
            .field("settings", &self.settings)
            .field("credits", &self.credits)
            .finish_non_exhaustive()
    }
}

impl Quote {
    /// The price in credits for one picture.
    pub fn credits(&self) -> u64 {
        self.credits
    }

    /// The settings covered by this price.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// The person pressed the button that shows this price. Nothing is sent.
    ///
    /// `Some(ConsentTerm::ThisTime)` allows this one description to be sent. `None` needs an agreement that
    /// [`Records::allow`] saved and that is in force. Any other term has to be saved first.
    ///
    /// # Errors
    /// [`NotSent::Automation`], [`NotSent::BadDescription`] for an empty or too long description, and
    /// [`NotSent::NoPermission`].
    pub fn approve(
        &self,
        description: &str,
        term: Option<ConsentTerm>,
        actor: Actor,
    ) -> Result<Approval, NotSent> {
        if actor == Actor::Automation {
            return Err(NotSent::Automation);
        }
        check_description(description, self.limit)?;
        let once = match term {
            Some(ConsentTerm::ThisTime) => true,
            None => false,
            Some(_) => return Err(NotSent::NoPermission),
        };
        let approval = Approval {
            quote: self.clone(),
            description: description.to_owned(),
            once,
            at: self.clock.now(),
            date: self.clock.date(),
        };
        approval.is_allowed()?;
        Ok(approval)
    }
}

pub(super) fn check_description(description: &str, limit: usize) -> Result<(), NotSent> {
    if description.trim().is_empty() {
        return Err(NotSent::BadDescription { over_by: None });
    }
    let length = description.chars().count();
    if length > limit {
        return Err(NotSent::BadDescription {
            over_by: Some(length - limit),
        });
    }
    Ok(())
}

/// Pays for one picture. It is used up by [`crate::account::generate::Generator::submit`] and lasts for 60 seconds.
///
/// ```compile_fail
/// fn twice(approval: craft_ai_artcraft::account::generate::Approval) {
///     let _again = approval.clone();
/// }
/// ```
pub struct Approval {
    pub(super) quote: Quote,
    pub(super) description: String,
    /// The agreement was for this press alone.
    once: bool,
    at: Duration,
    /// The same moment by the calendar. The other clock can stand still while the computer sleeps.
    pub(super) date: SystemTime,
}

impl fmt::Debug for Approval {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Approval")
            .field("quote", &self.quote)
            .finish_non_exhaustive()
    }
}

impl Approval {
    /// Whether it can still be used now.
    pub(super) fn is_good(&self) -> Result<(), NotSent> {
        let clock = &self.quote.clock;
        let recent = clock.now().saturating_sub(self.at) <= APPROVAL_LASTS
            && clock
                .date()
                .duration_since(self.date)
                .is_ok_and(|age| age <= APPROVAL_LASTS);
        if recent {
            self.is_allowed()
        } else {
            Err(NotSent::ApprovalTooOld)
        }
    }

    /// Whether the person still allows it. An agreement for this press alone is not a saved one, so it
    /// cannot be taken back.
    fn is_allowed(&self) -> Result<(), NotSent> {
        let allowed = self.once || self.quote.records.is_allowed(self.quote.clock.date());
        if allowed {
            Ok(())
        } else {
            Err(NotSent::NoPermission)
        }
    }
}

/// What came of a request that went out.
#[must_use]
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Submitted {
    /// ArtCraft started the picture and charged for it.
    Started(Job),
    /// ArtCraft refused it, because the account has too few credits. No record is left.
    NotEnoughCredits,
    /// ArtCraft refused it, because the sign-in has ended. No record is left.
    SignInEnded,
    /// ArtCraft refused it. Credits may have been taken. The job has the state
    /// [`super::JobState::Failed`].
    Refused(Job),
    /// It is not known whether the picture was started and paid for. The job has the state
    /// [`super::JobState::Unsure`].
    Unsure(Job),
}

/// Why no request went out. No credits were spent.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum NotSent {
    /// Not a person asked.
    Automation,
    /// The person has not allowed descriptions to be sent, or not any more.
    NoPermission,
    /// The description is empty, or too long by so many characters.
    BadDescription {
        /// The number of excess characters, or `None` for an empty description.
        over_by: Option<usize>,
    },
    /// The price is another one than the person saw.
    PriceChanged {
        /// The price the person approved.
        was: u64,
        /// The current price in credits.
        now: u64,
    },
    /// The current settings could not be priced.
    PriceUnknown(Error),
    /// The account has fewer credits than the current price.
    NotEnough {
        /// The current cost in credits.
        price: u64,
        /// The available credits at the balance check.
        balance: u64,
    },
    /// The available credits could not be checked.
    BalanceUnknown(Error),
    /// The person needs to sign in before trying again.
    SignedOut,
    /// The session belongs to another account than the price and the records.
    OtherAccount,
    /// The person pressed more than 60 seconds ago.
    ApprovalTooOld,
    /// It is not known whether an earlier picture was started. The person answers that first.
    Unanswered(JobId),
    /// Another window sends a request now, or a picture is being made and the person waits for it.
    Busy,
    /// The record or the lock could not be written, or the system did not give an earlier record, which
    /// can hold an open question. The error then names its file.
    Record(Error),
    /// ArtCraft could not be reached.
    Unreachable(Error),
    /// The caller stopped the request before it went out.
    Cancelled,
}

impl fmt::Display for NotSent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::Automation => "Only the person using the app can spend ArtCraft credits.",
            Self::NoPermission => "sending descriptions to ArtCraft is not allowed",
            Self::BadDescription { over_by: None } => "the description is empty",
            Self::BadDescription {
                over_by: Some(over),
            } => return write!(f, "the description is {over} characters too long"),
            Self::PriceChanged { was, now } => {
                return write!(f, "the price changed from {was} to {now} credits");
            }
            Self::PriceUnknown(error) => return write!(f, "the price is not known: {error}"),
            Self::NotEnough { price, balance } => {
                return write!(
                    f,
                    "the picture costs {price} credits and the account has {balance}"
                );
            }
            Self::BalanceUnknown(error) => return write!(f, "the balance is not known: {error}"),
            Self::SignedOut => "the ArtCraft sign-in has ended",
            Self::OtherAccount => "the ArtCraft account has changed",
            Self::ApprovalTooOld => "the approval of the price is too old",
            Self::Unanswered(_) => "it is not known whether an earlier picture was started",
            Self::Busy => "another picture is being made",
            Self::Record(error) => {
                return write!(f, "no record of the picture could be kept: {error}");
            }
            Self::Unreachable(error) => return write!(f, "nothing was sent: {error}"),
            Self::Cancelled => "the request was stopped",
        };
        f.write_str(text)
    }
}

impl std::error::Error for NotSent {}
