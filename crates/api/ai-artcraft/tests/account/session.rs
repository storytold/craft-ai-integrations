//! The session that an app gives, whatever way the person signed in.
use super::*;
use crate::fake::status;
use craft_ai_artcraft::account::{AccountSession, ErrorKind, SessionCheck, SessionHeader};
use craft_ai_core::SecretString;
use std::sync::atomic::{AtomicU32, Ordering};

/// A sign-in that gives a new token for every request, until it fails.
struct Renewed {
    tokens: AtomicU32,
    /// How many tokens there are, and the error after them.
    ends: Option<(u32, ErrorKind)>,
}

impl Renewed {
    fn new(ends: Option<(u32, ErrorKind)>) -> Arc<Self> {
        let tokens = AtomicU32::new(0);
        Arc::new(Self { tokens, ends })
    }
}

impl AccountSession for Renewed {
    fn header(&self) -> Result<SessionHeader, Error> {
        let number = self.tokens.fetch_add(1, Ordering::SeqCst);
        match self.ends {
            Some((last, kind)) if number >= last => Err(Error::new(kind, "no token")),
            _ => SessionHeader::bearer(&SecretString::new(format!("needle-{number}"))),
        }
    }
}

fn with_bearer(studio: &Studio) {
    studio.answer(|request| {
        let bearer = request.header("authorization").unwrap_or_default();
        let ours = bearer.starts_with("Bearer needle-") && request.header("session").is_none();
        (request.path == CHECK).then(|| if ours { signed_in("mira") } else { status(401) })
    });
}

#[test]
fn every_request_asks_the_sign_in_for_its_header() {
    let studio = Studio::new();
    with_bearer(&studio);
    let generator = studio
        .account
        .generator(Renewed::new(None), &studio.records);
    let quote = generator.quote(&settings(), &CancelToken::new()).unwrap();
    let approval = quote
        .approve("A red fox", Some(ConsentTerm::ThisTime), Actor::Person)
        .unwrap();
    let sent = generator.submit(approval, &CancelToken::new()).unwrap();
    assert!(matches!(sent, Submitted::Started(_)), "{sent:?}");
    // A new token is asked about before it pays or reads the balance. The price is asked for without one.
    let bearers: Vec<(String, Option<String>)> = studio
        .server
        .recorded()
        .iter()
        .map(|request| {
            let bearer = request.header("authorization").map(str::to_owned);
            (request.path.clone(), bearer)
        })
        .collect();
    let bearer = |number: u32| Some(format!("Bearer needle-{number}"));
    let expected = [
        (CHECK, bearer(0)),
        (MODELS, bearer(0)),
        (COST, None),
        (CHECK, bearer(1)),
        (CHECK, bearer(2)),
        (MODELS, bearer(2)),
        (COST, None),
        (CHECK, bearer(3)),
        (CREDITS, bearer(3)),
        (CHECK, bearer(4)),
        // The connection for the paid request is open, and the sign-in is looked at for the last time.
        (CHECK, bearer(5)),
        (GENERATE, bearer(4)),
    ];
    assert_eq!(
        bearers,
        expected.map(|(path, bearer)| (path.to_owned(), bearer))
    );
}

/// The token for the paid request cannot be had.
#[test]
fn nothing_is_paid_for_when_the_sign_in_gives_no_header() {
    for kind in [ErrorKind::Network, ErrorKind::Auth] {
        let studio = Studio::new();
        with_bearer(&studio);
        let session = Renewed::new(Some((4, kind)));
        let generator = studio.account.generator(session, &studio.records);
        let quote = generator.quote(&settings(), &CancelToken::new()).unwrap();
        let approval = quote
            .approve("A red fox", Some(ConsentTerm::ThisTime), Actor::Person)
            .unwrap();
        let refused = generator.submit(approval, &CancelToken::new()).unwrap_err();
        match kind {
            ErrorKind::Auth => assert_eq!(refused, NotSent::SignedOut),
            _ => assert!(matches!(refused, NotSent::Unreachable(_)), "{refused:?}"),
        }
        assert_eq!(studio.paid(), 0);
        assert!(
            studio.records.jobs().unwrap().jobs.is_empty(),
            "no record is left"
        );
    }
}

#[test]
fn a_check_tells_an_ended_session_from_one_that_cannot_be_read() {
    let studio = Studio::new();
    let check = |session: &dyn AccountSession| studio.account.check_session(session);
    assert_eq!(check(&Website).unwrap(), SessionCheck::SignedIn(mira()));
    let ended = Renewed::new(Some((0, ErrorKind::Auth)));
    assert_eq!(check(&ended).unwrap(), SessionCheck::SignedOut);
    assert_eq!(studio.asked(CHECK), 1, "the app's own sign-in had ended");

    let ended = || json(r#"{"success":true,"logged_in":false}"#);
    studio.always(CHECK, ended);
    assert_eq!(check(&Website).unwrap(), SessionCheck::SignedOut);
    studio.always(CHECK, || status(401));
    assert_eq!(check(&Website).unwrap(), SessionCheck::NotAccepted);
    // A page of a proxy says nothing about the session.
    studio.always(CHECK, || Reply::Json(401, "<html>no</html>".to_owned()));
    assert_eq!(check(&Website).unwrap_err().kind, ErrorKind::Provider);
    studio.always(CHECK, || json(r#"{"success":true}"#));
    assert_eq!(check(&Website).unwrap_err().kind, ErrorKind::Provider);
}

#[test]
fn an_unknown_balance_is_an_error_and_not_zero() {
    let studio = Studio::new();
    let read = || studio.account.credits(&Website);
    let credits = read().unwrap();
    let parts = (credits.free, credits.monthly, credits.banked);
    assert_eq!((parts, credits.total), ((0, 312, 200), 512));
    studio.always(CREDITS, || json(r#"{"success":true}"#));
    assert_eq!(read().unwrap_err().kind, ErrorKind::Provider);
    studio.always(CREDITS, || status(401));
    assert_eq!(read().unwrap_err().kind, ErrorKind::Auth);
}
