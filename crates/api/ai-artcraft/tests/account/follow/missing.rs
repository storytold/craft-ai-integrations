//! Jobs that ArtCraft does not find, and two windows.
use super::*;

#[test]
fn a_record_with_the_earliest_time_is_given_up_too() {
    let studio = Studio::new();
    let id = studio.write(json!({
        "stage": "started",
        "job": "needle_job",
        "missing_since": i64::MIN,
    }));
    studio.always(JOB, || status(404));
    for _ in 0..3 {
        studio.advance(&id).unwrap();
    }
    assert_eq!(studio.state(&id), JobState::Failed(Failure::Other));
}

#[test]
fn a_job_that_is_not_found_is_given_up_after_a_day_of_asking() {
    let studio = Studio::new();
    let id = studio.started_on_disk();
    studio.always(JOB, || status(404));
    studio.clock.move_date(2 * DAY);
    assert_eq!(
        studio.advance(&id).unwrap().next,
        seconds(60),
        "one answer after two days says little"
    );
    studio.clock.move_date(DAY - 1);
    studio.advance(&id).unwrap();
    assert!(
        studio.advance(&id).unwrap().next.is_some(),
        "not a whole day yet"
    );
    studio.clock.move_date(1);
    let given_up = studio.advance(&id).unwrap();
    assert_eq!(
        (given_up.job.state, given_up.next),
        (JobState::Failed(Failure::Other), None)
    );

    let asked = studio.asked(JOB);
    studio.advance(&id).unwrap();
    assert_eq!(
        studio.asked(JOB),
        asked,
        "not asked again until the next start"
    );
    let next_start = studio.restarted();
    assert_eq!(next_start.unfinished().unwrap(), std::slice::from_ref(&id));
    next_start.advance(&id, &CancelToken::new()).unwrap();
    next_start.advance(&id, &CancelToken::new()).unwrap();
    assert_eq!(studio.asked(JOB), asked + 1);

    studio.answer(|_| None);
    let found = studio
        .restarted()
        .follow(&id, &CancelToken::new(), &mut |_| {})
        .unwrap();
    assert!(matches!(found.state, JobState::Ready { .. }));
}

#[test]
fn another_answer_between_starts_the_day_anew() {
    let studio = Studio::new();
    let id = studio.started_on_disk();
    studio.always(JOB, || status(404));
    for _ in 0..3 {
        studio.advance(&id).unwrap();
    }
    studio.always(JOB, || status(500));
    studio.fails(&id);
    studio.clock.move_date(DAY);
    studio.always(JOB, || status(404));
    assert!(studio.advance(&id).unwrap().next.is_some());
    // No answer at all says nothing.
    let since = studio.read(&id)["missing_since"].clone();
    studio.always(JOB, || Reply::Raw(Vec::new()));
    studio.fails(&id);
    assert_eq!(studio.read(&id)["missing_since"], since);
}

#[test]
fn a_finished_job_without_a_picture_is_asked_a_few_times() {
    let studio = Studio::new();
    let id = studio.started().id;
    studio.always(JOB, || {
        job(json!({ "status": "complete_success" }), Value::Null)
    });
    for _ in 0..4 {
        let advanced = studio.advance(&id).unwrap();
        assert_eq!(
            (advanced.job.state, advanced.next),
            (JobState::Making { percent: None }, seconds(2))
        );
    }
    let given_up = studio.advance(&id).unwrap();
    assert_eq!(
        (given_up.job.state, given_up.next),
        (
            JobState::Finished {
                why: Some(SaveProblem::Download)
            },
            None
        )
    );
    assert_eq!(studio.read(&id)["stage"], "started");
    let asked = studio.asked(JOB);
    studio.advance(&id).unwrap();
    assert_eq!(studio.asked(JOB), asked);

    studio.answer(|_| None);
    let saved = studio
        .generator
        .download_again(&id, None, &CancelToken::new())
        .unwrap();
    assert!(matches!(saved.state, JobState::Ready { .. }), "{saved:?}");
    assert_eq!(
        (saved.private, studio.asked(JOB)),
        (Privacy::Private, asked + 1)
    );
}

#[test]
fn the_last_answer_without_a_picture_counts_once_it_is_in_the_record() {
    fn empty() -> Reply {
        job(json!({ "status": "complete_success" }), Value::Null)
    }
    let studio = Studio::new();
    let id = studio.started().id;
    studio.always(JOB, empty);
    for _ in 0..4 {
        studio.advance(&id).unwrap();
    }
    let mend = studio.unreadable_during(&id, JOB, || Some(empty()));
    assert_eq!(studio.fails(&id), ErrorKind::Damaged);
    mend();
    studio.always(JOB, empty);
    assert_eq!(
        studio.advance(&id).unwrap().job.state,
        JobState::Finished {
            why: Some(SaveProblem::Download)
        }
    );
}

#[test]
fn a_finished_job_without_a_picture_checks_whose_session_it_is() {
    let studio = Studio::new();
    let id = studio.started().id;
    studio.answer(|request| match request.path.as_str() {
        JOB => Some(job(json!({ "status": "complete_success" }), Value::Null)),
        CHECK => Some(json(
            r#"{"success":true,"logged_in":true,"user":{"user_token":"user_2","username":"noor"}}"#,
        )),
        _ => None,
    });
    assert_eq!(studio.fails(&id), ErrorKind::OtherAccount);
    assert_eq!(studio.state(&id), JobState::Making { percent: None });
}

#[test]
fn two_windows_do_the_work_once() {
    let studio = Studio::new();
    let id = studio.started().id;
    let lock = File::create(studio.dir().join(format!("{}.lock", id.as_str()))).unwrap();
    lock.lock().unwrap();
    let before = studio.server.count();
    let other = studio.advance(&id).unwrap();
    assert_eq!(
        (other.job.state, other.next),
        (JobState::Making { percent: None }, seconds(5))
    );
    assert_eq!(studio.server.count(), before);
    lock.unlock().unwrap();

    let second = studio.restarted();
    studio.advance(&id).unwrap();
    assert!(matches!(
        second.advance(&id, &CancelToken::new()).unwrap().job.state,
        JobState::Ready { .. }
    ));
    assert_eq!((studio.asked(PRIVATE), studio.asked(FILE)), (1, 1));
}

#[test]
fn a_request_on_its_way_in_another_window_is_not_a_question() {
    let studio = Studio::new();
    let id = studio.write(json!({}));
    let lock = File::create(studio.dir().join(format!("{ID}.lock"))).unwrap();
    lock.lock().unwrap();
    let advanced = studio.advance(&id).unwrap();
    assert_eq!(
        (advanced.job.state, advanced.next),
        (JobState::Sending, seconds(5))
    );
    lock.unlock().unwrap();
    assert_eq!(studio.state(&id), JobState::Unsure);
}

#[test]
fn there_is_nothing_to_follow_without_a_record() {
    let studio = Studio::new();
    assert_eq!(studio.fails(&JobId::parse(ID).unwrap()), ErrorKind::Gone);
    assert_eq!(studio.server.count(), 0);
}
