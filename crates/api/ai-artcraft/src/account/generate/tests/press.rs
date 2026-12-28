//! A press, its record and its last look.
use super::*;

#[test]
fn nothing_is_sent_without_a_record_on_the_disk() {
    let full: fn(&Trouble) -> &AtomicBool = |trouble| &trouble.full;
    let forgets: fn(&Trouble) -> &AtomicBool = |trouble| &trouble.forgets;
    for (trouble, has_folder) in [
        (full, false),
        (full, true),
        (forgets, false),
        (forgets, true),
    ] {
        let desk = Desk::new(|_| {});
        let approval = desk.approval();
        if has_folder {
            assert!(desk.records.disk.lock_sending().is_ok());
        }
        trouble(&desk.trouble).store(true, Ordering::SeqCst);
        let refused = desk
            .generator
            .submit(approval, &CancelToken::new())
            .unwrap_err();
        assert!(
            matches!(&refused, NotSent::Record(error) if error.kind == ErrorKind::Storage),
            "{refused:?}"
        );
        assert_eq!(desk.paid(), 0);
        assert!(desk.files("json").is_empty(), "no record is left");
        trouble(&desk.trouble).store(false, Ordering::SeqCst);
        desk.started();
        assert_eq!(desk.paid(), 1);
    }
}

#[test]
fn every_new_folder_is_flushed_into_the_one_above_it() {
    let desk = Desk::new(|_| {});
    let top = desk.folder.path().canonicalize().unwrap();
    let approval = desk.approval();
    desk.trouble.forgets.store(true, Ordering::SeqCst);
    assert!(
        desk.generator
            .submit(approval, &CancelToken::new())
            .is_err()
    );
    assert!(
        !top.join("records").exists(),
        "a folder that may not last is made again"
    );

    desk.trouble.forgets.store(false, Ordering::SeqCst);
    desk.started();
    let flushed = desk.trouble.flushed.lock().unwrap().clone();
    assert!(
        flushed.starts_with(&[top.clone(), top.join("records")]),
        "{flushed:?}"
    );
}

#[cfg(windows)]
#[test]
fn only_the_person_can_use_the_folders_of_the_records() {
    let desk = Desk::new(|_| {});
    desk.ready();
    let top = desk.folder.path().join("records");
    let record = desk.files("json").remove(0);
    let folders: Vec<&Path> = record
        .ancestors()
        .skip(1)
        .take_while(|dir| dir.starts_with(&top))
        .collect();
    assert!(folders.contains(&top.as_path()), "{folders:?}");
    for dir in folders {
        craft_ai_native::owner_only::check_private_dir(dir).unwrap();
    }
}

#[cfg(windows)]
#[test]
fn a_shared_account_folder_cannot_hold_a_new_record() {
    let desk = Desk::new(|_| {});
    let approval = desk.approval();
    assert!(desk.records.disk.lock_sending().is_ok());
    let lock = desk.files("lock").remove(0);
    let granted = std::process::Command::new("icacls")
        .arg(lock.parent().unwrap())
        .args(["/grant", "*S-1-1-0:(OI)(CI)M"])
        .output()
        .unwrap();
    assert!(granted.status.success(), "{granted:?}");

    let refused = desk
        .generator
        .submit(approval, &CancelToken::new())
        .unwrap_err();
    assert!(matches!(refused, NotSent::Record(error) if error.kind == ErrorKind::Storage));
    assert!(desk.files("json").is_empty());
    assert_eq!(desk.paid(), 0);
}

#[test]
fn a_disk_with_no_way_to_flush_a_folder_can_keep_records() {
    let desk = Desk::new(|_| {});
    desk.trouble.unable.store(true, Ordering::SeqCst);
    let job = desk.started();
    assert_eq!((job.unsaved, desk.files("json").len()), (false, 1));
}

#[test]
fn a_press_that_is_taken_back_while_the_record_is_written_sends_nothing() {
    let now = std::time::SystemTime::now();
    for (expected, cancels) in [(NotSent::Cancelled, true), (NotSent::NoPermission, false)] {
        let desk = Desk::new(|_| {});
        desk.records
            .allow(ConsentTerm::UntilRevoked, now, Actor::Person)
            .unwrap();
        let approval = desk
            .quote()
            .approve("A red fox", None, Actor::Person)
            .unwrap();
        let cancel = CancelToken::new();
        let (stop, records) = (cancel.clone(), desk.records.clone());
        *desk.trouble.during.lock().unwrap() = Some(Box::new(move || {
            if cancels {
                stop.cancel()
            } else {
                records.forbid().unwrap()
            }
        }));
        assert_eq!(
            desk.generator.submit(approval, &cancel).unwrap_err(),
            expected
        );
        assert!(
            desk.trouble.during.lock().unwrap().is_none(),
            "it came while the record was written"
        );
        let list = desk.records.jobs().unwrap();
        assert_eq!((desk.paid(), list.jobs.len(), list.unreadable), (0, 0, 0));
        assert!(
            desk.after_a_restart().is_empty(),
            "no record asks a question later"
        );
        desk.started();
        assert_eq!(desk.paid(), 1);
    }
}

