//! Erasing the records.
use super::*;

#[test]
fn erasing_beside_a_change_leaves_no_record() {
    let desk = Desk::new(|_| {});
    let job = desk.ready();
    let (records, erasing) = (desk.records.clone(), Arc::new(Mutex::new(None)));
    let started = Arc::clone(&erasing);
    *desk.trouble.during.lock().unwrap() = Some(Box::new(move || {
        let theirs = records.clone();
        *started.lock().unwrap() = Some(std::thread::spawn(move || theirs.erase()));
        // The record is written after this, so the call above comes while the change has the lock.
        while records.disk.waits.load(Ordering::SeqCst) == 0 {
            std::thread::yield_now();
        }
    }));
    desk.records.stop_waiting(&job.id).unwrap();
    let erasing = erasing.lock().unwrap().take().unwrap();
    assert_eq!(erasing.join().unwrap().unwrap(), 0);
    assert_eq!(*desk.trouble.deleted_alone.lock().unwrap(), [true]);
    assert_eq!(
        desk.records.stop_waiting(&job.id).unwrap_err().kind,
        ErrorKind::Gone
    );
    assert!(desk.files("json").is_empty());
}

#[test]
fn nothing_is_erased_while_another_window_changes_a_record() {
    let desk = Desk::new(|_| {});
    desk.ready();
    *desk.records.disk.change_held.lock().unwrap() = vec![FOR_LONG];
    assert_eq!(desk.records.erase().unwrap_err().kind, ErrorKind::Storage);
    assert_eq!(
        (
            desk.files("json").len(),
            desk.records.jobs().unwrap().jobs.len()
        ),
        (1, 1)
    );
    assert_eq!(desk.records.erase().unwrap(), 0);
}

#[test]
fn erasing_beside_a_press_does_not_stop_it() {
    let desk = Desk::new(|_| {});
    let done = desk.ready();
    let (approval, records) = (desk.approval(), desk.records.clone());
    let left = Arc::new(Mutex::new(None));
    let counted = Arc::clone(&left);
    *desk.trouble.staged.lock().unwrap() = Some(Box::new(move || {
        *counted.lock().unwrap() = Some(records.erase().unwrap())
    }));
    let sent = desk
        .generator
        .submit(approval, &CancelToken::new())
        .unwrap();
    let Submitted::Started(job) = sent else {
        panic!("{sent:?}")
    };
    assert_eq!(
        *left.lock().unwrap(),
        Some(1),
        "the picture whose record was being written"
    );
    assert!(desk.records.job(&done.id).unwrap().is_none());
    assert_eq!(
        desk.after_a_restart()
            .iter()
            .map(|job| &job.id)
            .collect::<Vec<_>>(),
        [&job.id]
    );
}

#[test]
fn a_record_that_somebody_works_on_is_not_erased() {
    let desk = Desk::new(|_| {});
    let job = desk.ready();
    let left = desk
        .files("json")
        .remove(0)
        .with_file_name(craft_atomic::temp_name(&format!(
            "{}.json",
            job.id.as_str()
        )));
    fs::write(&left, "A red fox").unwrap();
    let working = desk.records.disk.lock_job(&job.id).ok().unwrap();
    assert_eq!(
        desk.records.erase().unwrap(),
        1,
        "both files are of one picture"
    );
    assert!(desk.records.job(&job.id).unwrap().is_some() && left.exists());
    // A program that is being started has such a copy of every open file.
    let copy = working.0.try_clone().unwrap();
    drop(working);
    assert_eq!(desk.records.erase().unwrap(), 0);
    assert!(!left.exists());
    drop(copy);
}

#[cfg(unix)]
#[test]
fn files_stay_while_nobody_can_say_whether_their_job_is_worked_on() {
    let desk = Desk::new(|_| {});
    desk.ready();
    let record = desk.files("json").remove(0);
    let first = record.with_file_name(format!("{}.lock", "a".repeat(32)));
    let left = record.with_file_name(craft_atomic::temp_name(&format!("{}.json", "a".repeat(32))));
    fs::write(&left, "A red fox").unwrap();
    let locks = [first, record.with_extension("lock")];
    for lock in &locks {
        // A link to itself cannot be opened.
        let _ = fs::remove_file(lock);
        std::os::unix::fs::symlink(lock, lock).unwrap();
    }
    assert_eq!(desk.records.erase().unwrap_err().kind, ErrorKind::Storage);
    assert!(left.exists() && record.exists());
    for lock in &locks {
        fs::remove_file(lock).unwrap();
    }
    assert_eq!(desk.records.erase().unwrap(), 0);
    assert!(!left.exists() && !record.exists());
}

#[cfg(unix)]
#[test]
fn a_named_pipe_in_place_of_a_job_lock_is_not_waited_for() {
    let desk = Desk::new(|_| {});
    desk.ready();
    let record = desk.files("json").remove(0);
    let lock = record.with_file_name(format!("{}.lock", "a".repeat(32)));
    let left = record.with_file_name(craft_atomic::temp_name(&format!("{}.json", "a".repeat(32))));
    fs::write(&left, "A red fox").unwrap();
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&lock)
            .status()
            .unwrap()
            .success()
    );
    // The calls run in a thread, so that an open that waits fails the test instead of holding up the run.
    let (sender, erased) = std::sync::mpsc::channel();
    let at = folders(desk.folder.path());
    std::thread::spawn(move || {
        let records = Records::open(&at, &mira()).unwrap();
        let _ = sender.send(records.erase().map_err(|error| error.kind));
    });
    let erased = erased
        .recv_timeout(Duration::from_secs(60))
        .expect("the open waited for the named pipe");
    assert_eq!(erased.unwrap_err(), ErrorKind::Storage);
    assert!(left.exists());
}

