//! The picture's file.
use super::*;

#[test]
fn a_cancel_while_the_connection_goes_leaves_no_failed_tries_behind() {
    let cancel = CancelToken::new();
    let (stop, marks, is_gone) = (cancel.clone(), AtomicUsize::new(0), AtomicBool::new(false));
    let (studio, id) = Studio::finished(move |request| match request.path.as_str() {
        PRIVATE if marks.fetch_add(1, Ordering::SeqCst) == 2 => {
            is_gone.store(true, Ordering::SeqCst);
            stop.cancel();
            Some(Reply::Raw(Vec::new()))
        }
        PRIVATE => Some(status(500)),
        CHECK if is_gone.swap(false, Ordering::SeqCst) => Some(Reply::Raw(Vec::new())),
        _ => None,
    });
    assert_eq!(
        studio.generator.advance(&id, &cancel).unwrap_err().kind,
        ErrorKind::Cancelled
    );
    assert_eq!(studio.follow(&id).private, Privacy::Failed);
    assert_eq!(studio.asked(PRIVATE), 6, "three more");
}

#[test]
fn a_canceled_download_does_not_keep_the_job() {
    let cancel = CancelToken::new();
    let stop = cancel.clone();
    let (end, wait) = mpsc::channel::<()>();
    let wait = Mutex::new(wait);
    let (studio, id) = Studio::finished(only(FILE, move || {
        stop.cancel();
        // The time is only for a broken build, which would wait for this answer.
        let _ = wait.lock().unwrap().recv_timeout(Duration::from_secs(10));
        Reply::Raw(Vec::new())
    }));
    assert_eq!(
        studio.generator.advance(&id, &cancel).unwrap_err().kind,
        ErrorKind::Cancelled
    );
    // The first download has no answer yet.
    studio.answer(|_| None);
    assert!(matches!(
        studio.again(&id, None).unwrap().state,
        JobState::Ready { .. }
    ));
    drop(end);
}

#[test]
fn a_refused_mark_asks_whether_the_session_ended() {
    let (studio, id) = Studio::finished(only(PRIVATE, || status(401)));
    assert_eq!(
        studio.advance(&id).unwrap().job.private,
        Privacy::Failed,
        "the session is good"
    );
    assert_eq!(studio.asked(PRIVATE), 1);

    let marked = Arc::new(AtomicUsize::new(0));
    let (studio, id) = Studio::finished(move |request| match request.path.as_str() {
        PRIVATE => {
            marked.fetch_add(1, Ordering::SeqCst);
            Some(status(401))
        }
        CHECK if marked.load(Ordering::SeqCst) > 0 => {
            Some(json(r#"{"success":true,"logged_in":false}"#))
        }
        _ => None,
    });
    assert_eq!(studio.advance(&id).unwrap_err().kind, ErrorKind::Auth);
    let job = studio.records.job(&id).unwrap().unwrap();
    assert_eq!(job.private, Privacy::NotYet);
    assert!(
        matches!(job.state, JobState::Ready { .. }),
        "the picture is saved first: {job:?}"
    );
}

#[test]
fn a_picture_that_is_not_there_cannot_be_made_private() {
    let (studio, id) = Studio::finished(only(PRIVATE, || status(404)));
    assert_eq!(studio.advance(&id).unwrap().job.private, Privacy::Failed);
    assert_eq!(studio.asked(PRIVATE), 1);
    let making = studio.write(json!({ "stage": "started", "job": "another" }));
    assert_eq!(
        studio
            .generator
            .make_private(&making, &CancelToken::new())
            .unwrap_err()
            .kind,
        ErrorKind::InvalidRequest
    );
}

#[test]
fn a_computer_without_a_connection_has_not_failed_to_make_it_private() {
    let studio = Studio::new();
    let id = studio.started().id;
    studio.advance(&id).unwrap();
    let id = studio.write(json!({ "stage": "saved", "job": "needle_job", "media": "needle_media", "file": "/none.png", "id": id.as_str() }));
    // The account is known for a minute, and the connection is gone.
    let closed = Server::closed();
    let mut config = AccountConfig::new(closed.url.as_str());
    config.clock = studio.clock.clone();
    let offline = ArtCraftAccount::new(config)
        .unwrap()
        .generator(Arc::new(Website), &studio.records);
    let error = offline.make_private(&id, &CancelToken::new()).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Network);
    assert_eq!(
        studio.records.job(&id).unwrap().unwrap().private,
        Privacy::NotYet
    );
    assert!(offline.pause_after(&id, &error).is_some());
}

#[test]
fn a_picture_of_another_host_is_not_asked_for() {
    for address in [
        "https://pictures.example/needle/file.png",
        "file:///needle/file.png",
        "not an address",
    ] {
        let (studio, id) = Studio::finished(only(JOB, move || finished(address)));
        let done = studio.advance(&id).unwrap();
        assert_eq!(
            (done.job.state, done.next),
            (NOT_DOWNLOADED, None),
            "{address}"
        );
        assert_eq!(studio.asked(FILE), 0);
        assert!(studio.pictures().is_empty());
    }
}

#[test]
fn a_file_that_is_no_picture_or_too_large_is_not_saved() {
    let too_long = || {
        Reply::Raw(
            format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
                128 * 1024 * 1024 + 1
            )
            .into_bytes(),
        )
    };
    let files: [fn() -> Reply; 4] = [
        too_long,
        || file(&png(20_000, 20_000)),
        || file(b"<html>"),
        || status(404),
    ];
    for (n, answer) in files.into_iter().enumerate() {
        let (studio, id) = Studio::finished(only(FILE, answer));
        assert_eq!(
            studio.advance(&id).unwrap().job.state,
            NOT_DOWNLOADED,
            "{n}"
        );
        assert_eq!(studio.asked(FILE), 1, "{n}: another try gives the same");
        assert!(studio.pictures().is_empty(), "{n}");
        assert!(studio.again(&id, None).is_err(), "{n}");
    }
}

