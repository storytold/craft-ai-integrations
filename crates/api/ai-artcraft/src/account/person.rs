//! Whose session it is, and the credits of the account.
use serde_json::Value;

/// Longer than any name or identifier the server gives.
const MAX_TEXT: usize = 256;

/// Whose account it is.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Account {
    /// The server's identifier. It tells two accounts apart and is not a secret.
    pub id: String,
    /// The name to show, as in `@mira`.
    pub username: String,
}

impl Account {
    /// For an account that the app already knows from its own sign-in.
    pub fn new(id: impl Into<String>, username: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            username: username.into(),
        }
    }

    pub(crate) fn read(body: &Value) -> Option<Self> {
        // The server allows ASCII names only, so a hidden or look-alike character is refused.
        Some(Self {
            id: plain_text(body.pointer("/user/user_token")?)?,
            username: plain_text(body.pointer("/user/username")?)?,
        })
    }
}

/// A name or an identifier of visible ASCII characters.
fn plain_text(value: &Value) -> Option<String> {
    let text = value.as_str()?;
    let plain = text.bytes().all(|b| b.is_ascii_graphic());
    (plain && !text.is_empty() && text.len() <= MAX_TEXT).then(|| text.to_owned())
}

/// What the server says about a session.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SessionCheck {
    /// The session is valid for this account.
    SignedIn(Account),
    /// Expired, ended, or the account is not allowed in. The server gives one answer for all.
    SignedOut,
    /// The server cannot read the session at all.
    NotAccepted,
}

/// The credit balance. The server spends monthly credits before banked ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Credits {
    /// Credits granted without a purchase or plan.
    pub free: u64,
    /// From the plan, renewed each month.
    pub monthly: u64,
    /// Bought.
    pub banked: u64,
    /// The balance the service reports as available to spend.
    pub total: u64,
}

impl Credits {
    pub(crate) fn read(body: &Value) -> Option<Self> {
        let amount = |field: &str| body.get(field)?.as_u64();
        Some(Self {
            free: amount("free_credits")?,
            monthly: amount("monthly_credits")?,
            banked: amount("banked_credits")?,
            total: amount("sum_total_credits")?,
        })
    }
}
