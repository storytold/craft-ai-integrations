//! The person's agreement, in the consent file that the app's other AI features use.
use super::*;
use craft_ai_artcraft::account::{Clock, ErrorKind};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn at(second: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(second)
}

#[test]
fn an_agreement_ends_by_the_clock() {
    let studio = Studio::new();
    let records = &studio.records;
    assert!(!records.is_allowed(at(100)));
    records
        .allow(ConsentTerm::OneHour, at(100), Actor::Person)
        .unwrap();
    let covered = |second| records.is_allowed(at(second));
    assert!(covered(100) && covered(3699) && !covered(3700));

    let once = records.allow(ConsentTerm::ThisTime, at(100), Actor::Person);
    assert_eq!(once.unwrap_err().kind, ErrorKind::InvalidRequest);
    let automation = records.allow(ConsentTerm::UntilRevoked, at(100), Actor::Automation);
    assert_eq!(automation.unwrap_err().kind, ErrorKind::InvalidRequest);
    assert!(covered(3699) && !covered(3700), "neither changed it");

    records
        .allow(ConsentTerm::UntilRevoked, at(100), Actor::Person)
        .unwrap();
    assert!(covered(1 << 38), "a date past the year 10000");
    // A shorter one takes the place of a longer one.
    records
        .allow(ConsentTerm::OneHour, at(100), Actor::Person)
        .unwrap();
    assert!(!covered(3700));
    records.forbid().unwrap();
    assert!(!covered(100));
}

#[test]
fn an_agreement_is_for_one_account_in_the_file_of_the_app() {
    let studio = Studio::new();
    let theirs = studio.records_of(&Account::new("user_2", "mira"));
    for records in [&studio.records, &theirs] {
        records
            .allow(ConsentTerm::UntilRevoked, at(10), Actor::Person)
            .unwrap();
    }
    let shown = studio.records.disclosure("A red fox");
    let file = consent(studio.folder.path());
    let ledger = file.load().unwrap();
    assert!(!ledger.needs_consent(&shown, 10));
    assert_eq!(ledger.records.len(), 2);

    // The settings of the app show the list of agreements, and take one back there.
    file.change(|ledger| ledger.revoke(&shown.app, &shown.connection))
        .unwrap();
    assert!(!studio.records.is_allowed(at(10)));
    assert!(theirs.is_allowed(at(10)));
}

#[test]
fn a_disclosure_has_the_length_of_the_description_and_not_its_text() {
    let studio = Studio::new();
    let shown = studio.records.disclosure("A red fox");
    assert_eq!(shown.destination, "https://api.storyteller.ai");
    assert_eq!(shown.items.len(), 1);
    assert_eq!(shown.items[0].bytes, Some(9));
    assert!(!format!("{shown:?}").contains("fox"));
}

#[test]
fn a_consent_file_that_cannot_be_read_allows_nothing() {
    let studio = Studio::new();
    let file = consent(studio.folder.path());
    for text in ["", "[", "{\"records\": 1}"] {
        studio
            .records
            .allow(ConsentTerm::UntilRevoked, at(10), Actor::Person)
            .unwrap();
        assert!(studio.records.is_allowed(at(10)));
        std::fs::write(file.path(), text).unwrap();
        assert!(!studio.records.is_allowed(at(10)), "{text}");
    }
}

#[test]
fn an_approval_for_one_time_does_not_rest_on_the_saved_agreement() {
    let studio = Studio::new();
    studio
        .records
        .allow(
            ConsentTerm::UntilRevoked,
            studio.clock.date(),
            Actor::Person,
        )
        .unwrap();
    let approval = studio.approval();
    studio.records.forbid().unwrap();
    let sent = studio.submit(approval).unwrap();
    assert!(matches!(sent, Submitted::Started(_)));
    assert_eq!(studio.paid(), 1);
}

#[test]
fn an_agreement_that_ended_or_was_taken_back_voids_the_approval() {
    let studio = Studio::new();
    let approve = || {
        studio
            .quote()
            .approve("A red fox", None, Actor::Person)
            .unwrap()
    };
    let agree = |term| {
        studio
            .records
            .allow(term, studio.clock.date(), Actor::Person)
            .unwrap();
    };
    agree(ConsentTerm::OneHour);
    studio.clock.pause(Duration::from_secs(3590), None);
    let approval = approve();
    studio.clock.pause(Duration::from_secs(10), None);
    let refused = studio.submit(approval).unwrap_err();
    assert_eq!(refused, NotSent::NoPermission);

    agree(ConsentTerm::UntilRevoked);
    let approval = approve();
    studio.records.forbid().unwrap();
    let refused = studio.submit(approval).unwrap_err();
    assert_eq!(refused, NotSent::NoPermission);

    // It is taken back while ArtCraft is asked for the balance.
    agree(ConsentTerm::UntilRevoked);
    let approval = approve();
    let records = studio.records.clone();
    studio.answer(move |request| {
        if request.path == CREDITS {
            records.forbid().unwrap();
        }
        None
    });
    let refused = studio.submit(approval).unwrap_err();
    assert_eq!(refused, NotSent::NoPermission);
    assert_eq!(studio.paid(), 0);
}
