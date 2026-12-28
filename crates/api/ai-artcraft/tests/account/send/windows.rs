//! Presses that other windows and other pictures stop.
use super::*;

#[test]
fn a_cancel_works_until_the_request_goes_out() {
    let studio = Studio::new();
    let cancel = CancelToken::new();
    cancel.cancel();
    assert_eq!(
        studio
            .generator
            .submit(studio.approval(), &cancel)
            .unwrap_err(),
        NotSent::Cancelled
    );

    for path in [CHECK, MODELS, COST, CREDITS] {
        let approval = studio.approval();
        let cancel = CancelToken::new();
        let stop = cancel.clone();
        studio.answer(move |request| {
            if request.path == path {
                stop.cancel();
            }
            None
        });
        assert_eq!(
            studio.generator.submit(approval, &cancel).unwrap_err(),
            NotSent::Cancelled,
            "{path}"
        );
        studio.answer(|_| None);
    }
    assert_eq!(studio.paid(), 0);

    let approval = studio.approval();
    let cancel = CancelToken::new();
    let stop = cancel.clone();
    studio.answer(move |request| {
        if request.path == GENERATE {
            stop.cancel();
        }
        None
    });
    assert!(
        matches!(
            studio.generator.submit(approval, &cancel).unwrap(),
            Submitted::Started(_)
        ),
        "the answer still counts"
    );
    assert_eq!(studio.paid(), 1);
}

#[test]
fn an_open_question_holds_up_the_next_picture_whoever_looks_at_it() {
    let studio = Studio::new();
    let id = studio.write(json!({}));
    let lock = File::create(studio.dir().join(format!("{ID}.lock"))).unwrap();
    assert_eq!(studio.press().unwrap_err(), NotSent::Unanswered(id.clone()));
    lock.lock().unwrap();
    assert_eq!(studio.press().unwrap_err(), NotSent::Unanswered(id.clone()));
    lock.unlock().unwrap();
    lock.lock_shared().unwrap();
    assert_eq!(studio.press().unwrap_err(), NotSent::Unanswered(id.clone()));
    lock.unlock().unwrap();
    assert_eq!(studio.paid(), 0);

    studio.records.allow_new_try(&id, Actor::Person).unwrap();
    studio.started();
    assert_eq!(studio.paid(), 1);
}

#[test]
fn one_window_at_a_time_can_send() {
    let studio = Studio::new();
    let lock = File::create(studio.dir().join("send.lock")).unwrap();
    lock.lock().unwrap();
    assert_eq!(studio.press().unwrap_err(), NotSent::Busy);
    lock.unlock().unwrap();
    assert_eq!(studio.paid(), 0);
    studio.started();
}

#[test]
fn a_press_while_another_one_is_being_checked_sends_nothing() {
    let studio = Studio::new();
    let second = studio.restarted();
    let (mine, theirs) = (studio.approval(), Mutex::new(Some(studio.approval())));
    let refused = Arc::new(Mutex::new(None));
    let result = Arc::clone(&refused);
    // The first press has no record yet, so only the lock tells the second one about it.
    studio.answer(move |request| {
        if request.path == COST {
            let approval = theirs.lock().unwrap().take();
            if let Some(approval) = approval {
                let submitted = second.submit(approval, &CancelToken::new());
                *result.lock().unwrap() = Some(submitted);
            }
        }
        None
    });
    assert!(matches!(
        studio.submit(mine).unwrap(),
        Submitted::Started(_)
    ));
    assert_eq!(studio.paid(), 1);
    assert_eq!(refused.lock().unwrap().take(), Some(Err(NotSent::Busy)));
}

#[test]
fn a_request_on_its_way_cannot_be_given_up() {
    let studio = Studio::new();
    let records = studio.records.clone();
    let refused = Arc::new(Mutex::new(None));
    let result = Arc::clone(&refused);
    studio.answer(move |request| {
        if request.path == GENERATE {
            let id =
                JobId::parse(request.body_json()["idempotency_token"].as_str().unwrap()).unwrap();
            *result.lock().unwrap() = Some(
                records
                    .allow_new_try(&id, Actor::Person)
                    .map_err(|error| error.kind),
            );
        }
        None
    });
    studio.started();
    assert_eq!(
        refused.lock().unwrap().take(),
        Some(Err(ErrorKind::InvalidRequest))
    );
    assert_eq!(studio.press().unwrap_err(), NotSent::Busy);
}

