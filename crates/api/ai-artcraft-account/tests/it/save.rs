use crate::fake::{Fake, LOGOUT, RefusingStore, SESSION, cut_off, key};
use craft_ai_artcraft_account::Session;
use craft_ai_core::{AiError, ErrorKind, SecretRef, SecretString};
use craft_ai_native::secrets::{LayeredStore, MemoryStore, SecretStore};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const EARLIER: &str = "needle-earlier";

/// Password storage that holds one value and fails where a test says so.
#[derive(Default)]
struct FaultyStore {
    held: MemoryStore,
    /// The answers to the next calls: true refuses. No answers left means yes.
    reads: Mutex<Vec<bool>>,
    writes: Mutex<Vec<bool>>,
    /// Always given back in place of the held value.
    shadow: Option<&'static str>,
    /// What another app saves right after every write.
    other_app: Option<&'static str>,
    /// The next write removes the held value and then fails.
    loses_next: AtomicBool,
}

impl FaultyStore {
    fn holding(value: Option<&str>) -> Self {
        let store = Self::default();
        if let Some(value) = value {
            store.held.set(&key(), &SecretString::new(value)).unwrap();
        }
        store
    }

    fn reads(self, refused: &[bool]) -> Self {
        *self.reads.lock().unwrap() = refused.iter().rev().copied().collect();
        self
    }

    fn writes(self, refused: &[bool]) -> Self {
        *self.writes.lock().unwrap() = refused.iter().rev().copied().collect();
        self
    }

    fn held(&self) -> Option<String> {
        let held = self.held.get(&key()).unwrap();
        held.map(|value| value.expose().to_owned())
    }

    /// Refuses with a message that repeats what the store holds.
    fn next(&self, answers: &Mutex<Vec<bool>>) -> Result<(), AiError> {
        if answers.lock().unwrap().pop() == Some(true) {
            let message = format!("refused near {:?}", self.held());
            return Err(AiError::new(ErrorKind::Internal, message));
        }
        Ok(())
    }
}

impl SecretStore for FaultyStore {
    fn name(&self) -> &'static str {
        "faulty"
    }

    fn get(&self, key: &SecretRef) -> Result<Option<SecretString>, AiError> {
        self.next(&self.reads)?;
        match self.shadow {
            Some(value) => Ok(Some(SecretString::new(value))),
            None => self.held.get(key),
        }
    }

    fn set(&self, key: &SecretRef, value: &SecretString) -> Result<(), AiError> {
        self.next(&self.writes)?;
        if self.loses_next.swap(false, Ordering::SeqCst) {
            self.held.delete(key)?;
            return Err(AiError::new(ErrorKind::Internal, "the value was lost"));
        }
        let newer = self.other_app.map(SecretString::new);
        self.held.set(key, newer.as_ref().unwrap_or(value))
    }

    fn delete(&self, key: &SecretRef) -> Result<(), AiError> {
        self.next(&self.writes)?;
        self.held.delete(key)
    }
}

/// One place of a store made of several, which the test can still look into.
struct Shared(Arc<FaultyStore>);

impl SecretStore for Shared {
    fn name(&self) -> &'static str {
        self.0.name()
    }

    fn get(&self, key: &SecretRef) -> Result<Option<SecretString>, AiError> {
        self.0.get(key)
    }

    fn set(&self, key: &SecretRef, value: &SecretString) -> Result<(), AiError> {
        self.0.set(key, value)
    }

    fn delete(&self, key: &SecretRef) -> Result<(), AiError> {
        self.0.delete(key)
    }
}

#[test]
fn a_save_that_cannot_be_read_back_puts_the_store_back() {
    let (once, always) = ([false, true], [false, true, true, true, true]);
    let cases = [
        (None, &once[..]),
        (None, &always[..]),
        (Some(EARLIER), &once[..]),
        (Some(EARLIER), &always[..]),
    ];
    for (earlier, reads) in cases {
        let fake = Fake::new();
        let store = FaultyStore::holding(earlier).reads(reads);
        let failed = fake.sign_in().unwrap().confirm(&store, &key()).unwrap_err();
        assert!(!failed.error.message.contains("needle"));
        assert!(failed.still_open.is_none() && failed.not_restored.is_none());
        assert_eq!(store.held().as_deref(), earlier);
        // Only the new session is ended.
        assert!(!fake.session_open());
        assert_eq!(fake.ended(), [SESSION]);
    }
}

