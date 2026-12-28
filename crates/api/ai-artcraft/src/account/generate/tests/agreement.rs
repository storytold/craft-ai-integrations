//! The saved agreement.
use super::*;
use std::time::SystemTime;

/// Makes the consent file unusable: a folder stands where it has to be. The result undoes that.
fn block_consent(desk: &Desk) -> impl FnOnce() {
    let file = desk.folder.path().join(CONSENT);
    let bytes = fs::read(&file).unwrap();
    fs::remove_file(&file).unwrap();
    fs::create_dir_all(file.join("full")).unwrap();
    move || {
        fs::remove_dir_all(&file).unwrap();
        fs::write(file, bytes).unwrap();
    }
}

#[test]
fn an_agreement_that_cannot_be_changed_on_the_disk_is_in_force_no_more() {
    let desk = Desk::new(|_| {});
    let now = SystemTime::now();
    let agree = || {
        desk.records
            .allow(ConsentTerm::UntilRevoked, now, Actor::Person)
    };
    for change in [
        Records::forbid as fn(&Records) -> Result<(), Error>,
        |records| records.allow(ConsentTerm::OneDay, SystemTime::now(), Actor::Person),
    ] {
        agree().unwrap();
        assert!(desk.records.is_allowed(now));
        let unblock = block_consent(&desk);
        assert_eq!(change(&desk.records).unwrap_err().kind, ErrorKind::Storage);
        // The file has the old agreement again.
        unblock();
        assert!(!desk.records.is_allowed(now), "until one is saved");
        agree().unwrap();
        assert!(desk.records.is_allowed(now));
    }
}

#[test]
fn an_agreement_is_in_force_while_another_one_is_saved_and_not_while_it_is_taken_back() {
    let desk = Desk::new(|_| {});
    let now = SystemTime::now();
    desk.records
        .allow(ConsentTerm::UntilRevoked, now, Actor::Person)
        .unwrap();
    for at_once in [false, true] {
        let look = || {
            assert_eq!(desk.records.is_allowed(now), !at_once);
            Ok(())
        };
        desk.records.disk.change_agreement(at_once, look).unwrap();
        assert!(desk.records.is_allowed(now));
    }
}

#[test]
fn taking_the_agreement_back_does_not_wait_for_one_that_is_being_saved() {
    let desk = Desk::new(|_| {});
    let now = SystemTime::now();
    let records = &desk.records;
    records
        .allow(ConsentTerm::UntilRevoked, now, Actor::Person)
        .unwrap();
    std::thread::scope(|scope| {
        let mut taking_back = None;
        let save = || {
            taking_back = Some(scope.spawn(|| records.forbid()));
            // Nothing is written meanwhile, so only the call above can end the loop.
            while records.is_allowed(now) {
                std::thread::yield_now();
            }
            Ok(())
        };
        records.disk.change_agreement(false, save).unwrap();
        taking_back.unwrap().join().unwrap().unwrap();
    });
    assert!(!records.is_allowed(now));
}
