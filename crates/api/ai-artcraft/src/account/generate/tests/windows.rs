//! Two windows that change the same records.
use super::*;

#[test]
fn a_done_record_erased_by_another_window_stays_gone() {
    let desk = Desk::new(|_| {});
    let job = desk.ready();
    desk.trouble.full.store(true, Ordering::SeqCst);
    assert_eq!(
        desk.records.stop_waiting(&job.id).unwrap_err().kind,
        ErrorKind::Storage
    );
    assert!(desk.records.job(&job.id).unwrap().unwrap().unsaved);

    fs::remove_file(desk.files("json").remove(0)).unwrap();
    desk.trouble.full.store(false, Ordering::SeqCst);
    assert!(desk.records.jobs().unwrap().jobs.is_empty());
    assert_eq!(
        desk.records.stop_waiting(&job.id).unwrap_err().kind,
        ErrorKind::Gone
    );
    desk.records.disk.write_newer();
    assert!(desk.files("json").is_empty() && desk.records.jobs().unwrap().jobs.is_empty());
}

#[test]
fn a_job_that_went_on_is_written_back_after_another_window_erased_it() {
    let desk = Desk::new(|_| {});
    let id = desk.started().id;
    let disk = &desk.records.disk;
    let set = |stage| {
        move |record: &mut Record| {
            record.stage = stage;
            Ok(())
        }
    };
    assert!(!disk.change(&id, set(Stage::Failed)).unwrap().unsaved);
    desk.trouble.full.store(true, Ordering::SeqCst);
    assert!(disk.change(&id, set(Stage::Started)).unwrap().unsaved);

    fs::remove_file(desk.files("json").remove(0)).unwrap();
    let kept = disk.known(&id).unwrap();
    assert_eq!((kept.record.stage, kept.unsaved), (Stage::Started, true));
    desk.trouble.full.store(false, Ordering::SeqCst);
    disk.write_newer();
    assert!(!disk.known(&id).unwrap().unsaved);
    assert!(
        matches!(desk.after_a_restart().as_slice(), [job] if job.id == id && job.state == JobState::Making { percent: None })
    );
}

#[test]
fn erasing_keeps_a_deleted_record_whose_picture_another_window_found() {
    // The picture is still being made, or it is finished and private.
    for (stage, private, left) in [
        (Stage::Started, Privacy::NotYet, 1),
        (Stage::Saved, Privacy::Private, 0),
    ] {
        let desk = Desk::new(|_| {});
        let file = desk.stopped_while_the_lock_is_held();
        let asks = Record::from_json(&fs::read(&file).unwrap()).unwrap();
        let is_saved = stage == Stage::Saved;
        let (media, picture) = (
            is_saved.then(|| "m_1".to_owned()),
            is_saved.then(|| PathBuf::from("picture.png")),
        );
        let theirs = Record {
            stage,
            private,
            job: Some("job_1".to_owned()),
            media,
            file: picture,
            ..asks
        };
        fs::write(&file, theirs.to_json()).unwrap();
        assert!(
            Record::from_json(&fs::read(&file).unwrap()).as_ref() == Some(&theirs),
            "{stage:?} is a whole record"
        );
        assert!(
            desk.records.disk.record(&theirs.id).unwrap().is_none(),
            "it counts as deleted here"
        );
        assert_eq!(desk.records.erase().unwrap(), left, "{stage:?}");
        assert_eq!(file.exists(), left == 1, "{stage:?}");
        let kept = desk.records.disk.record(&theirs.id).unwrap();
        assert_eq!(
            kept.map(|kept| (kept.record.stage, kept.unsaved)),
            (left == 1).then_some((stage, false))
        );
    }
}

#[test]
fn a_deleted_record_whose_picture_another_window_found_holds_up_the_next_press() {
    let desk = Desk::new(|_| {});
    let file = desk.stopped_while_the_lock_is_held();
    let asks = Record::from_json(&fs::read(&file).unwrap()).unwrap();
    let theirs = Record {
        stage: Stage::Started,
        waiting: true,
        job: Some("job_1".to_owned()),
        ..asks
    };
    fs::write(&file, theirs.to_json()).unwrap();
    // The other window has the change lock during the whole press, so the press cannot take the deletion back.
    *desk.records.disk.change_held.lock().unwrap() = vec![FOR_LONG; 200];
    assert_eq!(desk.press().unwrap_err(), NotSent::Busy);
    assert_eq!(desk.paid(), 0);
}