#[test]
fn what_a_stopped_write_left_is_deleted() {
    let desk = Desk::new(|_| {});
    let job = desk.started();
    let dir = desk.files("json").remove(0).parent().unwrap().to_owned();
    let leave = |target: &str| {
        let file = dir.join(craft_atomic::temp_name(target));
        fs::write(&file, "A red fox").unwrap();
        file
    };
    let open = || drop(Records::open(&folders(desk.folder.path()), &mira()).unwrap());
    let erase = || {
        assert_eq!(
            desk.records.erase().unwrap(),
            1,
            "the picture that is being made"
        )
    };
    let ways: [&dyn Fn(); 2] = [&open, &erase];
    let other = JobId::parse(&"a".repeat(32)).unwrap();
    let foreign = leave("notes.json");
    for delete in ways {
        let left = [
            leave(&format!("{}.json", job.id.as_str())),
            leave(&format!("{}.json", other.as_str())),
            leave("account.json"),
        ];
        delete();
        assert!(left.iter().all(|file| !file.exists()), "{left:?}");
        assert!(foreign.exists());
    }

    // It may belong to a write of the window that has the lock.
    let left = leave("account.json");
    let lock = File::create(dir.join("change.lock")).unwrap();
    lock.lock().unwrap();
    open();
    assert!(left.exists());
    drop(lock);

    // Another window writes the first record of a job.
    let first = leave(&format!("{}.json", other.as_str()));
    let working = desk.records.disk.lock_job(&other).ok().unwrap();
    open();
    assert!(first.exists() && !left.exists());
    assert_eq!(desk.records.erase().unwrap(), 2);
    assert!(first.exists());
    drop(working);
    desk.trouble.keeps.store(true, Ordering::SeqCst);
    assert_eq!(desk.records.erase().unwrap_err().kind, ErrorKind::Storage);
    desk.trouble.keeps.store(false, Ordering::SeqCst);
    erase();
    assert!(!first.exists());
}

#[test]
fn erasing_that_did_not_work_says_so_and_can_be_tried_again() {
    let keeps: fn(&Trouble) -> &AtomicBool = |trouble| &trouble.keeps;
    for trouble in [keeps, |trouble| &trouble.forgets] {
        let desk = Desk::new(|_| {});
        desk.ready();
        trouble(&desk.trouble).store(true, Ordering::SeqCst);
        assert_eq!(desk.records.erase().unwrap_err().kind, ErrorKind::Storage);
        trouble(&desk.trouble).store(false, Ordering::SeqCst);
        assert_eq!(
            desk.records.jobs().unwrap().jobs.len(),
            desk.files("json").len(),
            "a file that stays has its row"
        );
        assert_eq!(desk.records.erase().unwrap(), 0);
        assert!(desk.files("json").is_empty());
    }

    let desk = Desk::new(|_| {});
    desk.ready();
    desk.trouble.unable.store(true, Ordering::SeqCst);
    assert_eq!(
        desk.records.erase().unwrap(),
        0,
        "a disk with no way to flush a folder is no failure"
    );
}

#[test]
fn a_record_that_is_not_given_is_not_erased_unread() {
    let desk = Desk::new(|_| {});
    desk.ready();
    *desk.records.disk.reads_refused.lock().unwrap() = u32::MAX;
    assert_eq!(desk.records.erase().unwrap_err().kind, ErrorKind::Storage);
    assert_eq!(desk.files("json").len(), 1);
    *desk.records.disk.reads_refused.lock().unwrap() = 3;
    assert_eq!(
        desk.records.erase().unwrap(),
        0,
        "it waits for a file that is in use for a moment"
    );
}

#[test]
fn an_erased_record_that_was_only_in_memory_is_not_written_later() {
    let desk = Desk::new(|_| {});
    let job = desk.ready();
    desk.trouble.full.store(true, Ordering::SeqCst);
    assert_eq!(
        desk.records.stop_waiting(&job.id).unwrap_err().kind,
        ErrorKind::Storage
    );
    assert!(desk.records.job(&job.id).unwrap().unwrap().unsaved);
    let (file, record) = (
        desk.files("json").remove(0),
        desk.records.disk.known(&job.id).unwrap().record,
    );
    assert_eq!(desk.records.erase().unwrap(), 0);
    // One whose file was lost before.
    desk.records.disk.keep(record.clone());
    assert_eq!(
        (
            desk.files("json").len(),
            desk.records.jobs().unwrap().jobs.len()
        ),
        (0, 1)
    );
    assert_eq!(desk.records.erase().unwrap(), 0);
    // One whose file was damaged before. The whole record is known here, so it does not count as unreadable.
    fs::write(&file, "{").unwrap();
    desk.records.disk.keep(record);
    assert_eq!(desk.records.jobs().unwrap().unreadable, 0);
    assert_eq!(desk.records.erase().unwrap(), 0);
    desk.trouble.full.store(false, Ordering::SeqCst);
    desk.records.disk.write_newer();
    assert!(desk.files("json").is_empty() && desk.records.jobs().unwrap().jobs.is_empty());
}
