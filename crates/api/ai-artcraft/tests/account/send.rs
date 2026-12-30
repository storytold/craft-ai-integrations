//! The one request that costs credits, and everything that has to stop it.
mod windows;

use super::*;
use crate::fake::{START, busy, cut_off, status};
use craft_ai_artcraft::account::generate::Failure;
use craft_ai_artcraft::account::{Clock, ErrorKind};
use std::fs::File;
use std::time::{Duration, UNIX_EPOCH};

/// What [`Submitted`] says, without the job.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Outcome {
    Started,
    NotEnoughCredits,
    SignInEnded,
    Refused,
    Unsure,
}

fn outcome(submitted: &Submitted) -> Outcome {
    match submitted {
        Submitted::Started(_) => Outcome::Started,
        Submitted::NotEnoughCredits => Outcome::NotEnoughCredits,
        Submitted::SignInEnded => Outcome::SignInEnded,
        Submitted::Refused(job) => {
            assert_eq!(job.state, JobState::Failed(Failure::Refused));
            Outcome::Refused
        }
        Submitted::Unsure(job) => {
            assert_eq!(job.state, JobState::Unsure);
            Outcome::Unsure
        }
        other => panic!("{other:?}"),
    }
}

fn with_message(code: u16, message: &str) -> Reply {
    Reply::Json(
        code,
        json!({ "success": false, "error_code": code, "message": message }).to_string(),
    )
}

fn bare(code: u16) -> Reply {
    Reply::Json(code, "<html>no</html>".to_owned())
}