#[test]
fn a_record_that_the_system_does_not_give_holds_up_the_next_picture() {
    for (stage, expected) in [
        ("sending", "asks"),
        ("started", "waits"),
        ("refused", "goes on"),
    ] {
        let studio = Studio::new();
        let id = studio.write(json!({ "stage": stage, "job": "needle_job" }));
        let file = studio.dir().join(format!("{ID}.json"));
        let aside = studio.folder.path().join("aside");
        std::fs::rename(&file, &aside).unwrap();
        // Reading a folder as a file is an error of the system on every platform.
        std::fs::create_dir(&file).unwrap();
        let refused = studio.press().unwrap_err();
        assert!(
            matches!(&refused, NotSent::Record(error) if error.kind == ErrorKind::Storage && error.message.contains(ID)),
            "{stage}: {refused:?}"
        );
        assert_eq!(studio.paid(), 0, "{stage}");

        std::fs::remove_dir(&file).unwrap();
        std::fs::rename(&aside, &file).unwrap();
        let after = match studio.press() {
            Ok(_) => "goes on",
            Err(NotSent::Unanswered(theirs)) if theirs == id => "asks",
            Err(NotSent::Busy) => "waits",
            Err(other) => panic!("{stage}: {other:?}"),
        };
        assert_eq!(after, expected, "{stage}");
    }
}

#[test]
fn a_press_in_a_second_window_waits_until_the_person_stops_waiting() {
    let studio = Studio::new();
    let second = studio.restarted();
    let (theirs, first) = (studio.approval(), studio.started());
    assert!(first.waiting);
    assert_eq!(
        second.submit(theirs, &CancelToken::new()).unwrap_err(),
        NotSent::Busy
    );
    assert_eq!(studio.paid(), 1);

    studio.records.stop_waiting(&first.id).unwrap();
    assert!(matches!(
        second
            .submit(studio.approval(), &CancelToken::new())
            .unwrap(),
        Submitted::Started(_)
    ));
    assert_eq!(studio.paid(), 2);
}

#[test]
fn nothing_is_sent_when_the_records_cannot_be_written() {
    let studio = Studio::new();
    let approval = studio.approval();
    // A file stands where the folder has to be.
    std::fs::write(studio.folder.path().join("records"), "").unwrap();
    let refused = studio.submit(approval).unwrap_err();
    assert!(
        matches!(&refused, NotSent::Record(error) if error.kind == ErrorKind::Storage),
        "{refused:?}"
    );
    assert_eq!(studio.paid(), 0);
}

#[test]
fn no_refusal_speaks_of_a_charge() {
    let error = || Error::new(ErrorKind::Provider, "no answer");
    let id = JobId::parse(ID).unwrap();
    let all = [
        NotSent::Automation,
        NotSent::NoPermission,
        NotSent::BadDescription { over_by: None },
        NotSent::BadDescription { over_by: Some(1) },
        NotSent::PriceChanged { was: 5, now: 7 },
        NotSent::PriceUnknown(error()),
        NotSent::NotEnough {
            price: 5,
            balance: 3,
        },
        NotSent::BalanceUnknown(error()),
        NotSent::SignedOut,
        NotSent::OtherAccount,
        NotSent::ApprovalTooOld,
        NotSent::Unanswered(id),
        NotSent::Busy,
        NotSent::Record(error()),
        NotSent::Unreachable(error()),
        NotSent::Cancelled,
    ];
    for refused in all {
        assert!(!refused.to_string().contains("charge"), "{refused}");
    }
}

#[test]
fn the_job_says_what_was_asked_for() {
    let studio = Studio::new();
    let job = studio.started();
    assert_eq!(
        (job.description.as_str(), job.model_name.as_str(), job.price),
        ("A red fox", "Three", 5)
    );
    assert_eq!(
        (job.pressed_at.unsigned_abs(), job.waiting, job.unsaved),
        (START, true, false)
    );
    assert_eq!(studio.clock.date(), UNIX_EPOCH + Duration::from_secs(START));
    let saved = studio.read(&job.id);
    assert_eq!(
        (&saved["stage"], &saved["job"], &saved["balance"]),
        (&json!("started"), &json!("needle_job"), &json!(512))
    );
}
