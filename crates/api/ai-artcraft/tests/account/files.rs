//! Marking a picture private, and the file.
mod downloads;

use super::*;
use crate::fake::{busy, status};
use craft_ai_artcraft::account::generate::{Privacy, SaveProblem};
use craft_ai_artcraft::account::{Clock, ErrorKind};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::Duration;

impl Studio {
    /// A picture that is finished at ArtCraft, and `answer` for the rest of the way.
    fn finished(
        answer: impl Fn(&Recorded) -> Option<Reply> + Send + Sync + 'static,
    ) -> (Self, JobId) {
        let studio = Self::new();
        let id = studio.started().id;
        studio.answer(answer);
        (studio, id)
    }

    fn again(&self, id: &JobId, folder: Option<&Path>) -> Result<Job, Error> {
        self.generator
            .download_again(id, folder, &CancelToken::new())
    }
}

fn only(
    path: &'static str,
    answer: impl Fn() -> Reply + Send + Sync + 'static,
) -> impl Fn(&Recorded) -> Option<Reply> + Send + Sync {
    move |request| (request.path == path).then(&answer)
}

const NOT_DOWNLOADED: JobState = JobState::Finished {
    why: Some(SaveProblem::Download),
};

#[test]
fn a_picture_that_cannot_be_made_private_is_saved_all_the_same() {
    let (studio, id) = Studio::finished(only(PRIVATE, || status(500)));
    let done = studio.advance(&id).unwrap();
    assert!(matches!(done.job.state, JobState::Ready { .. }));
    assert_eq!((done.job.private, done.next), (Privacy::Failed, None));
    assert_eq!(studio.asked(PRIVATE), 3);

    studio.advance(&id).unwrap();
    assert_eq!(studio.asked(PRIVATE), 3, "not again until the next start");
    assert_eq!(
        studio
            .generator
            .make_private(&id, &CancelToken::new())
            .unwrap()
            .private,
        Privacy::Failed
    );
    assert_eq!(studio.asked(PRIVATE), 6, "the person asked");

    studio.answer(|_| None);
    let next_start = studio.restarted();
    assert_eq!(next_start.unfinished().unwrap(), std::slice::from_ref(&id));
    assert_eq!(
        next_start
            .advance(&id, &CancelToken::new())
            .unwrap()
            .job
            .private,
        Privacy::Private
    );
    assert_eq!((studio.asked(PRIVATE), studio.asked(FILE)), (7, 1));
}

#[test]
fn a_mark_that_is_not_in_the_record_is_made_again() {
    let (studio, id) = Studio::finished(only(PRIVATE, || status(500)));
    assert_eq!(studio.advance(&id).unwrap().job.private, Privacy::Failed);
    let next_start = studio.restarted();
    let mend = studio.unreadable_during(&id, PRIVATE, || None);
    assert_eq!(
        next_start
            .advance(&id, &CancelToken::new())
            .unwrap_err()
            .kind,
        ErrorKind::Damaged
    );
    mend();
    studio.answer(|_| None);
    assert_eq!(
        next_start
            .advance(&id, &CancelToken::new())
            .unwrap()
            .job
            .private,
        Privacy::Private
    );
}

#[test]
fn a_saved_picture_that_is_not_in_the_record_is_not_downloaded_again() {
    let studio = Studio::new();
    let id = studio.started().id;
    let mend = studio.unreadable_during(&id, FILE, || None);
    assert_eq!(studio.advance(&id).unwrap_err().kind, ErrorKind::Damaged);
    mend();
    studio.answer(|_| None);
    let JobState::Ready { file } = studio.advance(&id).unwrap().job.state else {
        panic!("saved")
    };
    assert_eq!((studio.pictures().len(), studio.asked(FILE)), (1, 1));
    assert_eq!(
        file.canonicalize().unwrap(),
        studio.pictures()[0].canonicalize().unwrap()
    );

    // The person asks for another copy, and each one is downloaded, also after one that is not in the record.
    let chosen = studio.folder.path().join("chosen");
    let mend = studio.unreadable_during(&id, FILE, || None);
    assert_eq!(
        studio.again(&id, Some(&chosen)).unwrap_err().kind,
        ErrorKind::Damaged
    );
    mend();
    studio.answer(|_| None);
    studio.again(&id, None).unwrap();
    assert_eq!(
        (
            files_in(&chosen).len(),
            studio.pictures().len(),
            studio.asked(FILE)
        ),
        (1, 2, 3)
    );
}

