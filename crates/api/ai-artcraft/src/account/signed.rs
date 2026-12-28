//! A session and whose it is, asked again when the last answer is old.
use crate::account::{
    clock::CancelToken,
    error::{Error, ErrorKind},
    person::{Account, SessionCheck},
    service::Core,
    session::{AccountSession, SessionHeader},
};
use std::{
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, SystemTime},
};

/// A session check older than this is made again before the next request that needs one.
const CHECK_AGE: Duration = Duration::from_secs(60);

pub(crate) struct Signed {
    pub core: Arc<Core>,
    pub session: Arc<dyn AccountSession>,
    checked: Mutex<Option<Checked>>,
}

/// Who the session belonged to, and when that was asked. No account means that it had ended.
struct Checked {
    account: Option<Account>,
    at: Duration,
    /// The same moment by the calendar. The other clock can stand still while the computer sleeps.
    date: SystemTime,
    /// What was asked about.
    header: Option<SessionHeader>,
}

impl Checked {
    fn is_recent(&self, now: Duration, date: SystemTime) -> bool {
        now.saturating_sub(self.at) <= CHECK_AGE
            && date
                .duration_since(self.date)
                .is_ok_and(|age| age <= CHECK_AGE)
    }
}

impl Signed {
    pub fn new(core: Arc<Core>, session: Arc<dyn AccountSession>) -> Self {
        Self {
            core,
            session,
            checked: Mutex::new(None),
        }
    }

    /// Asks the server whose session it is. A list alone does not say whether the session still
    /// works, so this comes first.
    pub fn check(&self) -> Result<Account, Error> {
        self.check_header(self.session.header())
    }

    fn check_header(&self, header: Result<SessionHeader, Error>) -> Result<Account, Error> {
        let (at, date) = (self.core.clock.now(), self.core.clock.date());
        let session = Fixed(header);
        let answer = self.core.check(&session).map_err(|fail| fail.error)?;
        let found = match answer {
            SessionCheck::SignedIn(account) => Some(account),
            SessionCheck::SignedOut | SessionCheck::NotAccepted => None,
        };
        let mut known = self.checked.lock().unwrap_or_else(PoisonError::into_inner);
        // Checks run side by side, and the answer to an earlier one can come last. The end of a
        // session counts from now on, whenever that check began, and stands against a check of the
        // same moment.
        let at = if found.is_some() {
            at
        } else {
            self.core.clock.now()
        };
        let is_newer = known
            .as_ref()
            .is_none_or(|last| last.at < at || (last.at == at && last.account.is_some()));
        if is_newer {
            *known = Some(Checked {
                account: found.clone(),
                at,
                date,
                header: session.0.ok(),
            });
        }
        drop(known);
        found.ok_or_else(|| Error::new(ErrorKind::Auth, "the ArtCraft sign-in has ended"))
    }

    /// The account of the last check, or of a new one when that is too old or the session had ended.
    pub fn account(&self) -> Result<Account, Error> {
        let (now, date) = (self.core.clock.now(), self.core.clock.date());
        let known = self.checked.lock().unwrap_or_else(PoisonError::into_inner);
        let recent = known
            .as_ref()
            .filter(|last| last.is_recent(now, date))
            .and_then(|last| last.account.clone());
        drop(known);
        recent.map_or_else(|| self.check(), Ok)
    }

    /// The session for requests about `account`.
    pub fn of<'a>(&'a self, account: &'a str) -> SessionOf<'a> {
        SessionOf {
            signed: self,
            account,
            cancel: None,
        }
    }

    /// The header was the one of the last check, and that check gave `account`.
    fn is_known(&self, header: &SessionHeader, account: &str) -> bool {
        let known = self.checked.lock().unwrap_or_else(PoisonError::into_inner);
        known.as_ref().is_some_and(|last| {
            let same_account = last.account.as_ref().is_some_and(|last| last.id == account);
            let same_header = last.header.as_ref().is_some_and(|last| last.is(header));
            same_account && same_header
        })
    }
}

/// Gives a header only when it belongs to one account. The person can sign in as somebody else between a
/// check and the request, and then the app gives another header, which is checked before it is used.
pub(crate) struct SessionOf<'a> {
    signed: &'a Signed,
    account: &'a str,
    cancel: Option<&'a CancelToken>,
}

impl<'a> SessionOf<'a> {
    pub(crate) fn with_cancel(mut self, cancel: &'a CancelToken) -> Self {
        self.cancel = Some(cancel);
        self
    }

    fn check_cancel(&self) -> Result<(), Error> {
        self.cancel.map_or(Ok(()), CancelToken::check)
    }
}

impl AccountSession for SessionOf<'_> {
    fn header(&self) -> Result<SessionHeader, Error> {
        self.check_cancel()?;
        let header = self.signed.session.header()?;
        self.check_cancel()?;
        if !self.signed.is_known(&header, self.account) {
            let account = self.signed.check_header(Ok(header.clone()))?;
            self.check_cancel()?;
            if account.id != self.account {
                return Err(other_account());
            }
        }
        Ok(header)
    }
}

/// What the app gave for one moment.
pub(crate) struct Fixed(pub Result<SessionHeader, Error>);

impl AccountSession for Fixed {
    fn header(&self) -> Result<SessionHeader, Error> {
        self.0.clone()
    }
}

/// The session belongs to another account than the one the call is about.
pub(crate) fn other_account() -> Error {
    Error::new(ErrorKind::OtherAccount, "the ArtCraft account has changed")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_check_is_old_when_either_clock_says_so() {
        let account = Some(Account::new("user_1", "mira"));
        let at = Duration::from_secs(100);
        let date = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let last = Checked {
            account,
            at,
            date,
            header: None,
        };
        let over = CHECK_AGE + Duration::from_secs(1);
        assert!(last.is_recent(at + CHECK_AGE, date + CHECK_AGE));
        assert!(!last.is_recent(at + over, date));
        assert!(!last.is_recent(at, date + over), "the computer slept");
        assert!(
            !last.is_recent(at, date - over),
            "the calendar was set back"
        );
    }
}
