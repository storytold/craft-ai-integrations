//! Limits, old records and full disks.
use super::*;

#[test]
fn a_wait_for_a_lock_is_taken_from_the_time_of_the_call() {
    let desk = Desk::new(|_| {});
    desk.started();
    let theirs = File::create(desk.files("json").remove(0).with_file_name("change.lock")).unwrap();
    theirs.lock().unwrap();
    let mut time = LockTime(Duration::from_millis(20));
    assert!(matches!(
        desk.records.disk.lock_change(&mut time),
        Err(NoLock::Held)
    ));
    assert_eq!(time.0, Duration::ZERO);
    drop(theirs);
    assert!(
        desk.records.disk.lock_change(&mut time).is_ok(),
        "a free lock needs no time"
    );
}

#[test]
fn old_records_that_another_window_holds_up_are_deleted_at_a_later_start() {
    let desk = Desk::new(|_| {});
    let disk = &desk.records.disk;
    let kept = disk.known(&desk.started().id).unwrap().record;
    let first = desk.files("json").remove(0);
    let month = Duration::from_secs(31 * 24 * 60 * 60);
    for id in ["a", "b", "c", "d"] {
        let id = JobId::parse(&id.repeat(32)).unwrap();
        disk.create(&Record {
            id: id.clone(),
            stage: Stage::Refused,
            removed: true,
            ..kept.clone()
        })
        .unwrap();
        let file = first.with_file_name(format!("{}.json", id.as_str()));
        File::options()
            .write(true)
            .open(file)
            .unwrap()
            .set_modified(std::time::SystemTime::now() - month)
            .unwrap();
    }
    *disk.change_held.lock().unwrap() = vec![FOR_MOST; 4];
    disk.delete_old();
    assert!(*disk.change_waited.lock().unwrap() <= LOCK_WAITS);
    assert_eq!(
        desk.files("json").len(),
        3,
        "the lock was given for two of the four"
    );
    disk.change_held.lock().unwrap().clear();
    disk.delete_old();
    assert_eq!(desk.files("json").len(), 1);
    assert_eq!(*desk.trouble.deleted_alone.lock().unwrap(), [true; 4]);
}

#[test]
fn a_record_that_is_too_large_to_be_read_again_is_not_written() {
    let desk = Desk::new(|_| {});
    let disk = &desk.records.disk;
    let mut record = disk.known(&desk.started().id).unwrap().record;
    let original = desk.files("json").remove(0);
    let new_id = JobId::parse(&"a".repeat(32)).unwrap();
    record.id = new_id.clone();
    record.description = "a".repeat(300_000);
    assert_eq!(disk.create(&record).unwrap_err().kind, ErrorKind::Storage);
    assert_eq!(desk.files("json"), [original]);
}

#[test]
fn unsaved_row_actions_keep_new_details_for_the_same_job_and_stage() {
    for (remove, on_disk) in [(false, true), (true, true), (true, false)] {
        let folder = tempfile::tempdir().unwrap();
        let trouble = Arc::new(Trouble::default());
        let fs: FileSystem = Arc::new(Disk(Arc::clone(&trouble)));
        let records = Records::open_on(&folders(folder.path()), &mira(), Some(fs)).unwrap();
        let disk = &records.disk;
        assert!(disk.lock_sending().is_ok());
        let id = JobId::parse(&"a".repeat(32)).unwrap();
        let original = Record {
            id: id.clone(),
            account: "user_1".to_owned(),
            pressed_at: 0,
            clock_ahead: None,
            settings: Settings {
                model: ModelId::new("nano_banana_3"),
                shape: Shape::Square,
                size: Size::OneK,
            },
            model_name: "Example model".to_owned(),
            description: "A red fox".to_owned(),
            price: 5,
            balance: 10,
            stage: Stage::Saved,
            job: Some("job_1".to_owned()),
            media: Some("m_1".to_owned()),
            file: Some(PathBuf::from("old.png")),
            failure: None,
            save_problem: None,
            private: Privacy::Failed,
            missing_since: None,
            waiting: true,
            removed: false,
        };
        if on_disk {
            disk.create(&original).unwrap();
        } else {
            disk.keep(original.clone());
        }
        trouble.full.store(true, Ordering::SeqCst);
        if remove {
            assert_eq!(records.remove(&id).unwrap_err().kind, ErrorKind::Storage);
            assert!(
                disk.change(&id, |record| {
                    record.save_problem = Some(SaveProblem::Disk);
                    Ok(())
                })
                .unwrap()
                .unsaved
            );
        } else {
            assert_eq!(
                records.stop_waiting(&id).unwrap_err().kind,
                ErrorKind::Storage
            );
        }
        let theirs = Record {
            file: Some(PathBuf::from("new.png")),
            save_problem: Some(SaveProblem::Download),
            private: Privacy::Private,
            missing_since: Some(10),
            ..original
        };
        trouble.full.store(false, Ordering::SeqCst);
        if on_disk {
            fs::write(files(folder.path(), "json").remove(0), theirs.to_json()).unwrap();
        } else {
            disk.create(&theirs).unwrap();
        }
        disk.write_newer();

        let file = files(folder.path(), "json").remove(0);
        let saved = Record::from_json(&fs::read(&file).unwrap()).unwrap();
        assert_eq!(saved.removed, remove);
        assert_eq!(saved.waiting, remove);
        assert_eq!(saved.file, theirs.file);
        assert_eq!(saved.private, theirs.private);
        assert_eq!(saved.missing_since, theirs.missing_since);
        let problem = if remove {
            SaveProblem::Disk
        } else {
            SaveProblem::Download
        };
        assert_eq!(saved.save_problem, Some(problem));
    }
}