#[test]
fn every_answer_has_one_meaning_and_no_request_goes_out_twice() {
    type Case = (&'static str, fn() -> Reply, Outcome);
    let cases: [Case; 25] = [
        (
            "started",
            || json(r#"{"success":true,"inference_job_token":"needle_job"}"#),
            Outcome::Started,
        ),
        ("400", || with_message(400, "no"), Outcome::Refused),
        (
            "a repeated identifier",
            || with_message(400, "repeated idempotency token"),
            Outcome::Unsure,
        ),
        ("401", || status(401), Outcome::SignInEnded),
        ("402", || status(402), Outcome::NotEnoughCredits),
        ("400 of a proxy", || bare(400), Outcome::Unsure),
        ("401 of a proxy", || bare(401), Outcome::Unsure),
        ("402 of a proxy", || bare(402), Outcome::Unsure),
        (
            "402 with another body",
            || Reply::Json(402, "{}".to_owned()),
            Outcome::Unsure,
        ),
        ("403", || status(403), Outcome::Unsure),
        ("404", || status(404), Outcome::Unsure),
        ("429", || busy("1"), Outcome::Unsure),
        ("500", || status(500), Outcome::Unsure),
        ("502", || bare(502), Outcome::Unsure),
        ("504", || bare(504), Outcome::Unsure),
        (
            "a redirect",
            || {
                Reply::JsonWith(
                    307,
                    vec![("Location", "/elsewhere".to_owned())],
                    String::new(),
                )
            },
            Outcome::Unsure,
        ),
        ("a cut-off answer", cut_off, Outcome::Unsure),
        ("a page", || json("<html>hello</html>"), Outcome::Unsure),
        ("no token", || json(r#"{"success":true}"#), Outcome::Unsure),
        (
            "an empty token",
            || json(r#"{"success":true,"inference_job_token":""}"#),
            Outcome::Unsure,
        ),
        (
            "a token that is a path",
            || json(r#"{"success":true,"inference_job_token":"a/../b"}"#),
            Outcome::Unsure,
        ),
        (
            "success that is false",
            || json(r#"{"success":false,"inference_job_token":"needle_job"}"#),
            Outcome::Unsure,
        ),
        (
            "another success",
            || {
                Reply::Json(
                    202,
                    r#"{"success":true,"inference_job_token":"needle_job"}"#.to_owned(),
                )
            },
            Outcome::Unsure,
        ),
        (
            "a closed connection",
            || Reply::Raw(Vec::new()),
            Outcome::Unsure,
        ),
        ("no end", || Reply::Held("{".to_owned()), Outcome::Unsure),
    ];
    for (name, answer, expected) in cases {
        let studio = Studio::with(|config| {
            if name == "no end" {
                config.generate_timeout = Duration::from_millis(200);
            }
        });
        studio.always(GENERATE, answer);
        let submitted = studio.press().unwrap();
        assert_eq!(outcome(&submitted), expected, "{name}");
        assert_eq!(studio.paid(), 1, "{name}");
        assert_eq!(studio.asked("/elsewhere"), 0, "{name}");
        let left = studio.records.jobs().unwrap().jobs.len();
        assert_eq!(
            left,
            usize::from(!matches!(
                expected,
                Outcome::NotEnoughCredits | Outcome::SignInEnded
            )),
            "{name}: records"
        );
        if expected == Outcome::Unsure {
            let id = studio.records.jobs().unwrap().jobs[0].id.clone();
            assert_eq!(
                studio.press().unwrap_err(),
                NotSent::Unanswered(id.clone()),
                "{name}"
            );
            let after = studio.generator.advance(&id, &CancelToken::new()).unwrap();
            assert_eq!(
                (after.job.state, after.next),
                (JobState::Unsure, None),
                "{name}"
            );
            assert_eq!(studio.paid(), 1, "{name}: still one");
        }
    }
}

#[test]
fn the_record_is_on_the_disk_when_the_request_arrives() {
    let studio = Studio::new();
    let dir = studio.dir();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&seen);
    studio.answer(move |request| {
        if request.path == GENERATE {
            let id = request.body_json()["idempotency_token"]
                .as_str()
                .unwrap()
                .to_owned();
            let record: Value = std::fs::read(dir.join(format!("{id}.json")))
                .ok()
                .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .unwrap_or_default();
            log.lock().unwrap().push((
                record["stage"].clone(),
                record["description"].clone(),
                record["price"].clone(),
            ));
        }
        None
    });
    studio.started();
    assert_eq!(
        *seen.lock().unwrap(),
        [(json!("sending"), json!("A red fox"), json!(5))]
    );
}

#[test]
fn the_paid_request_has_the_settings_of_the_price_and_nothing_else() {
    let studio = Studio::new();
    let wide = Settings {
        shape: Shape::SixteenByNine,
        size: Size::TwoK,
        ..settings()
    };
    let quote = studio.generator.quote(&wide, &CancelToken::new()).unwrap();
    assert_eq!((quote.credits(), quote.settings()), (5, &wide));
    let approval = quote
        .approve("A red fox", Some(ConsentTerm::ThisTime), Actor::Person)
        .unwrap();
    assert!(matches!(
        studio.submit(approval).unwrap(),
        Submitted::Started(_)
    ));

    let common = json!({ "model": "nano_banana_3", "aspect_ratio": "wide_sixteen_by_nine", "resolution": "two_k", "image_batch_count": 1 });
    for price in studio.requests_to(COST) {
        assert_eq!(price.body_json(), common);
        assert_eq!(price.header("session"), None);
    }
    let paid = studio.requests_to(GENERATE).remove(0);
    let mut body = paid.body_json();
    let id = body
        .as_object_mut()
        .unwrap()
        .remove("idempotency_token")
        .unwrap();
    assert_eq!(
        body.as_object_mut().unwrap().remove("prompt"),
        Some(json!("A red fox"))
    );
    assert_eq!(body, common);
    assert!(
        id.as_str()
            .is_some_and(|id| id.len() == 32 && id.bytes().all(|b| b.is_ascii_alphanumeric()))
    );
    assert_eq!(paid.header("session"), Some(SESSION));
}

#[test]
fn each_press_has_its_own_identifier() {
    let studio = Studio::new();
    for _ in 0..2 {
        let job = studio.started();
        studio.records.stop_waiting(&job.id).unwrap();
    }
    let ids: Vec<Value> = studio
        .requests_to(GENERATE)
        .iter()
        .map(|request| request.body_json()["idempotency_token"].clone())
        .collect();
    assert_eq!(ids.len(), 2);
    assert_ne!(ids[0], ids[1]);
}

#[test]
fn only_a_person_with_a_description_and_an_agreement_can_approve() {
    let studio = Studio::new();
    let quote = studio.quote();
    let once = Some(ConsentTerm::ThisTime);
    let refused = |text: &str, term, actor| quote.approve(text, term, actor).unwrap_err();
    let automation = refused("A red fox", once, Actor::Automation);
    assert_eq!(automation, NotSent::Automation);
    assert_eq!(
        automation.to_string(),
        "Only the person using the app can spend ArtCraft credits."
    );
    assert_eq!(
        refused("", once, Actor::Person),
        NotSent::BadDescription { over_by: None }
    );
    assert_eq!(
        refused(" \n", once, Actor::Person),
        NotSent::BadDescription { over_by: None }
    );
    assert_eq!(
        refused(&"\u{e9}".repeat(10_002), once, Actor::Person),
        NotSent::BadDescription { over_by: Some(2) }
    );
    for term in [
        None,
        Some(ConsentTerm::OneHour),
        Some(ConsentTerm::UntilRevoked),
    ] {
        assert_eq!(
            refused("A red fox", term, Actor::Person),
            NotSent::NoPermission
        );
    }
    quote
        .approve(&"\u{e9}".repeat(10_000), once, Actor::Person)
        .unwrap();
    assert_eq!(studio.paid(), 0);
}

#[test]
fn the_model_can_have_its_own_limit_for_a_description() {
    let studio = Studio::new();
    let mut short = model("nano_banana_3");
    short["text_prompt_max_length"] = json!(3);
    studio.always(MODELS, move || model_list(std::slice::from_ref(&short)));
    let over = studio
        .quote()
        .approve("a fox", Some(ConsentTerm::ThisTime), Actor::Person)
        .unwrap_err();
    assert_eq!(over, NotSent::BadDescription { over_by: Some(2) });
}

#[test]
fn a_shorter_model_limit_voids_the_approval() {
    let studio = Studio::new();
    let approval = studio
        .quote()
        .approve("a fox", Some(ConsentTerm::ThisTime), Actor::Person)
        .unwrap();
    studio.always(MODELS, || {
        let mut short = model("nano_banana_3");
        short["text_prompt_max_length"] = json!(3);
        model_list(&[short])
    });
    studio.generator.models(&CancelToken::new()).unwrap();

    assert_eq!(
        studio.submit(approval).unwrap_err(),
        NotSent::BadDescription { over_by: Some(2) }
    );
    let listed = studio.records.jobs().unwrap();
    assert_eq!(
        (studio.paid(), listed.jobs.len(), listed.unreadable),
        (0, 0, 0)
    );
}

/// Presses with the usual answers, then lets `answer` give others before the request.
fn refused_after(answer: impl Fn(&Recorded) -> Option<Reply> + Send + Sync + 'static) -> NotSent {
    let studio = Studio::new();
    let approval = studio.approval();
    studio.answer(answer);
    let refused = studio.submit(approval).unwrap_err();
    assert_eq!(studio.paid(), 0, "{refused:?}");
    assert!(
        studio.records.jobs().unwrap().jobs.is_empty(),
        "no record is left"
    );
    refused
}

fn only(
    path: &'static str,
    answer: fn() -> Reply,
) -> impl Fn(&Recorded) -> Option<Reply> + Send + Sync {
    move |request| (request.path == path).then(answer)
}

#[test]
fn a_changed_price_voids_the_approval() {
    assert_eq!(
        refused_after(only(COST, || price(7))),
        NotSent::PriceChanged { was: 5, now: 7 }
    );
    assert_eq!(
        refused_after(only(COST, || price(3))),
        NotSent::PriceChanged { was: 5, now: 3 }
    );
}

#[test]
fn another_account_voids_the_approval() {
    let other = || {
        json(
            r#"{"success":true,"logged_in":true,"user":{"user_token":"user_2","username":"mira"}}"#,
        )
    };
    assert_eq!(refused_after(only(CHECK, other)), NotSent::OtherAccount);

    // The price was asked for with the records of one account, and the generator has those of another.
    let studio = Studio::new();
    let noor = Account::new("user_2", "noor");
    let theirs = studio
        .account
        .generator(Arc::new(Website), &studio.records_of(&noor));
    let refused = theirs
        .submit(studio.approval(), &CancelToken::new())
        .unwrap_err();
    assert_eq!((refused, studio.paid()), (NotSent::OtherAccount, 0));
}

#[test]
fn a_changed_setting_needs_another_price_and_another_press() {
    let studio = Studio::new();
    studio.answer(|request| {
        let large = request.path == COST && request.body_json()["resolution"] == "two_k";
        large.then(|| price(9))
    });
    let approval = studio.approval();
    // The person chooses a larger picture after the press. The approval stays that of the small one.
    let large = Settings {
        size: Size::TwoK,
        ..settings()
    };
    assert_eq!(
        studio
            .generator
            .quote(&large, &CancelToken::new())
            .unwrap()
            .credits(),
        9
    );
    assert!(
        matches!(studio.submit(approval).unwrap(), Submitted::Started(job) if job.price == 5 && job.settings == settings())
    );
    assert_eq!(
        studio.requests_to(GENERATE)[0].body_json()["resolution"],
        "one_k"
    );
}

#[test]
fn an_approval_checks_the_current_catalog_before_asking_for_the_price() {
    for change in [
        json!({"model": "nano_banana_2p1"}),
        json!({"aspect_ratio_options": ["wide_sixteen_by_nine"]}),
        json!({"resolution_options": ["two_k"]}),
        json!({"text_prompt_max_length": 1}),
    ] {
        let studio = Studio::new();
        let approval = studio.approval();
        let mut entry = model("nano_banana_3");
        entry
            .as_object_mut()
            .unwrap()
            .extend(change.as_object().unwrap().clone());
        studio.always(MODELS, move || model_list(std::slice::from_ref(&entry)));
        let refused = studio.submit(approval).unwrap_err();
        if change.get("text_prompt_max_length").is_some() {
            assert_eq!(refused, NotSent::BadDescription { over_by: Some(8) });
        } else {
            assert!(
                matches!(&refused, NotSent::PriceUnknown(error) if error.kind == ErrorKind::InvalidRequest),
                "{refused:?}"
            );
        }
        assert_eq!(
            (studio.asked(MODELS), studio.asked(COST), studio.paid()),
            (2, 1, 0)
        );
    }
}

#[test]
fn nothing_is_sent_without_a_price_a_balance_a_session_and_a_connection() {
    let unknown = refused_after(only(COST, || {
        json(r#"{"success":true,"is_free":true,"is_unlimited":true}"#)
    }));
    assert!(matches!(unknown, NotSent::PriceUnknown(_)), "{unknown:?}");
    let unknown = refused_after(only(COST, || status(500)));
    assert!(matches!(unknown, NotSent::PriceUnknown(_)), "{unknown:?}");
    let unknown = refused_after(only(CREDITS, || status(500)));
    assert!(matches!(unknown, NotSent::BalanceUnknown(_)), "{unknown:?}");
    let low = || {
        json(
            r#"{"success":true,"free_credits":0,"monthly_credits":4,"banked_credits":0,"sum_total_credits":4}"#,
        )
    };
    assert_eq!(
        refused_after(only(CREDITS, low)),
        NotSent::NotEnough {
            price: 5,
            balance: 4
        }
    );
    assert_eq!(
        refused_after(only(CHECK, || json(
            r#"{"success":true,"logged_in":false}"#
        ))),
        NotSent::SignedOut
    );
    assert_eq!(
        refused_after(only(CHECK, || status(401))),
        NotSent::SignedOut
    );
    assert_eq!(
        refused_after(only(CREDITS, || status(401))),
        NotSent::SignedOut
    );
    for path in [CHECK, MODELS, COST, CREDITS] {
        let lost = refused_after(only(path, || Reply::Raw(Vec::new())));
        assert!(matches!(lost, NotSent::Unreachable(_)), "{path}: {lost:?}");
    }
    let broken = refused_after(only(CHECK, || status(500)));
    assert!(matches!(broken, NotSent::Unreachable(_)), "{broken:?}");
}

#[test]
fn a_free_picture_needs_no_credits() {
    let studio = Studio::new();
    studio.answer(|request| match request.path.as_str() {
        COST => Some(price(0)),
        CREDITS => Some(json(r#"{"success":true,"free_credits":0,"monthly_credits":0,"banked_credits":0,"sum_total_credits":0}"#)),
        _ => None,
    });
    assert_eq!(studio.started().price, 0);
}

#[test]
fn a_dead_address_leaves_no_record() {
    let closed = Server::closed();
    let studio = Studio::with(|config| config.base = closed.url.clone());
    let kind = studio
        .generator
        .quote(&settings(), &CancelToken::new())
        .unwrap_err()
        .kind;
    assert_eq!(kind, ErrorKind::Network);
    // The connection is there for the price and gone for the press.
    let online = Studio::new();
    let approval = online.approval();
    let mut config = AccountConfig::new(closed.url.as_str());
    config.clock = online.clock.clone();
    let offline = ArtCraftAccount::new(config)
        .unwrap()
        .generator(Arc::new(Website), &online.records);
    let refused = offline.submit(approval, &CancelToken::new()).unwrap_err();
    assert!(
        matches!(&refused, NotSent::Unreachable(error) if error.kind == ErrorKind::Network),
        "{refused:?}"
    );
    assert!(online.records.jobs().unwrap().jobs.is_empty());
}

#[test]
fn a_connection_that_is_gone_for_the_request_itself_leaves_no_question() {
    let studio = Studio::new();
    let approval = studio.approval();
    let close = studio.server.closer();
    studio.answer(move |request| {
        if request.path == CREDITS {
            close();
        }
        None
    });
    let refused = studio.submit(approval).unwrap_err();
    assert!(
        matches!(&refused, NotSent::Unreachable(error) if error.kind == ErrorKind::Network),
        "{refused:?}"
    );
    assert_eq!(
        studio.asked(CREDITS),
        1,
        "the questions before it were answered"
    );
    assert!(studio.records.jobs().unwrap().jobs.is_empty());
}

#[test]
fn an_approval_lasts_a_minute_by_both_clocks() {
    let studio = Studio::new();
    let approval = studio.approval();
    studio.clock.pause(Duration::from_secs(60), None);
    assert!(matches!(
        studio.submit(approval).unwrap(),
        Submitted::Started(_)
    ));

    let old: [fn(&Studio); 3] = [
        |studio| studio.clock.pause(Duration::from_secs(61), None),
        // The computer slept for a day, and its other clock stood still.
        |studio| studio.clock.move_date(24 * 60 * 60),
        |studio| studio.clock.move_date(-1),
    ];
    for wait in old {
        let studio = Studio::new();
        let approval = studio.approval();
        wait(&studio);
        let before = studio.server.count();
        assert_eq!(
            studio.submit(approval).unwrap_err(),
            NotSent::ApprovalTooOld
        );
        assert_eq!(studio.server.count(), before, "nothing at all is asked");
    }

    // The minute ends while ArtCraft is asked.
    for path in [CHECK, MODELS, COST, CREDITS] {
        let studio = Studio::new();
        let approval = studio.approval();
        let clock = studio.clock.clone();
        studio.answer(move |request| {
            if request.path == path {
                clock.pause(Duration::from_secs(61), None);
            }
            None
        });
        assert_eq!(
            studio.submit(approval).unwrap_err(),
            NotSent::ApprovalTooOld,
            "{path}"
        );
        assert_eq!(
            (studio.paid(), studio.records.jobs().unwrap().jobs.len()),
            (0, 0),
            "{path}"
        );
    }
}

#[test]
fn the_longest_description_fits_into_the_record() {
    let studio = Studio::new();
    studio.answer(|request| match request.path.as_str() {
        MODELS => {
            let mut long = model("nano_banana_3");
            long["text_prompt_max_length"] = json!(300_000);
            Some(model_list(&[long]))
        }
        GENERATE => Some(Reply::Raw(Vec::new())),
        _ => None,
    });
    assert_eq!(
        studio.generator.models(&CancelToken::new()).unwrap()[0].description_limit,
        Some(30_000)
    );
    let quote = studio.quote();
    let over = quote
        .approve(
            &"a".repeat(30_002),
            Some(ConsentTerm::ThisTime),
            Actor::Person,
        )
        .unwrap_err();
    assert_eq!(over, NotSent::BadDescription { over_by: Some(2) });
    // No character takes more room in the file than this one.
    let approval = quote
        .approve(
            &"\u{1}".repeat(30_000),
            Some(ConsentTerm::ThisTime),
            Actor::Person,
        )
        .unwrap();
    let Submitted::Unsure(job) = studio.submit(approval).unwrap() else {
        panic!("unsure")
    };
    assert_eq!(studio.records.jobs().unwrap().unreadable, 0);
    assert_eq!(studio.press().unwrap_err(), NotSent::Unanswered(job.id));
    assert_eq!(studio.paid(), 1);
}