#[test]
fn a_record_that_another_window_may_be_changing_is_deleted_by_a_later_call() {
    let desk = Desk::new(|_| {});
    let left = desk.stopped_while_the_lock_is_held();
    assert_eq!(
        *desk.records.disk.change_waited.lock().unwrap(),
        LOCK_WAITS,
        "it waits for as long as a call can"
    );
    assert!(
        left.with_extension("lock").exists(),
        "the lock file of the job stays too"
    );
    assert!(
        desk.records.jobs().unwrap().jobs.is_empty(),
        "it counts as deleted here"
    );

    // The next press deletes it first.
    let next = desk.started();
    assert!(!left.exists() && !left.with_extension("lock").exists());
    assert_eq!(*desk.trouble.deleted_alone.lock().unwrap(), [true]);
    assert_eq!(
        desk.after_a_restart()
            .iter()
            .map(|job| &job.id)
            .collect::<Vec<_>>(),
        [&next.id]
    );
}

#[test]
fn a_record_that_waits_to_be_deleted_is_kept_when_another_window_found_its_picture() {
    let desk = Desk::new(|_| {});
    let left = desk.stopped_while_the_lock_is_held();
    let asks = Record::from_json(&fs::read(&left).unwrap()).unwrap();
    let theirs = Record {
        stage: Stage::Started,
        job: Some("job_1".to_owned()),
        ..asks
    };
    fs::write(&left, theirs.to_json()).unwrap();
    // The file is not given for a moment, and the call waits for what it says.
    *desk.records.disk.reads_refused.lock().unwrap() = 3;
    desk.records.disk.write_newer();
    let kept = desk.records.disk.known(&theirs.id).unwrap();
    assert_eq!((kept.record.stage, kept.unsaved), (Stage::Started, false));
}

#[test]
fn a_change_that_could_not_be_written_does_not_bring_back_a_request_that_another_window_deleted() {
    // With a job, the paid picture may be known only here. Without the file alone, no window deleted it, so
    // the question stays open.
    for (has_job, by_a_window, stop_again) in [
        (false, true, false),
        (true, true, false),
        (false, false, false),
        (false, true, true),
    ] {
        let stays = has_job || !by_a_window;
        let desk = Desk::new(|_| {});
        let disk = &desk.records.disk;
        let started = disk.known(&desk.started().id).unwrap().record;
        let file = desk.files("json").remove(0);
        if !has_job {
            fs::write(
                &file,
                Record {
                    stage: Stage::Sending,
                    job: None,
                    ..started.clone()
                }
                .to_json(),
            )
            .unwrap();
        }
        desk.trouble.full.store(true, Ordering::SeqCst);
        assert_eq!(
            desk.records.stop_waiting(&started.id).unwrap_err().kind,
            ErrorKind::Storage
        );
        assert!(
            disk.known(&started.id).unwrap().unsaved,
            "the change is only in memory"
        );

        fs::remove_file(&file).unwrap();
        if stop_again {
            assert_eq!(
                desk.records.stop_waiting(&started.id).unwrap_err().kind,
                ErrorKind::Storage
            );
        }
        if by_a_window {
            fs::remove_file(file.with_extension("lock")).unwrap();
        }
        assert_eq!(desk.records.job(&started.id).unwrap().is_some(), stays);
        assert_eq!(desk.records.jobs().unwrap().jobs.len(), usize::from(stays));
        let expected = if stays {
            ErrorKind::Storage
        } else {
            ErrorKind::Gone
        };
        assert_eq!(
            desk.records.stop_waiting(&started.id).unwrap_err().kind,
            expected
        );

        desk.trouble.full.store(false, Ordering::SeqCst);
        disk.write_newer();
        assert_eq!(
            file.exists(),
            stays,
            "has a job: {has_job}, deleted by a window: {by_a_window}"
        );
        assert_eq!(desk.records.jobs().unwrap().jobs.len(), usize::from(stays));
        match desk.press() {
            Err(NotSent::Unanswered(open)) => {
                assert!(!has_job && !by_a_window && open == started.id)
            }
            next => assert!(by_a_window && matches!(next, Ok(Submitted::Started(_)))),
        }
    }
}