#[test]
fn a_failed_job_that_goes_on_is_newer_than_its_file() {
    fn set(stage: Stage) -> impl FnOnce(&mut Record) -> Result<(), Error> {
        move |record| {
            record.stage = stage;
            Ok(())
        }
    }
    let desk = Desk::new(|_| {});
    let id = desk.started().id;
    let disk = &desk.records.disk;
    disk.change(&id, set(Stage::Failed)).unwrap();
    desk.trouble.full.store(true, Ordering::SeqCst);
    assert!(disk.change(&id, set(Stage::Started)).unwrap().unsaved);
    let kept = disk.known(&id).unwrap();
    assert_eq!((kept.record.stage, kept.unsaved), (Stage::Started, true));

    // The file cannot be read for a moment, and the next change comes then.
    let file = desk.files("json").remove(0);
    let before = fs::read(&file).unwrap();
    fs::write(&file, "{").unwrap();
    assert_eq!(
        desk.records.stop_waiting(&id).unwrap_err().kind,
        ErrorKind::Storage
    );
    fs::write(&file, &before).unwrap();
    let kept = disk.known(&id).unwrap();
    assert_eq!(
        (kept.record.stage, kept.record.waiting),
        (Stage::Started, false)
    );

    // Another window brought the job further.
    let theirs = Record {
        stage: Stage::Finished,
        media: Some("m_1".to_owned()),
        ..kept.record
    };
    fs::write(&file, theirs.to_json()).unwrap();
    assert_eq!(disk.known(&id).unwrap().record.stage, Stage::Finished);

    // Another window saw the job go on and then fail for good.
    let theirs = Record {
        stage: Stage::Failed,
        failure: Some(Failure::Rules),
        media: None,
        ..theirs
    };
    fs::write(&file, theirs.to_json()).unwrap();
    let kept = disk.known(&id).unwrap().record;
    assert_eq!(
        (kept.stage, kept.failure),
        (Stage::Failed, Some(Failure::Rules))
    );

    fs::write(&file, before).unwrap();
    desk.trouble.full.store(false, Ordering::SeqCst);
    disk.write_newer();
    assert!(!disk.known(&id).unwrap().unsaved);
    assert!(
        matches!(desk.after_a_restart().as_slice(), [job] if job.state == JobState::Making { percent: None })
    );
}

#[test]
fn a_final_failure_stays_final_when_another_window_gave_the_job_up() {
    let final_failure = (Some(Failure::Rules), None);
    let given_up = (Some(Failure::Other), Some(10));
    for (ours, theirs) in [(final_failure, given_up), (given_up, final_failure)] {
        let desk = Desk::new(|_| {});
        let id = desk.started().id;
        let disk = &desk.records.disk;
        let file = desk.files("json").remove(0);
        let on_disk = Record {
            stage: Stage::Failed,
            failure: theirs.0,
            missing_since: theirs.1,
            ..Record::from_json(&fs::read(&file).unwrap()).unwrap()
        };
        desk.trouble.full.store(true, Ordering::SeqCst);
        let kept = disk
            .change(&id, |record| {
                record.stage = Stage::Failed;
                (record.failure, record.missing_since) = ours;
                Ok(())
            })
            .unwrap();
        assert!(kept.unsaved);
        fs::write(&file, on_disk.to_json()).unwrap();
        desk.trouble.full.store(false, Ordering::SeqCst);
        disk.write_newer();

        let saved = Record::from_json(&fs::read(&file).unwrap()).unwrap();
        assert_eq!((saved.failure, saved.missing_since), final_failure);
    }
}

#[test]
fn an_answer_that_cannot_be_written_is_kept_and_written_later() {
    let desk = Desk::new(|trouble| trouble.full.store(true, Ordering::SeqCst));
    let job = desk.started();
    assert!(job.unsaved);
    assert_eq!(job.state, JobState::Making { percent: None });
    assert!(
        matches!(desk.after_a_restart().as_slice(), [job] if job.state == JobState::Unsure),
        "the older stage asks"
    );

    let same = Records::open(&folders(desk.folder.path()), &mira()).unwrap();
    assert_eq!(
        same.jobs().unwrap().jobs,
        std::slice::from_ref(&job),
        "another handle sees it"
    );
    assert_eq!(desk.press().unwrap_err(), NotSent::Busy);
    assert_eq!(desk.paid(), 1);

    desk.trouble.full.store(false, Ordering::SeqCst);
    let done = desk.advance(&job).job;
    assert!(
        !done.unsaved && matches!(done.state, JobState::Ready { .. }),
        "{done:?}"
    );
    assert_eq!(
        desk.after_a_restart().first().map(|job| &job.state),
        Some(&done.state)
    );
    assert_eq!(desk.records.jobs().unwrap().jobs, [done]);
}