#[test]
fn a_press_that_is_no_longer_good_when_the_connection_is_open_sends_nothing() {
    type Change = fn(&CancelToken, &Records, &Still);
    let changes: [(NotSent, Change); 3] = [
        (NotSent::Cancelled, |cancel, _, _| cancel.cancel()),
        (NotSent::NoPermission, |_, records, _| {
            records.forbid().unwrap()
        }),
        (NotSent::ApprovalTooOld, |_, _, clock| {
            *clock.now.lock().unwrap() = Duration::from_secs(61)
        }),
    ];
    for (expected, change) in changes {
        let desk = Desk::new(|_| {});
        desk.records
            .allow(
                ConsentTerm::UntilRevoked,
                std::time::SystemTime::now(),
                Actor::Person,
            )
            .unwrap();
        let approval = desk
            .quote()
            .approve("A red fox", None, Actor::Person)
            .unwrap();
        let cancel = CancelToken::new();
        let (stop, records, clock) = (
            cancel.clone(),
            desk.records.clone(),
            Arc::clone(&desk.clock),
        );
        *desk.trouble.during.lock().unwrap() = Some(Box::new(move || {
            let theirs = Arc::clone(&clock);
            // Once the record is written, the first look at the clock comes before the connection is opened.
            *clock.later.lock().unwrap() =
                Some((1, Box::new(move || change(&stop, &records, &theirs))));
        }));
        assert_eq!(
            desk.generator.submit(approval, &cancel).unwrap_err(),
            expected
        );
        assert!(
            desk.clock.later.lock().unwrap().is_none(),
            "{expected:?}: the clock was asked again"
        );
        let list = desk.records.jobs().unwrap();
        assert_eq!(
            (desk.paid(), list.jobs.len(), list.unreadable),
            (0, 0, 0),
            "{expected:?}"
        );
        assert!(
            desk.after_a_restart().is_empty(),
            "{expected:?}: no record asks a question later"
        );
        desk.started();
        assert_eq!(desk.paid(), 1, "{expected:?}");
    }
}

#[test]
fn a_record_is_deleted_while_no_other_window_can_write_it_back() {
    let desk = Desk::new(|_| {});
    let (approval, cancel) = (desk.approval(), CancelToken::new());
    let stop = cancel.clone();
    *desk.trouble.during.lock().unwrap() = Some(Box::new(move || stop.cancel()));
    assert_eq!(
        desk.generator.submit(approval, &cancel).unwrap_err(),
        NotSent::Cancelled
    );
    assert_eq!(*desk.trouble.deleted_alone.lock().unwrap(), [true]);
}

#[test]
fn the_record_uses_the_time_of_approval() {
    let desk = Desk::new(|_| {});
    let approval = desk.approval();
    let pressed_at = super::super::records::unix(approval.date);
    *desk.clock.date_offset.lock().unwrap() = Duration::from_secs(10);
    let Submitted::Started(job) = desk
        .generator
        .submit(approval, &CancelToken::new())
        .unwrap()
    else {
        panic!("expected a started job");
    };
    assert_eq!(job.pressed_at, pressed_at);
}

#[test]
fn cancellation_between_questions_stops_the_next_request() {
    let settings = Settings {
        model: ModelId::new("nano_banana_3"),
        shape: Shape::Square,
        size: Size::OneK,
    };
    let recent = "/v1/jobs/session";
    let check = "/v1/session";
    for (stop_at, next) in [
        (check, MODELS),
        (MODELS, COST),
        (check, recent),
        (recent, "/v1/credits/namespace/artcraft"),
    ] {
        let cancel = CancelToken::new();
        let stop = cancel.clone();
        let armed = Arc::new(AtomicBool::new(false));
        let at_server = Arc::clone(&armed);
        let desk = Desk::with_answers(Arc::default(), move |request| {
            if request.path == stop_at && at_server.load(Ordering::SeqCst) {
                stop.cancel();
            }
            if request.path == recent {
                Reply::Json(200, r#"{"success":true,"jobs":[]}"#.to_owned())
            } else {
                answer(request)
            }
        });
        let id = if next == MODELS || next == COST {
            None
        } else {
            let mut record = desk.records.disk.known(&desk.started().id).unwrap().record;
            record.stage = Stage::Sending;
            record.job = None;
            fs::write(desk.files("json").remove(0), record.to_json()).unwrap();
            Some(record.id)
        };
        let generator = Generator::new(
            Arc::clone(&desk.generator.inner.signed.core),
            Arc::new(Signed),
            desk.records.clone(),
        );
        let inner = &generator.inner;
        armed.store(true, Ordering::SeqCst);
        let before = desk.server.count();
        let result = match id {
            Some(id) => inner.candidates(&id, &cancel).map(|_| ()),
            None => inner.price(&settings, &cancel).map(|_| ()),
        };
        assert_eq!(result.unwrap_err().kind, ErrorKind::Cancelled, "{stop_at}");
        let requests = desk.server.recorded();
        assert!(
            requests[before..]
                .iter()
                .any(|request| request.path == stop_at)
        );
        assert!(
            !requests[before..]
                .iter()
                .any(|request| request.path == next)
        );
    }
}

#[test]
fn a_request_on_its_way_has_no_candidates() {
    let desk = Desk::new(|_| {});
    let disk = &desk.records.disk;
    let mut record = disk.known(&desk.started().id).unwrap().record;
    record.stage = Stage::Sending;
    record.job = None;
    fs::write(desk.files("json").remove(0), record.to_json()).unwrap();
    let _sending = disk.lock_job(&record.id).ok().unwrap();
    let before = desk.server.count();
    let error = desk
        .generator
        .candidates(&record.id, &CancelToken::new())
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::InvalidRequest);
    assert_eq!(desk.server.count(), before);
}