#[test]
fn a_paid_picture_whose_record_file_was_lost_stays_known_when_it_is_done() {
    let desk = Desk::new(|_| {});
    let disk = &desk.records.disk;
    let started = disk.known(&desk.started().id).unwrap().record;
    let file = desk.files("json").remove(0);
    desk.trouble.full.store(true, Ordering::SeqCst);
    assert_eq!(
        desk.records.stop_waiting(&started.id).unwrap_err().kind,
        ErrorKind::Storage
    );
    fs::remove_file(&file).unwrap();
    // The first change finds no file, and the second one ends the job.
    assert_eq!(
        desk.records.stop_waiting(&started.id).unwrap_err().kind,
        ErrorKind::Storage
    );
    let failed = disk.change(&started.id, |record| {
        record.stage = Stage::Failed;
        Ok(())
    });
    assert!(failed.unwrap().unsaved);
    assert!(desk.records.job(&started.id).unwrap().is_some());

    desk.trouble.full.store(false, Ordering::SeqCst);
    disk.write_newer();
    assert!(file.exists() && !disk.known(&started.id).unwrap().unsaved);
}

#[test]
fn a_lock_on_a_job_does_not_bring_back_a_request_that_another_window_deleted() {
    for soon in [false, true] {
        let desk = Desk::new(|_| {});
        let disk = &desk.records.disk;
        let started = disk.known(&desk.started().id).unwrap().record;
        let file = desk.files("json").remove(0);
        fs::write(
            &file,
            Record {
                stage: Stage::Sending,
                job: None,
                ..started.clone()
            }
            .to_json(),
        )
        .unwrap();
        desk.trouble.full.store(true, Ordering::SeqCst);
        assert_eq!(
            desk.records.stop_waiting(&started.id).unwrap_err().kind,
            ErrorKind::Storage
        );
        desk.trouble.full.store(false, Ordering::SeqCst);
        fs::remove_file(&file).unwrap();
        fs::remove_file(file.with_extension("lock")).unwrap();

        if soon {
            let refused = desk
                .records
                .allow_new_try(&started.id, Actor::Person)
                .unwrap_err();
            assert_eq!(refused.kind, ErrorKind::Gone);
            assert!(!file.with_extension("lock").exists());

            let refused = desk
                .records
                .allow_new_try(&started.id, Actor::Person)
                .unwrap_err();
            assert_eq!(refused.kind, ErrorKind::Gone);
            assert!(!file.with_extension("lock").exists());
        } else {
            assert!(disk.lock_job(&started.id).is_ok());
            assert!(
                file.with_extension("lock").exists(),
                "the lock creates its file"
            );
        }
        disk.write_newer();
        assert!(!file.exists(), "waits for the lock: {soon}");
        assert!(desk.records.jobs().unwrap().jobs.is_empty());
    }
}

#[test]
fn a_record_is_deleted_when_there_can_be_no_lock() {
    let desk = Desk::new(|_| {});
    let record = desk.records.disk.known(&desk.started().id).unwrap().record;
    let folder = tempfile::tempdir().unwrap();
    let disk = Records::open(&folders(folder.path()), &mira())
        .unwrap()
        .disk;
    assert!(disk.lock_sending().is_ok(), "this makes the folder");
    disk.create(&record).unwrap();
    // A folder in the place of the lock file cannot be opened as one.
    let file = files(folder.path(), "json").remove(0);
    fs::create_dir(file.with_file_name("change.lock")).unwrap();
    assert!(matches!(
        disk.lock_change(&mut LockTime::new()),
        Err(NoLock::Failed(_))
    ));
    disk.delete(&record.id);
    assert!(!file.exists(), "no other window has the lock");
}