#[test]
fn a_session_that_is_neither_saved_nor_ended_is_not_left_in_the_store() {
    let mut fake = Fake::new();
    for _ in 0..3 {
        fake = fake.then(LOGOUT, cut_off);
    }
    let store = FaultyStore::holding(None).reads(&[false, true, true]);
    let failed = fake.sign_in().unwrap().confirm(&store, &key()).unwrap_err();
    assert!(failed.still_open.is_some());
    assert!(fake.session_open());
    assert_eq!(store.held(), None);
}

#[test]
fn nothing_is_written_to_a_store_that_cannot_be_read() {
    let fake = Fake::new();
    // A write would be refused with another outcome: the store could not be put back.
    let store = FaultyStore::holding(Some(EARLIER))
        .reads(&[true])
        .writes(&[true, true]);
    let failed = fake.sign_in().unwrap().confirm(&store, &key()).unwrap_err();
    assert!(failed.not_restored.is_none());
    assert_eq!(store.writes.lock().unwrap().len(), 2);
    assert_eq!(store.held().as_deref(), Some(EARLIER));
    assert!(!fake.session_open());
}

#[test]
fn a_store_that_cannot_be_put_back_is_reported() {
    // The store shows what it holds, or lets nobody look.
    let cases = [
        (&[false, true][..], [false, true, true]),
        (&[false, true, true, true, true][..], [false, false, true]),
    ];
    for (reads, writes) in cases {
        let fake = Fake::new();
        let store = FaultyStore::holding(Some(EARLIER))
            .reads(reads)
            .writes(&writes);
        let failed = fake.sign_in().unwrap().confirm(&store, &key()).unwrap_err();
        assert!(!format!("{failed:?}").contains("needle"));
        // The new session is ended. The earlier one is given back, and not ended without asking.
        assert_eq!(fake.ended(), [SESSION]);
        let lost = failed.not_restored.unwrap();
        lost.earlier.unwrap().end().unwrap();
        assert_eq!(fake.ended(), [SESSION, EARLIER]);
    }
}

#[test]
fn an_earlier_session_that_is_back_in_the_store_is_not_offered_for_ending() {
    let fake = Fake::new();
    let store = FaultyStore::holding(Some(EARLIER))
        .reads(&[false, true])
        .writes(&[false, true]);
    let failed = fake.sign_in().unwrap().confirm(&store, &key()).unwrap_err();
    assert_eq!(store.held().as_deref(), Some(EARLIER));
    // The removal was refused, so a copy could be left elsewhere.
    assert!(failed.not_restored.unwrap().earlier.is_none());
}

#[test]
fn a_save_that_leaves_an_older_session_in_use_fails() {
    let fake = Fake::new();
    let mut store = FaultyStore::holding(None);
    store.shadow = Some(EARLIER);
    let failed = fake.sign_in().unwrap().confirm(&store, &key()).unwrap_err();
    assert!(failed.not_restored.is_none());
    // The hidden place keeps no ended session and gets no copy of the one in use.
    assert_eq!(store.held(), None);
    assert_eq!(fake.ended(), [SESSION]);
}

#[test]
fn a_session_saved_behind_the_earlier_one_is_removed() {
    let fake = Fake::new();
    let first = Arc::new(FaultyStore::holding(Some(EARLIER)).writes(&[true]));
    let second = Arc::new(FaultyStore::default());
    let both: Vec<Box<dyn SecretStore>> = vec![
        Box::new(Shared(Arc::clone(&first))),
        Box::new(Shared(Arc::clone(&second))),
    ];
    let store = LayeredStore::new(both);
    let failed = fake.sign_in().unwrap().confirm(&store, &key()).unwrap_err();
    assert!(failed.not_restored.is_none());
    assert_eq!(first.held().as_deref(), Some(EARLIER));
    assert_eq!(second.held(), None);
}

#[test]
fn a_refused_save_does_not_remove_the_earlier_session() {
    let fake = Fake::new();
    let store = FaultyStore::holding(Some(EARLIER))
        .reads(&[false, true, true, true])
        .writes(&[true, false, true]);
    let failed = fake.sign_in().unwrap().confirm(&store, &key()).unwrap_err();
    assert!(failed.not_restored.is_none());
    assert_eq!(store.held().as_deref(), Some(EARLIER));
}