#[test]
fn stop_waiting_works_when_it_cannot_be_written() {
    let desk = Desk::new(|trouble| trouble.full.store(true, Ordering::SeqCst));
    let job = desk.started();
    assert_eq!(
        desk.records.stop_waiting(&job.id).unwrap_err().kind,
        ErrorKind::Storage
    );
    assert!(
        !desk.records.job(&job.id).unwrap().unwrap().waiting,
        "kept in memory"
    );
    desk.trouble.full.store(false, Ordering::SeqCst);
    desk.started();
    assert_eq!(desk.paid(), 2);
}

#[test]
fn allowing_a_new_try_reports_an_unsaved_change_and_closes_the_question() {
    let desk = Desk::new(|_| {});
    let id = desk.started().id;
    desk.records
        .disk
        .change(&id, |record| {
            record.stage = Stage::Sending;
            record.job = None;
            Ok(())
        })
        .unwrap();
    assert_eq!(
        desk.records.job(&id).unwrap().unwrap().state,
        JobState::Unsure
    );
    desk.trouble.full.store(true, Ordering::SeqCst);
    assert_eq!(
        desk.records
            .allow_new_try(&id, Actor::Person)
            .unwrap_err()
            .kind,
        ErrorKind::Storage
    );
    assert!(desk.records.job(&id).unwrap().is_none());
    assert_eq!(desk.after_a_restart()[0].state, JobState::Unsure);
}

#[test]
fn removing_a_row_reports_an_unsaved_change_and_hides_the_row() {
    let desk = Desk::new(|_| {});
    let job = desk.ready();
    desk.trouble.full.store(true, Ordering::SeqCst);
    assert_eq!(
        desk.records.remove(&job.id).unwrap_err().kind,
        ErrorKind::Storage
    );
    assert!(desk.records.jobs().unwrap().jobs.is_empty());
    assert_eq!(desk.after_a_restart()[0].id, job.id);
}

#[test]
fn a_full_disk_leaves_no_part_of_a_picture_and_costs_nothing_more() {
    let desk = Desk::new(|_| {});
    let job = desk.started();
    desk.trouble.full.store(true, Ordering::SeqCst);
    let full = desk.advance(&job);
    assert_eq!(
        (&full.job.state, full.next),
        (
            &JobState::Finished {
                why: Some(SaveProblem::Disk)
            },
            None
        )
    );
    let account_folder = fs::read_dir(desk.folder.path().join("pictures"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert_eq!(fs::read_dir(account_folder).unwrap().count(), 0);
    let again = desk
        .generator
        .download_again(&job.id, None, &CancelToken::new())
        .unwrap_err();
    assert_eq!(again.kind, ErrorKind::Storage);

    desk.trouble.full.store(false, Ordering::SeqCst);
    let saved = desk
        .generator
        .download_again(&job.id, None, &CancelToken::new())
        .unwrap();
    let JobState::Ready { file } = saved.state else {
        panic!("saved")
    };
    assert_eq!(fs::read(file).unwrap(), PNG);
    assert_eq!(desk.paid(), 1);
}

#[test]
fn old_rows_changed_before_the_locks_were_acquired_stay_on_disk() {
    let desk = Desk::new(|_| {});
    let disk = &desk.records.disk;
    let id = desk.ready().id;
    let path = desk.files("json").remove(0);
    for restore_row in [false, true] {
        desk.records.remove(&id).unwrap();
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(std::time::SystemTime::now() - Duration::from_secs(31 * 24 * 60 * 60))
            .unwrap();
        let disk_at_lock = Arc::clone(disk);
        let id_at_lock = id.clone();
        let path_at_lock = path.clone();
        *disk.before_change_lock.lock().unwrap() = Some(Box::new(move || {
            disk_at_lock
                .change(&id_at_lock, |record| {
                    record.removed = !restore_row;
                    record.description.push('!');
                    Ok(())
                })
                .unwrap();
            if restore_row {
                File::options()
                    .write(true)
                    .open(path_at_lock)
                    .unwrap()
                    .set_modified(
                        std::time::SystemTime::now() - Duration::from_secs(31 * 24 * 60 * 60),
                    )
                    .unwrap();
            }
        }));
        disk.delete_old();
        assert!(path.is_file());
    }
}

#[test]
fn an_oversized_small_file_leaves_the_saved_contents() {
    let folder = tempfile::tempdir().unwrap();
    let records = Records::open(&folders(folder.path()), &mira()).unwrap();
    let disk = &records.disk;
    disk.change_file("test", |_| Ok("saved".to_owned()))
        .unwrap();
    let error = disk
        .change_file("test", |_| Ok("x".repeat(256 * 1024 + 1)))
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::Storage);
    assert_eq!(
        disk.small_file("test").unwrap().as_deref(),
        Some(b"saved".as_slice())
    );
}
