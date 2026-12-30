//! Files and locks that are not given for a moment.
use super::*;

#[test]
fn a_file_that_the_system_does_not_give_at_first_is_read_again() {
    let mut reads = 0;
    let listed = read_again(|| {
        reads += 1;
        let not_read = (reads < 3).then(|| Error::new(ErrorKind::Storage, "in use"));
        Ok(Listed {
            kept: Vec::new(),
            unreadable: 0,
            not_read,
            unread: Vec::new(),
        })
    });
    assert!(listed.unwrap().not_read.is_none());
    assert_eq!(reads, 3);
}

#[test]
fn a_record_that_an_earlier_try_read_stays_in_the_list() {
    let desk = Desk::new(|_| {});
    let first = desk.records.disk.known(&desk.started().id).unwrap();
    let of = |id: &str, pressed_at| Kept {
        record: Record {
            id: JobId::parse(&id.repeat(32)).unwrap(),
            pressed_at,
            ..first.record.clone()
        },
        unsaved: false,
    };
    let (older, newer, gone) = (of("a", 1), of("b", 2), of("c", 3));
    let mut reads = 0;
    let listed = read_again(|| {
        reads += 1;
        // The files take turns, and the third record is deleted after the first try.
        let (kept, unread) = if reads == 1 {
            (vec![newer.clone(), gone.clone()], &older)
        } else {
            (vec![older.clone()], &newer)
        };
        let not_read = Some(Error::new(ErrorKind::Storage, "in use"));
        Ok(Listed {
            kept,
            unreadable: 1,
            not_read,
            unread: vec![unread.record.id.clone()],
        })
    })
    .unwrap();
    let ids: Vec<_> = listed.kept.into_iter().map(|kept| kept.record.id).collect();
    assert_eq!(
        ids,
        [newer.record.id, older.record.id],
        "newest first, without the deleted one"
    );
    assert!(
        listed.not_read.is_some(),
        "a decision that needs all of them still sees that one is missing"
    );
}

#[test]
fn a_paid_picture_is_not_left_behind_when_its_record_is_not_given_for_a_moment() {
    let desk = Desk::new(|_| {});
    let job = desk.started();
    let refuse = || *desk.records.disk.reads_refused.lock().unwrap() = 3;
    refuse();
    assert_eq!(
        desk.generator.unfinished().unwrap(),
        std::slice::from_ref(&job.id)
    );
    refuse();
    desk.records.stop_waiting(&job.id).unwrap();
    refuse();
    let done = desk.advance(&job).job;
    assert!(matches!(done.state, JobState::Ready { .. }), "{done:?}");
    assert_eq!((done.waiting, done.private), (false, Privacy::Private));
}

#[test]
fn what_another_window_wrote_is_kept_when_its_record_is_not_given_for_a_moment() {
    let calls: [fn(&Records, &JobId); 6] = [
        |records, _| records.disk.write_newer(),
        |records, _| {
            // The other window has the lock at the last of the tries, and the file is in use after that too.
            *records.disk.change_held.lock().unwrap() = [vec![FREE; 49], vec![FOR_LONG]].concat();
            *records.disk.reads_refused.lock().unwrap() = 51;
            records.disk.write_newer();
        },
        |records, _| {
            // It has the lock for a second time, right before the last of the tries.
            *records.disk.change_held.lock().unwrap() =
                [vec![FREE, FOR_LONG], vec![FREE; 47], vec![FOR_LONG]].concat();
            *records.disk.reads_refused.lock().unwrap() = 49;
            records.disk.write_newer();
        },
        |records, _| {
            // After the refused locks, only the last of the 50 new reads gets the file.
            *records.disk.change_held.lock().unwrap() = vec![FREE, FOR_LONG, FOR_LONG];
            *records.disk.reads_refused.lock().unwrap() = 1 + 49;
            records.disk.write_newer();
        },
        |records, id| records.stop_waiting(id).unwrap(),
        |records, id| {
            *records.disk.change_held.lock().unwrap() = [vec![FREE; 48], vec![FOR_LONG]].concat();
            *records.disk.reads_refused.lock().unwrap() = 50;
            records.stop_waiting(id).unwrap();
        },
    ];
    for (n, call) in calls.into_iter().enumerate() {
        let desk = Desk::new(|trouble| trouble.full.store(true, Ordering::SeqCst));
        let id = desk.started().id;
        let disk = &desk.records.disk;
        let theirs = Record {
            stage: Stage::Finished,
            media: Some("m_1".to_owned()),
            ..disk.known(&id).unwrap().record
        };
        fs::write(desk.files("json").remove(0), theirs.to_json()).unwrap();
        desk.trouble.full.store(false, Ordering::SeqCst);
        *disk.reads_refused.lock().unwrap() = 3;
        call(&desk.records, &id);
        let kept = disk.known(&id).unwrap();
        assert_eq!(
            (kept.record.stage, kept.unsaved),
            (Stage::Finished, false),
            "{n}"
        );
    }
}

#[test]
fn the_answer_to_a_paid_request_is_written_over_a_record_that_is_never_given() {
    let desk = Desk::new(|_| {});
    let id = desk.started().id;
    let disk = &desk.records.disk;
    let answered = disk.known(&id).unwrap().record;
    let file = desk.files("json").remove(0);
    fs::write(
        &file,
        Record {
            stage: Stage::Sending,
            job: None,
            ..answered.clone()
        }
        .to_json(),
    )
    .unwrap();
    disk.keep(answered);
    *disk.reads_refused.lock().unwrap() = 1000;
    disk.write_newer();
    *disk.reads_refused.lock().unwrap() = 0;
    assert!(fs::read_to_string(&file).unwrap().contains("job_1"));
    assert!(!disk.known(&id).unwrap().unsaved);
}