#[test]
fn a_download_is_tried_three_times_and_again_when_the_person_asks() {
    let (studio, id) = Studio::finished(only(FILE, || status(503)));
    let done = studio.advance(&id).unwrap();
    assert_eq!(
        (done.job.state, done.job.private, done.next),
        (NOT_DOWNLOADED, Privacy::Private, None)
    );
    assert_eq!(studio.asked(FILE), 3);
    studio.advance(&id).unwrap();
    assert_eq!(studio.asked(FILE), 3);
    assert_eq!(
        studio.restarted().unfinished().unwrap(),
        std::slice::from_ref(&id)
    );

    studio.answer(|_| None);
    let saved = studio.again(&id, None).unwrap();
    assert!(matches!(saved.state, JobState::Ready { .. }));
    assert_eq!((studio.paid(), studio.asked(PRIVATE)), (1, 1));
}

#[test]
fn a_download_that_takes_too_long_ends() {
    let studio = Studio::with(|config| config.made_picture_timeout = Duration::from_millis(100));
    let id = studio.started().id;
    studio.always(FILE, || Reply::Held("begins".to_owned()));
    assert_eq!(studio.advance(&id).unwrap().job.state, NOT_DOWNLOADED);
    assert!(studio.pictures().is_empty());
}

#[test]
fn a_file_is_named_by_the_time_of_the_press_and_replaces_none() {
    let studio = Studio::new();
    let id = studio.started().id;
    studio.follow(&id);
    let first = studio.pictures().remove(0);
    let name = first.file_name().unwrap().to_str().unwrap();
    let digits: String = name
        .chars()
        .map(|c| if c.is_ascii_digit() { '0' } else { c })
        .collect();
    assert_eq!(digits, "Picture 0000-00-00 00.00.00.png");
    assert!(
        first
            .parent()
            .unwrap()
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("mira-")
    );

    std::fs::write(&first, "the person's own").unwrap();
    let JobState::Ready { file: second } = studio.again(&id, None).unwrap().state else {
        panic!("saved")
    };
    assert_eq!(
        second.file_name().unwrap().to_str().unwrap(),
        name.replace(".png", " 2.png")
    );
    assert_eq!(std::fs::read(first).unwrap(), b"the person's own");
}

#[test]
fn a_picture_can_be_downloaded_into_another_folder() {
    let studio = Studio::new();
    let id = studio.started().id;
    studio.follow(&id);
    std::fs::remove_file(studio.pictures().remove(0)).unwrap();
    assert!(matches!(studio.state(&id), JobState::FileMissing { .. }));

    let chosen = studio.folder.path().join("chosen");
    let JobState::Ready { file } = studio.again(&id, Some(&chosen)).unwrap().state else {
        panic!("saved")
    };
    assert_eq!(file.parent().unwrap(), chosen);
    assert_eq!(studio.state(&id), JobState::Ready { file });

    let blocked = studio.folder.path().join("blocked");
    std::fs::write(&blocked, "").unwrap();
    assert_eq!(
        studio.again(&id, Some(&blocked)).unwrap_err().kind,
        ErrorKind::Storage
    );
    assert!(
        matches!(studio.state(&id), JobState::Ready { .. }),
        "the saved one still counts"
    );
}

#[test]
fn only_a_finished_picture_can_be_downloaded_again() {
    let studio = Studio::new();
    for stage in ["sending", "started", "refused", "failed"] {
        let id = studio.write(json!({ "stage": stage, "job": "needle_job" }));
        assert_eq!(
            studio.again(&id, None).unwrap_err().kind,
            ErrorKind::InvalidRequest,
            "{stage}"
        );
    }
    assert_eq!(studio.server.count(), 0);
}

#[test]
fn a_finished_picture_has_a_page_on_the_website() {
    let studio = Studio::new();
    let job = studio.started();
    assert!(job.web_address().is_none());
    let page = studio.follow(&job.id).web_address().unwrap();
    assert_eq!(
        page.expose(),
        "https://app.getartcraft.com/media/needle_media"
    );
}
