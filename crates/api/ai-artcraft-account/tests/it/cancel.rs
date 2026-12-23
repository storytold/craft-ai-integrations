use crate::fake::{CHECK, Fake, LOGOUT, approved, cut_off, pending, signed_in, state, status};
use craft_ai_artcraft_account::{CancelToken, EndReason};

#[test]
fn a_cancel_before_the_first_question_asks_nothing() {
    let fake = Fake::new();
    let cancel = CancelToken::new();
    cancel.cancel();
    let ended = fake.sign_in_with(&cancel, &mut |_| {}).unwrap_err();
    assert_eq!(ended.reason, EndReason::Cancelled);
    assert_eq!(fake.polled(), 0);
}

#[test]
fn a_cancel_while_a_question_is_out_stops_the_questions() {
    let answers = [
        pending,
        || state("failed", "user_declined"),
        || state("failed", "expired"),
        || status(401),
    ];
    for answer in answers {
        let cancel = CancelToken::new();
        let press = cancel.clone();
        let fake = Fake::new().poll(move || {
            press.cancel();
            answer()
        });
        let ended = fake.sign_in_with(&cancel, &mut |_| {}).unwrap_err();
        assert_eq!(ended.reason, EndReason::Cancelled);
        assert_eq!((fake.polled(), fake.asked(LOGOUT)), (1, 0));
    }
}

#[test]
fn an_approval_that_arrives_after_the_cancel_is_ended() {
    let cancel = CancelToken::new();
    let press = cancel.clone();
    let fake = Fake::new().poll(move || {
        press.cancel();
        approved()
    });
    let ended = fake.sign_in_with(&cancel, &mut |_| {}).unwrap_err();
    assert_eq!(ended.reason, EndReason::Cancelled);
    assert!(ended.still_open.is_none());
    assert!(!fake.session_open());
    // The cancelled account is not looked up.
    assert_eq!(fake.asked(CHECK), 0);
}

#[test]
fn a_session_in_an_answer_lost_before_the_cancel_is_collected_and_ended() {
    let cancel = CancelToken::new();
    let press = cancel.clone();
    let fake = Fake::new().poll(move || {
        press.cancel();
        cut_off()
    });
    let ended = fake.sign_in_with(&cancel, &mut |_| {}).unwrap_err();
    assert_eq!(ended.reason, EndReason::Cancelled);
    assert_eq!((fake.polled(), fake.asked(LOGOUT)), (2, 1));
    assert!(!ended.maybe_open);
    assert!(!fake.session_open());
}

#[test]
fn a_cancel_that_cannot_collect_a_lost_answer_says_so() {
    let cancel = CancelToken::new();
    let press = cancel.clone();
    let mut fake = Fake::new().poll(move || {
        press.cancel();
        cut_off()
    });
    for _ in 0..3 {
        fake = fake.poll(cut_off);
    }
    let ended = fake.sign_in_with(&cancel, &mut |_| {}).unwrap_err();
    assert_eq!(ended.reason, EndReason::Cancelled);
    assert_eq!(fake.polled(), 4);
    assert!(ended.maybe_open);
}

#[test]
fn a_cancel_while_the_account_is_looked_up_ends_the_session() {
    let cancel = CancelToken::new();
    let press = cancel.clone();
    let fake = Fake::new().then(CHECK, move || {
        press.cancel();
        signed_in("mira")
    });
    let ended = fake.sign_in_with(&cancel, &mut |_| {}).unwrap_err();
    assert_eq!(ended.reason, EndReason::Cancelled);
    assert!(!fake.session_open());
}

#[test]
fn a_session_that_cannot_be_ended_is_given_back_to_try_again() {
    let cancel = CancelToken::new();
    let press = cancel.clone();
    let mut fake = Fake::new().poll(move || {
        press.cancel();
        approved()
    });
    for _ in 0..3 {
        fake = fake.then(LOGOUT, cut_off);
    }
    let ended = fake.sign_in_with(&cancel, &mut |_| {}).unwrap_err();
    assert_eq!(ended.reason, EndReason::Cancelled);
    assert_eq!(fake.asked(LOGOUT), 3);
    assert!(fake.session_open());

    ended.still_open.unwrap().end().unwrap();
    assert!(!fake.session_open());
}

#[test]
fn ending_a_session_is_tried_more_than_once() {
    let fake = Fake::new().then(LOGOUT, || status(500));
    fake.sign_in().unwrap().reject().unwrap();
    assert!(!fake.session_open());
}
