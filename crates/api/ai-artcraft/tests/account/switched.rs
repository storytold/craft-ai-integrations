//! The app's sign-in changes while a call runs.
use super::*;
use craft_ai_artcraft::account::generate::Privacy;
use craft_ai_artcraft::account::{AccountSession, ErrorKind, SessionHeader};
use craft_ai_core::SecretString;
use std::sync::atomic::{AtomicUsize, Ordering};

/// A renewed session of the same account.
const RENEWED: &str = "needle-renewed";
/// A session of `user_2`.
const OTHER: &str = "needle-other";

/// What the app gives. Empty after a sign-out.
#[derive(Clone)]
struct SignIn(Arc<Mutex<&'static str>>);

impl SignIn {
    fn change(&self, session: &'static str) {
        *self.0.lock().unwrap() = session;
    }
}

impl AccountSession for SignIn {
    fn header(&self) -> Result<SessionHeader, Error> {
        SessionHeader::website(&SecretString::new(*self.0.lock().unwrap()))
    }
}

/// A generator whose sign-in changes to `next` when the service is asked for `path`.
fn changed_at(path: &'static str, next: &'static str) -> (Studio, Generator) {
    let mut studio = Studio::new();
    let sign_in = SignIn(Arc::new(Mutex::new(SESSION)));
    let session = Arc::new(sign_in.clone());
    let generator = studio.account.generator(session, &studio.records);
    studio.generator = generator.clone();
    studio.answer(move |request| {
        if request.path == path {
            sign_in.change(next);
        }
        match request.header("session").filter(|_| request.path == CHECK) {
            Some(RENEWED) => Some(signed_in("mira")),
            Some(OTHER) => {
                let user = json!({ "user_token": "user_2", "username": "noor" });
                let body = json!({ "success": true, "logged_in": true, "user": user });
                Some(json(&body.to_string()))
            }
            _ => None,
        }
    });
    (studio, generator)
}

#[test]
fn the_credits_of_another_account_are_never_spent() {
    // The balance is the last question before the paid request.
    for path in [CHECK, COST, CREDITS] {
        for (next, why) in [(OTHER, NotSent::OtherAccount), ("", NotSent::SignedOut)] {
            let (studio, _) = changed_at(path, next);
            assert_eq!(studio.press().unwrap_err(), why, "{path}");
            assert_eq!(studio.paid(), 0, "{path}");
            assert!(studio.records.jobs().unwrap().jobs.is_empty(), "{path}");
        }
    }
}

/// Signed in for so many headers, and signed out after them.
struct EndsAfter(AtomicUsize);

impl AccountSession for EndsAfter {
    fn header(&self) -> Result<SessionHeader, Error> {
        let left = self.0.fetch_sub(1, Ordering::SeqCst);
        SessionHeader::website(&SecretString::new(if left > 0 { SESSION } else { "" }))
    }
}

#[test]
fn a_sign_out_while_the_connection_opens_stops_the_request() {
    let studio = Studio::new();
    // The catalog takes two headers. The check, balance, and paid request take one each.
    for (headers, paid) in [(5, 0), (6, 1)] {
        let session = Arc::new(EndsAfter(AtomicUsize::new(headers)));
        let generator = studio.account.generator(session, &studio.records);
        let quote = generator.quote(&settings(), &CancelToken::new()).unwrap();
        let approval = quote
            .approve("A red fox", Some(ConsentTerm::ThisTime), Actor::Person)
            .unwrap();
        let sent = generator.submit(approval, &CancelToken::new());
        assert_eq!(sent.is_ok(), paid == 1, "{sent:?}");
        assert_eq!(studio.paid(), paid);
    }
}

#[test]
fn the_models_of_another_account_are_not_read() {
    let (studio, generator) = changed_at(COST, OTHER);
    studio.quote();
    let refused = generator.models(&CancelToken::new()).unwrap_err();
    assert_eq!(refused.kind, ErrorKind::OtherAccount);
    assert_eq!(studio.asked(MODELS), 1);
}

#[test]
fn a_download_waits_for_its_own_account() {
    for (next, why) in [("", ErrorKind::Auth), (OTHER, ErrorKind::OtherAccount)] {
        let (studio, generator) = changed_at(CHECK, next);
        let id = studio.write(json!({
            "stage": "finished",
            "job": "needle_job",
            "media": "needle_media",
            "private": "yes",
        }));
        let stopped = generator.advance(&id, &CancelToken::new()).unwrap_err();
        assert_eq!(stopped.kind, why);
        assert_eq!(studio.state(&id), JobState::Finished { why: None });
    }
}

#[test]
fn a_renewed_session_of_the_same_account_pays() {
    let (studio, _) = changed_at(CREDITS, RENEWED);
    assert!(matches!(studio.press(), Ok(Submitted::Started(_))));
    let paid = studio.requests_to(GENERATE);
    assert_eq!(paid.len(), 1);
    assert_eq!(paid[0].header("session"), Some(RENEWED));
}

#[test]
fn a_picture_waits_for_its_own_account_to_be_marked_private() {
    for (next, why) in [("", ErrorKind::Auth), (OTHER, ErrorKind::OtherAccount)] {
        let (studio, generator) = changed_at(JOB, next);
        let id = studio.started().id;
        let stopped = generator.advance(&id, &CancelToken::new()).unwrap_err();
        assert_eq!((stopped.kind, studio.asked(PRIVATE)), (why, 0));
        let job = studio.records.job(&id).unwrap().unwrap();
        assert_eq!(job.private, Privacy::NotYet);
        studio
            .restarted()
            .follow(&id, &CancelToken::new(), &mut |_| {})
            .unwrap();
        let job = studio.records.job(&id).unwrap().unwrap();
        assert_eq!(job.private, Privacy::Private);
    }
}