#[test]
fn a_lock_that_is_refused_between_the_tries_does_not_end_them() {
    let desk = Desk::new(|_| {});
    let id = desk.started().id;
    let disk = &desk.records.disk;
    let answered = disk.known(&id).unwrap().record;
    let file = desk.files("json").remove(0);
    let older = Record {
        stage: Stage::Sending,
        job: None,
        ..answered.clone()
    }
    .to_json();
    let refuse = |reads, locks: &[Duration]| {
        *disk.reads_refused.lock().unwrap() = reads;
        *disk.change_held.lock().unwrap() = locks.to_vec();
    };
    // Another window can have the lock at the first try too. With the last ones the lock is not free at any
    // later try.
    let cases = [
        ([vec![FOR_LONG; 1], vec![FREE]], false),
        ([vec![FOR_LONG; 3], vec![FREE]], false),
        ([vec![FREE], vec![FOR_LONG; 1]], false),
        ([vec![FREE], vec![FOR_LONG; 3]], false),
        ([vec![FREE], vec![FOR_LONG; 200]], true),
    ];
    let cases = cases.map(|(locks, unsaved)| (locks.concat(), unsaved));
    for (locks, unsaved) in &cases {
        fs::write(&file, &older).unwrap();
        disk.keep(answered.clone());
        refuse(1000, locks);
        disk.write_newer();
        let asked = locks.len() - disk.change_held.lock().unwrap().len();
        assert_eq!(asked < locks.len(), *unsaved, "asked {asked} times");
        refuse(0, &[]);
        let kept = disk.known(&id).unwrap();
        assert_eq!(
            (kept.record.stage, kept.unsaved),
            (Stage::Started, *unsaved),
            "asked {asked} times"
        );
        assert_eq!(
            fs::read_to_string(&file).unwrap() == older,
            *unsaved,
            "nothing is written without the lock"
        );
    }
    disk.write_newer();
    assert!(
        fs::read_to_string(&file).unwrap().contains("job_1"),
        "the next call writes it"
    );

    // A change asks for the lock again too, also when the file is given while the lock is refused at once.
    for (locks, unsaved) in &cases {
        let wait = |record: &mut Record| {
            record.waiting = true;
            Ok(())
        };
        disk.change(&id, wait).unwrap();
        refuse(3, locks);
        assert_eq!(
            desk.records.stop_waiting(&id).err().map(|error| error.kind),
            unsaved.then_some(ErrorKind::Storage)
        );
        refuse(0, &[]);
        let kept = disk.known(&id).unwrap();
        assert_eq!(
            (kept.record.waiting, kept.unsaved),
            (false, *unsaved),
            "{} locks",
            locks.len()
        );
    }
}

/// No other window has the change lock.
const FREE: Duration = Duration::ZERO;

/// Runs `call` while a record's file is never given and another window has the change lock as in `locks`.
/// Returns how long the call waited for the lock.
fn waited(desk: &Desk, locks: &[Duration], call: impl FnOnce()) -> Duration {
    let disk = &desk.records.disk;
    *disk.reads_refused.lock().unwrap() = 1000;
    *disk.change_held.lock().unwrap() = locks.to_vec();
    *disk.change_waited.lock().unwrap() = Duration::ZERO;
    call();
    *disk.reads_refused.lock().unwrap() = 0;
    disk.change_held.lock().unwrap().clear();
    *disk.change_waited.lock().unwrap()
}

#[test]
fn a_call_that_asks_for_the_lock_at_every_try_does_not_wait_for_it_every_time() {
    let desk = Desk::new(|_| {});
    let id = desk.started().id;
    let disk = &desk.records.disk;
    let answered = disk.known(&id).unwrap().record;
    let file = desk.files("json").remove(0);
    let older = Record {
        stage: Stage::Sending,
        job: None,
        ..answered.clone()
    }
    .to_json();

    // After two waits there is too little time for a third one. A lock that is free later is still taken.
    let cases = [
        (vec![FOR_MOST; 2], false),
        (vec![FOR_MOST; 5], false),
        (vec![FOR_MOST; 200], true),
    ];
    for (locks, unsaved) in &cases {
        let unsaved = *unsaved;
        fs::write(&file, &older).unwrap();
        disk.keep(answered.clone());
        assert!(
            waited(&desk, locks, || disk.write_newer()) <= LOCK_WAITS,
            "{} locks",
            locks.len()
        );
        assert_eq!(disk.known(&id).unwrap().unsaved, unsaved);
        assert_eq!(
            fs::read_to_string(&file).unwrap() == older,
            unsaved,
            "nothing is written without the lock"
        );
    }
    disk.write_newer();
    assert!(
        fs::read_to_string(&file).unwrap().contains("job_1"),
        "the next call writes it"
    );

    // The change is made to the copy in memory, since the file is not given.
    for (locks, unsaved) in &cases {
        let unsaved = *unsaved;
        disk.keep(Record {
            waiting: true,
            ..answered.clone()
        });
        fs::write(&file, &older).unwrap();
        let elapsed = waited(&desk, locks, || {
            assert_eq!(
                desk.records.stop_waiting(&id).err().map(|error| error.kind),
                unsaved.then_some(ErrorKind::Storage)
            );
        });
        assert!(elapsed <= LOCK_WAITS, "{} locks", locks.len());
        let kept = disk.known(&id).unwrap();
        assert_eq!((kept.record.waiting, kept.unsaved), (false, unsaved));
        assert_eq!(
            fs::read_to_string(&file).unwrap() == older,
            unsaved,
            "nothing is written without the lock"
        );
    }
}