#[test]
fn a_new_copy_that_fails_does_not_lose_the_picture_that_was_written() {
    let studio = Studio::new();
    let id = studio.started().id;
    let mend = studio.unreadable_during(&id, FILE, || None);
    assert_eq!(studio.advance(&id).unwrap_err().kind, ErrorKind::Damaged);
    mend();
    for answer in [|| status(404), || busy("60")] {
        studio.always(FILE, answer);
        assert!(studio.again(&id, None).is_err());
    }
    let asked = studio.asked(FILE);
    assert!(matches!(
        studio.advance(&id).unwrap().job.state,
        JobState::Ready { .. }
    ));
    assert_eq!((studio.pictures().len(), studio.asked(FILE)), (1, asked));
}

#[test]
fn a_step_that_another_window_did_is_not_waited_for() {
    let marks = AtomicUsize::new(0);
    let (studio, id) = Studio::finished(move |request| match request.path.as_str() {
        PRIVATE if marks.fetch_add(1, Ordering::SeqCst) == 0 => Some(busy("60")),
        FILE => Some(busy("3000")),
        _ => None,
    });
    studio.advance(&id).unwrap();
    assert_eq!(
        studio
            .restarted()
            .make_private(&id, &CancelToken::new())
            .unwrap()
            .private,
        Privacy::Private
    );
    studio.clock.pause(Duration::from_secs(60), None);
    assert_eq!(
        studio.advance(&id).unwrap().next,
        Some(Duration::from_secs(2940))
    );
}

#[test]
fn a_second_try_can_make_it_private() {
    let tries = AtomicUsize::new(0);
    let (studio, id) = Studio::finished(move |request| {
        (request.path == PRIVATE && tries.fetch_add(1, Ordering::SeqCst) == 0).then(|| status(502))
    });
    assert_eq!(studio.advance(&id).unwrap().job.private, Privacy::Private);
    assert_eq!(studio.asked(PRIVATE), 2);
}

#[test]
fn a_long_pause_that_artcraft_asks_for_is_waited_out() {
    for path in [PRIVATE, FILE] {
        let tries = AtomicUsize::new(0);
        let (studio, id) = Studio::finished(move |request| {
            (request.path == path && tries.fetch_add(1, Ordering::SeqCst) < 2).then(|| busy("60"))
        });
        let first = studio.advance(&id).unwrap();
        assert_eq!(
            (first.next, first.job.private == Privacy::NotYet),
            (Some(Duration::from_secs(60)), path == PRIVATE),
            "{path}"
        );
        studio.advance(&id).unwrap();
        assert_eq!(
            studio.asked(path),
            1,
            "{path}: nothing is sent before the pause is over"
        );
        let done = studio.follow(&id);
        assert!(
            matches!(done.state, JobState::Ready { .. }),
            "{path}: {done:?}"
        );
        assert_eq!(
            (done.private, studio.asked(path)),
            (Privacy::Private, 3),
            "{path}"
        );

        // It has an end when every answer is the same.
        let (studio, id) = Studio::finished(only(path, || busy("60")));
        let done = studio.follow(&id);
        assert_eq!(
            (
                done.private == Privacy::Failed,
                done.state == NOT_DOWNLOADED
            ),
            (path == PRIVATE, path == FILE),
            "{path}: {done:?}"
        );
        assert_eq!(studio.asked(path), 3, "{path}");
    }
}

#[test]
fn a_long_pause_after_a_press_is_waited_out_by_the_next_call() {
    let (studio, id) = Studio::finished(only(PRIVATE, || status(500)));
    assert_eq!(studio.advance(&id).unwrap().job.private, Privacy::Failed);
    studio.always(PRIVATE, || busy("60"));
    assert_eq!(
        studio
            .generator
            .make_private(&id, &CancelToken::new())
            .unwrap_err()
            .kind,
        ErrorKind::RateLimited
    );
    studio.answer(|_| None);
    assert_eq!(studio.follow(&id).private, Privacy::Private);
}

#[test]
fn a_picture_for_a_chosen_folder_is_not_saved_somewhere_else_later() {
    let (studio, id) = Studio::finished(only(FILE, || status(500)));
    assert_eq!(studio.advance(&id).unwrap().job.state, NOT_DOWNLOADED);
    studio.always(FILE, || busy("60"));
    let chosen = studio.folder.path().join("chosen");
    assert_eq!(
        studio.again(&id, Some(&chosen)).unwrap_err().kind,
        ErrorKind::RateLimited
    );
    studio.answer(|_| None);
    let (asked, next) = (studio.asked(FILE), studio.advance(&id).unwrap());
    assert_eq!(
        (next.job.state, next.next, studio.asked(FILE)),
        (NOT_DOWNLOADED, None, asked)
    );
}

