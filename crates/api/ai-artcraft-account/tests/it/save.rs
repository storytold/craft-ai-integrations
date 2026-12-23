use crate::fake::{Fake, LOGOUT, RefusingStore, SESSION, cut_off, key};
use craft_ai_artcraft_account::Session;
use craft_ai_core::{AiError, SecretRef, SecretString};
use craft_ai_native::secrets::{MemoryStore, SecretStore};

/// Saves without an error and still gives back an older session.
struct ShadowedStore;

impl SecretStore for ShadowedStore {
    fn name(&self) -> &'static str {
        "shadowed"
    }

    fn get(&self, _: &SecretRef) -> Result<Option<SecretString>, AiError> {
        Ok(Some(SecretString::new("needle-older")))
    }

    fn set(&self, _: &SecretRef, _: &SecretString) -> Result<(), AiError> {
        Ok(())
    }

    fn delete(&self, _: &SecretRef) -> Result<(), AiError> {
        Ok(())
    }
}

#[test]
fn a_save_that_leaves_an_older_session_in_use_fails() {
    let fake = Fake::new();
    let found = fake.sign_in().unwrap();
    let failed = found.confirm(&ShadowedStore, &key()).unwrap_err();
    assert!(!failed.error.message.contains("needle"));
    assert!(!fake.session_open());
}

#[test]
fn a_failed_save_ends_the_session() {
    let fake = Fake::new();
    let found = fake.sign_in().unwrap();
    assert!(fake.session_open());
    let failed = found.confirm(&RefusingStore, &key()).unwrap_err();
    assert!(failed.error.message.contains("could not store"));
    assert!(!failed.error.message.contains(SESSION));
    assert!(failed.still_open.is_none());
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