#[test]
fn an_earlier_session_that_a_failed_write_removed_is_put_back() {
    let fake = Fake::new();
    let store = FaultyStore::holding(Some(EARLIER));
    store.loses_next.store(true, Ordering::SeqCst);
    let failed = fake.sign_in().unwrap().confirm(&store, &key()).unwrap_err();
    assert!(failed.not_restored.is_none());
    assert_eq!(store.held().as_deref(), Some(EARLIER));
    assert_eq!(fake.ended(), [SESSION]);
}

#[test]
fn a_session_another_app_saved_meanwhile_stays() {
    for earlier in [None, Some(EARLIER)] {
        let fake = Fake::new();
        let mut store = FaultyStore::holding(earlier).writes(&[false, true]);
        store.other_app = Some("needle-newer");
        let failed = fake.sign_in().unwrap().confirm(&store, &key()).unwrap_err();
        assert_eq!(store.held().as_deref(), Some("needle-newer"));
        // One write, and none to put anything back.
        assert_eq!(store.writes.lock().unwrap().len(), 1);
        assert_eq!(fake.ended(), [SESSION]);
        // The earlier session is no longer saved anywhere, so it is given back.
        let lost = failed.not_restored.and_then(|lost| lost.earlier);
        assert_eq!(lost.is_some(), earlier.is_some());
    }
}

#[test]
fn a_replaced_session_is_ended_after_the_new_one_is_saved() {
    let store = FaultyStore::holding(Some(EARLIER));
    let fake = Fake::new();
    let saved = fake.sign_in().unwrap().confirm(&store, &key()).unwrap();
    assert!(saved.replaced.is_none());
    assert_eq!(saved.account.username, "mira");
    assert_eq!(fake.ended(), [EARLIER]);
    assert!(fake.session_open());
    assert_eq!(store.held().as_deref(), Some(SESSION));

    // The same session again replaces nothing, so nothing is ended.
    let fake = Fake::new();
    let saved = fake.sign_in().unwrap().confirm(&store, &key()).unwrap();
    assert!(saved.replaced.is_none());
    assert!(fake.ended().is_empty());
}

#[test]
fn a_replaced_session_that_cannot_be_ended_is_given_back() {
    let mut fake = Fake::new();
    for _ in 0..3 {
        fake = fake.then(LOGOUT, cut_off);
    }
    let store = FaultyStore::holding(Some(EARLIER));
    let saved = fake.sign_in().unwrap().confirm(&store, &key()).unwrap();
    assert!(!format!("{saved:?}").contains("needle"));
    assert_eq!(store.held().as_deref(), Some(SESSION));
    assert!(fake.ended().is_empty());
    saved.replaced.unwrap().end().unwrap();
    assert_eq!(fake.ended(), [EARLIER]);
    assert!(fake.session_open());
}

#[test]
fn a_failed_save_ends_the_session() {
    let fake = Fake::new();
    let found = fake.sign_in().unwrap();
    assert!(fake.session_open());
    let failed = found.confirm(&RefusingStore, &key()).unwrap_err();
    assert!(failed.error.message.contains("could not store"));
    assert!(!failed.error.message.contains(SESSION));
    assert!(failed.still_open.is_none() && failed.not_restored.is_none());
    assert!(!fake.session_open());
}

#[test]
fn a_failed_save_that_cannot_be_ended_says_so() {
    let mut fake = Fake::new();
    for _ in 0..3 {
        fake = fake.then(LOGOUT, cut_off);
    }
    let found = fake.sign_in().unwrap();
    let failed = found.confirm(&RefusingStore, &key()).unwrap_err();
    assert!(fake.session_open());
    failed.still_open.unwrap().end().unwrap();
    assert!(!fake.session_open());
}

#[test]
fn an_account_that_is_not_theirs_is_ended_and_not_saved() {
    let store = MemoryStore::new();
    let fake = Fake::new();
    fake.sign_in().unwrap().reject().unwrap();
    assert!(!fake.session_open());

    // Closing the question without an answer does the same.
    let fake = Fake::new();
    drop(fake.sign_in().unwrap());
    assert!(!fake.session_open());
    assert!(Session::load(&store, &key()).unwrap().is_none());
}
