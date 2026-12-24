use crate::fake::{CHECK, CREDITS, Fake, LOGOUT, SESSION, cut_off, json, key, status};
use crate::support::{Reply, Server, Step};
use craft_ai_artcraft_account::{AccountConfig, ArtCraftAccount, Session, SessionCheck, WebPage};
use craft_ai_core::{AiError, ErrorKind, SecretRef, SecretString};
use craft_ai_native::secrets::{MemoryStore, SecretStore};
use std::sync::Arc;
use std::time::Duration;

/// Password storage that holds a session and does not remove it.
struct KeepingStore {
    says_so: bool,
}

impl SecretStore for KeepingStore {
    fn name(&self) -> &'static str {
        "keeping"
    }

    fn get(&self, _: &SecretRef) -> Result<Option<SecretString>, AiError> {
        Ok(Some(SecretString::new(SESSION)))
    }

    fn set(&self, _: &SecretRef, _: &SecretString) -> Result<(), AiError> {
        Ok(())
    }

    fn delete(&self, _: &SecretRef) -> Result<(), AiError> {
        if self.says_so {
            let message = format!("could not remove {SESSION}");
            return Err(AiError::new(ErrorKind::Internal, message));
        }
        Ok(())
    }
}

fn saved() -> MemoryStore {
    let store = MemoryStore::new();
    store.set(&key(), &SecretString::new(SESSION)).unwrap();
    store
}

fn session() -> Session {
    Session::load(&saved(), &key()).unwrap().unwrap()
}