#[test]
fn a_pause_for_the_download_does_not_hold_up_marking_the_picture_private() {
    let marks = AtomicUsize::new(0);
    let (studio, id) = Studio::finished(move |request| match request.path.as_str() {
        PRIVATE if marks.fetch_add(1, Ordering::SeqCst) == 0 => Some(busy("60")),
        FILE => Some(busy("3000")),
        _ => None,
    });
    assert_eq!(
        studio.advance(&id).unwrap().next,
        Some(Duration::from_secs(60))
    );
    studio.clock.pause(Duration::from_secs(60), None);
    let second = studio.advance(&id).unwrap();
    assert_eq!(
        (second.job.private, second.next),
        (Privacy::Private, Some(Duration::from_secs(2940)))
    );
    assert_eq!(studio.asked(FILE), 1);
}

#[test]
fn a_press_does_not_end_a_download_that_waits_for_its_time() {
    let (studio, id) = Studio::finished(only(FILE, || busy("60")));
    studio.advance(&id).unwrap();
    assert_eq!(
        studio
            .again(&id, Some(studio.folder.path()))
            .unwrap_err()
            .kind,
        ErrorKind::RateLimited
    );
    assert_eq!(
        studio.advance(&id).unwrap().next,
        Some(Duration::from_secs(60))
    );
    studio.answer(|_| None);
    assert!(matches!(studio.follow(&id).state, JobState::Ready { .. }));
}

#[test]
fn a_canceled_call_leaves_no_failed_tries_behind() {
    let cancel = CancelToken::new();
    let (stop, marks) = (cancel.clone(), AtomicUsize::new(0));
    let (studio, id) = Studio::finished(only(PRIVATE, move || {
        if marks.fetch_add(1, Ordering::SeqCst) == 1 {
            stop.cancel();
        }
        status(500)
    }));
    assert_eq!(
        studio.generator.advance(&id, &cancel).unwrap_err().kind,
        ErrorKind::Cancelled
    );
    // The canceled work can hold the job a moment longer, and `follow` waits for that.
    assert_eq!(studio.follow(&id).private, Privacy::Failed);
    assert_eq!(studio.asked(PRIVATE), 5);
}

#[test]
fn a_mark_counts_as_failed_only_while_artcraft_can_be_reached() {
    for check in [200, 503] {
        let (studio, id) = Studio::finished(move |request| match request.path.as_str() {
            PRIVATE => Some(Reply::Raw(Vec::new())),
            CHECK if check == 503 && request.header("session").is_some() => Some(status(503)),
            _ => None,
        });
        assert_eq!(
            studio.advance(&id).unwrap().job.private,
            Privacy::Failed,
            "{check}"
        );
        assert_eq!(studio.asked(PRIVATE), 3, "{check}");
    }

    let gone = Arc::new(AtomicUsize::new(0));
    let (studio, id) = Studio::finished(move |request| match request.path.as_str() {
        PRIVATE => {
            gone.store(1, Ordering::SeqCst);
            Some(Reply::Raw(Vec::new()))
        }
        CHECK if gone.load(Ordering::SeqCst) == 1 => Some(Reply::Raw(Vec::new())),
        _ => None,
    });
    assert_eq!(studio.advance(&id).unwrap_err().kind, ErrorKind::Network);
    assert_eq!(
        studio.records.job(&id).unwrap().unwrap().private,
        Privacy::NotYet
    );
}

#[test]
fn tries_that_failed_still_count_after_the_connection_was_gone() {
    let marks = Arc::new(AtomicUsize::new(0));
    let (studio, id) = Studio::finished(move |request| match request.path.as_str() {
        PRIVATE if marks.fetch_add(1, Ordering::SeqCst) < 2 => Some(busy("60")),
        // From the third mark on nothing is answered.
        PRIVATE => Some(Reply::Raw(Vec::new())),
        CHECK if marks.load(Ordering::SeqCst) > 2 => Some(Reply::Raw(Vec::new())),
        _ => None,
    });
    for _ in 0..2 {
        assert_eq!(
            studio.advance(&id).unwrap().next,
            Some(Duration::from_secs(60))
        );
        studio.clock.pause(Duration::from_secs(60), None);
    }
    assert_eq!(studio.advance(&id).unwrap_err().kind, ErrorKind::Network);
    assert_eq!(
        studio.records.job(&id).unwrap().unwrap().private,
        Privacy::NotYet,
        "this one is no failed try"
    );

    studio.always(PRIVATE, || busy("60"));
    let last = studio.advance(&id).unwrap();
    assert_eq!(
        (last.job.private, last.next),
        (Privacy::Failed, None),
        "two tries had failed before"
    );
    assert_eq!(studio.asked(PRIVATE), 4);
}