#[test]
fn a_record_that_was_deleted_without_the_lock_and_is_written_back_is_deleted_again() {
    // The other window wrote the record back as it was, or with the picture that it found.
    for found in [false, true] {
        let desk = Desk::new(|_| {});
        let disk = &desk.records.disk;
        let started = disk.known(&desk.started().id).unwrap().record;
        let file = desk.files("json").remove(0);
        *disk.change_failed.lock().unwrap() = u32::MAX;
        disk.delete(&started.id);
        assert!(!file.exists(), "no try could open the lock file");

        *disk.change_failed.lock().unwrap() = 10;
        disk.write_newer();
        assert_eq!(
            *disk.change_failed.lock().unwrap(),
            9,
            "the lock is asked for once while the file is gone"
        );
        *disk.change_failed.lock().unwrap() = 0;
        *disk.change_held.lock().unwrap() = vec![FOR_LONG];
        disk.write_newer();
        assert!(
            disk.change_held.lock().unwrap().is_empty(),
            "the lock was asked for"
        );
        assert!(
            disk.change_waited.lock().unwrap().is_zero(),
            "nothing is waited for while the file is gone"
        );

        let theirs = if found {
            started.clone()
        } else {
            Record {
                stage: Stage::Sending,
                job: None,
                ..started.clone()
            }
        };
        fs::write(&file, theirs.to_json()).unwrap();
        assert!(
            disk.record(&started.id).unwrap().is_none(),
            "it counts as deleted here"
        );
        disk.write_newer();
        assert_eq!(file.exists(), found);
        assert!(
            disk.record(&started.id).unwrap().map(|kept| kept.record) == found.then_some(theirs),
            "found: {found}"
        );
    }
}

#[test]
fn a_lock_file_that_cannot_be_opened_for_a_moment_is_opened_again() {
    let desk = Desk::new(|_| {});
    let disk = &desk.records.disk;
    let record = disk.known(&desk.started().id).unwrap().record;
    let file = desk.files("json").remove(0);
    // Another window has the lock all the while, which shows only when the file can be opened.
    *disk.change_failed.lock().unwrap() = 3;
    *disk.change_held.lock().unwrap() = vec![FOR_LONG; 2];
    disk.delete(&record.id);
    assert!(
        file.exists(),
        "nothing is deleted while the other window has the lock"
    );
    assert!(
        disk.record(&record.id).unwrap().is_none(),
        "it counts as deleted here"
    );

    disk.keep(Record {
        waiting: !record.waiting,
        ..record.clone()
    });
    *disk.change_failed.lock().unwrap() = 3;
    disk.write_newer();
    let kept = disk.known(&record.id).unwrap();
    assert_eq!(
        (kept.record.waiting, kept.unsaved),
        (!record.waiting, false)
    );
}

#[test]
fn a_pending_deletion_with_an_unreadable_record_blocks_the_next_press() {
    let desk = Desk::new(|_| {});
    let path = desk.stopped_while_the_lock_is_held();
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    let refused = desk.press().unwrap_err();
    assert!(matches!(refused, NotSent::Record(error) if error.kind == ErrorKind::Storage));
    assert_eq!(desk.paid(), 0);
}

#[test]
fn a_job_adopted_on_disk_wins_over_a_different_unsaved_adoption() {
    for flush in [false, true] {
        let desk = Desk::new(|_| {});
        let disk = &desk.records.disk;
        let id = desk.started().id;
        let path = desk.files("json").remove(0);
        let mut on_disk = disk.known(&id).unwrap().record;
        on_disk.stage = Stage::Sending;
        on_disk.job = None;
        fs::write(&path, on_disk.to_json()).unwrap();
        desk.trouble.full.store(true, Ordering::SeqCst);
        assert!(
            disk.change(&id, |record| {
                record.stage = Stage::Started;
                record.job = Some("adopted_here".to_owned());
                record.waiting = false;
                Ok(())
            })
            .unwrap()
            .unsaved
        );
        desk.trouble.full.store(false, Ordering::SeqCst);
        on_disk.stage = Stage::Started;
        on_disk.job = Some("adopted_there".to_owned());
        fs::write(&path, on_disk.to_json()).unwrap();

        if flush {
            disk.write_newer();
        }
        let current = disk.known(&id).unwrap();
        assert!(current.record == on_disk && !current.unsaved);

        fs::remove_file(&path).unwrap();
        assert!(disk.record(&id).unwrap().is_none());
    }
}