#[test]
fn a_check_tells_signed_in_signed_out_and_unknown_apart() {
    let fake = Fake::new()
        .then(CHECK, || {
            json(r#"{"success":true,"logged_in":false,"user":null}"#)
        })
        .then(CHECK, || status(401))
        .then(CHECK, || status(500))
        .then(CHECK, || {
            json(r#"{"success":true,"logged_in":true,"user":null}"#)
        });
    let check = || fake.account.check_session(&session());
    assert_eq!(check(), Ok(SessionCheck::SignedOut));
    assert_eq!(check(), Ok(SessionCheck::NotAccepted));
    // No usable answer is an error, so nobody is signed out by a server fault.
    assert_eq!(check().unwrap_err().kind, ErrorKind::Provider);
    assert_eq!(check().unwrap_err().kind, ErrorKind::Provider);
    let Ok(SessionCheck::SignedIn(account)) = check() else {
        panic!("signed in");
    };
    assert_eq!(account.username, "mira");
}

#[test]
fn the_balance_is_read_and_never_guessed() {
    let fake = Fake::new();
    let credits = fake.account.credits(&session()).unwrap();
    assert_eq!((credits.monthly, credits.banked), (312, 200));
    assert_eq!(credits.total, 512);

    let fake = Fake::new()
        .then(CREDITS, || status(401))
        .then(CREDITS, || json(r#"{"success":true,"monthly_credits":3}"#))
        .then(CREDITS, || json(r#"{"success":false}"#));
    let kinds = [ErrorKind::Auth, ErrorKind::Provider, ErrorKind::Provider];
    for kind in kinds {
        assert_eq!(fake.account.credits(&session()).unwrap_err().kind, kind);
    }
}

#[test]
fn signing_out_ends_the_session_then_removes_it() {
    let store = saved();
    let fake = Fake::new();
    fake.account.sign_out(&store, &key()).unwrap();
    assert_eq!(fake.asked(LOGOUT), 1);
    assert_eq!(fake.server.recorded()[0].header("session"), Some(SESSION));
    assert!(Session::load(&store, &key()).unwrap().is_none());
    fake.account.sign_out(&store, &key()).unwrap();
    assert_eq!(fake.asked(LOGOUT), 1);
}

#[test]
fn an_unconfirmed_sign_out_keeps_the_session_until_the_person_decides() {
    for answer in [cut_off, || status(500)] {
        let store = saved();
        let fake = Fake::new().then(LOGOUT, answer);
        assert!(!fake.account.sign_out(&store, &key()).unwrap_err().ended);
        assert!(Session::load(&store, &key()).unwrap().is_some());

        let before = fake.server.count();
        ArtCraftAccount::forget(&store, &key()).unwrap();
        assert!(Session::load(&store, &key()).unwrap().is_none());
        assert_eq!(fake.server.count(), before);
    }
}

#[test]
fn a_session_the_server_no_longer_accepts_can_still_be_signed_out() {
    let answers: [fn() -> Reply; 2] = [
        || status(401),
        || json(r#"{"success":true,"logged_in":false,"user":null}"#),
    ];
    for answer in answers {
        let store = saved();
        let fake = Fake::new().then(LOGOUT, || status(500)).then(CHECK, answer);
        fake.account.sign_out(&store, &key()).unwrap();
        assert!(Session::load(&store, &key()).unwrap().is_none());
    }
}

#[test]
fn signing_out_keeps_a_session_another_app_saved_meanwhile() {
    let store = Arc::new(saved());
    let other_app = Arc::clone(&store);
    let fake = Fake::new().then(LOGOUT, move || {
        let newer = SecretString::new("needle-newer");
        other_app.set(&key(), &newer).unwrap();
        json(r#"{"success":true}"#)
    });
    fake.account.sign_out(&*store, &key()).unwrap();
    let kept = store.get(&key()).unwrap().unwrap();
    assert_eq!(kept.expose(), "needle-newer");
}

#[test]
fn a_sign_out_that_only_failed_on_this_computer_says_so() {
    for says_so in [true, false] {
        let fake = Fake::new();
        let store = KeepingStore { says_so };
        let failed = fake.account.sign_out(&store, &key()).unwrap_err();
        assert!(failed.ended);
        assert!(!failed.error.message.contains(SESSION));
        assert_eq!(fake.asked(LOGOUT), 1);
    }
}

#[test]
fn a_session_goes_to_the_service_and_nowhere_else() {
    for base in [
        "https://api.storyteller.ai.evil.example",
        "http://api.storyteller.ai",
        "https://api.storyteller.ai/other",
        "https://user@api.storyteller.ai",
        "http://127.0.0.1:1/path",
        "",
    ] {
        assert!(
            ArtCraftAccount::new(AccountConfig::new(base)).is_err(),
            "{base}"
        );
    }
    let elsewhere = Server::start(|_| status(200));
    let target = elsewhere.url.clone();
    let fake = Fake::new().then(CHECK, move || {
        Reply::JsonWith(307, vec![("Location", target)], "{}".into())
    });
    assert!(fake.account.check_session(&session()).is_err());
    assert_eq!(elsewhere.count(), 0);
}

#[test]
fn the_service_and_the_website_are_the_real_ones() {
    let config = AccountConfig::default();
    assert_eq!(config.base, "https://api.storyteller.ai");
    assert!(ArtCraftAccount::new(config).is_ok());
    for (page, address) in [
        (
            WebPage::BuyCredits,
            "https://app.getartcraft.com/pricing#credits",
        ),
        (WebPage::AboutCredits, "https://app.getartcraft.com/pricing"),
        (WebPage::Account, "https://app.getartcraft.com/"),
        (WebPage::CreateAccount, "https://app.getartcraft.com/signup"),
        (WebPage::Library, "https://app.getartcraft.com/library"),
        (WebPage::Help, "https://getartcraft.com/support"),
    ] {
        assert_eq!(page.address(), address);
    }
}

#[test]
fn an_answer_that_never_finishes_is_given_up() {
    let hurried = |config: &mut AccountConfig| config.request_timeout = Duration::from_millis(500);
    let fake = Fake::with(hurried).then(CHECK, || {
        // Whole in the end, so only the time limit can refuse it.
        Reply::Sse(vec![
            Step::Send(r#"{"success":true,"#.into()),
            Step::Wait(5_000),
            Step::Send(r#""logged_in":false}"#.into()),
        ])
    });
    let error = fake.account.check_session(&session()).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Network);
}

#[test]
fn an_answer_that_is_too_large_is_refused_before_it_ends() {
    let patient = |config: &mut AccountConfig| config.request_timeout = Duration::from_secs(4);
    let fake = Fake::with(patient).then(CHECK, || {
        // Readable wherever it is cut, so only the size can refuse it. Reading on runs out of time.
        let start = r#"{"success":true,"logged_in":false}"#;
        let body = format!("{start}{}", " ".repeat(300 * 1024));
        Reply::Sse(vec![Step::Send(body), Step::Wait(8_000)])
    });
    let error = fake.account.check_session(&session()).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Provider);
}

#[test]
fn a_saved_value_that_cannot_be_a_session_is_not_sent() {
    let store = MemoryStore::new();
    let value = SecretString::new("needle\r\nx-other: 1");
    store.set(&key(), &value).unwrap();
    let error = Session::load(&store, &key()).unwrap_err();
    assert_eq!(error.kind, ErrorKind::InvalidRequest);
    assert!(!error.message.contains("needle"));
}
