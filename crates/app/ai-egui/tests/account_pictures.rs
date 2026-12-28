//! The panel for pictures with ArtCraft credits: what a press reports, and which presses report nothing.
//! No test reaches a network or a record.
use craft_ai_artcraft::account::generate::{
    Actor, Candidates, Failure, Job, JobId, JobState, Model, Privacy, SaveProblem, Settings, Shape,
    Size, sample,
};
use craft_ai_egui::{
    ModelsView, PictureAction, PictureDraft, PicturePanelState, PictureView, PriceView,
    account_pictures, account_text as words,
};
use egui_kittest::{Harness, kittest::NodeT as _, kittest::Queryable as _};
use std::path::PathBuf;

struct App {
    actor: Actor,
    signed_in: bool,
    models: Vec<Model>,
    models_failed: bool,
    /// The settings and the credits of the last price.
    price: Option<(Settings, u64)>,
    balance: Option<u64>,
    sending: bool,
    jobs: Vec<Job>,
    found: Option<(JobId, Candidates)>,
    draft: PictureDraft,
    panel: PicturePanelState,
    reported: Vec<PictureAction>,
}

/// Signed in, with a description, the first model and its price of 12 credits.
fn ready() -> App {
    let models = vec![
        sample::model("first", "First Model"),
        sample::model("second", "Second Model"),
    ];
    let settings = Settings {
        model: models[0].id.clone(),
        shape: Shape::Square,
        size: Size::OneK,
    };
    App {
        actor: Actor::Person,
        signed_in: true,
        models,
        models_failed: false,
        price: Some((settings.clone(), 12)),
        balance: Some(100),
        sending: false,
        jobs: Vec::new(),
        found: None,
        draft: PictureDraft {
            description: "A red kite".to_owned(),
            settings: Some(settings),
        },
        panel: PicturePanelState::default(),
        reported: Vec::new(),
    }
}

fn with_job(change: impl FnOnce(&mut Job)) -> App {
    let mut job = sample::job(1);
    change(&mut job);
    let jobs = vec![job];
    App { jobs, ..ready() }
}

fn show(app: App) -> Harness<'static, App> {
    let mut harness = Harness::builder()
        .with_size(egui::vec2(420.0, 900.0))
        .with_step_dt(0.1)
        .build_ui_state(
            |ui, app: &mut App| {
                let mut view = PictureView::new(app.actor);
                view.signed_in = app.signed_in;
                view.models = if app.models_failed {
                    ModelsView::Failed
                } else {
                    ModelsView::Ready(&app.models)
                };
                view.price = match &app.price {
                    Some((settings, credits)) => PriceView::Known {
                        settings,
                        credits: *credits,
                    },
                    None => PriceView::Unavailable,
                };
                view.balance = app.balance;
                view.sending = app.sending;
                view.jobs = &app.jobs;
                view.found = app.found.as_ref().map(|(id, found)| (id, found));
                view.document_open = true;
                let action = account_pictures(ui, &view, &mut app.draft, &mut app.panel);
                app.reported.extend(action);
            },
            app,
        );
    wait(&mut harness);
    harness
}

/// Longer than the price has to be shown.
fn wait(harness: &mut Harness<'static, App>) {
    for _ in 0..10 {
        harness.step();
    }
}

fn press(harness: &mut Harness<'static, App>, label: &str) -> Vec<PictureAction> {
    harness.get_by_label(label).click();
    harness.step();
    harness.step();
    std::mem::take(&mut harness.state_mut().reported)
}

fn is_disabled(harness: &Harness<'static, App>, label: &str) -> bool {
    harness.get_by_label(label).accesskit_node().is_disabled()
}

const GENERATE: &str = "Generate for 12 credits";

/// A press with the draft of [`ready`].
fn spends(credits: u64) -> PictureAction {
    let draft = ready().draft;
    PictureAction::Generate { draft, credits }
}

#[test]
fn a_press_on_the_shown_price_reports_that_price_once() {
    let mut harness = show(ready());
    harness.get_by_label("This picture costs 12 credits. You will have 88 credits left.");
    let first = press(&mut harness, GENERATE);
    let at_once = press(&mut harness, GENERATE);
    wait(&mut harness);
    let later = press(&mut harness, GENERATE);
    let spends = [spends(12)];
    assert_eq!((&first[..], at_once.len()), (&spends[..], 0));
    assert_eq!(later, spends);
}

#[test]
fn a_press_right_after_the_price_changed_spends_nothing() {
    let mut harness = show(ready());
    harness.state_mut().price.as_mut().unwrap().1 = 40;
    harness.step();
    assert!(is_disabled(&harness, "Generate for 40 credits"));
    assert_eq!(press(&mut harness, "Generate for 40 credits"), []);
    wait(&mut harness);
    let pressed = press(&mut harness, "Generate for 40 credits");
    assert_eq!(pressed, [spends(40)]);
    assert!(!format!("{pressed:?}").contains("kite"), "{pressed:?}");
}

#[test]
fn the_price_of_other_settings_is_not_offered() {
    let mut app = ready();
    app.price.as_mut().unwrap().0.size = Size::TwoK;
    let harness = show(app);
    harness.get_by_label(words::PRICE_CHECKING);
    assert!(is_disabled(&harness, words::GENERATE));
}

#[test]
fn a_late_price_for_other_settings_asks_for_the_draft_price_once_more() {
    let mut app = ready();
    app.price.as_mut().unwrap().0.size = Size::TwoK;
    let mut harness = show(app);
    assert_eq!(harness.state().reported, [PictureAction::AskPrice]);

    harness.state_mut().price.as_mut().unwrap().0.shape = Shape::ThreeByTwo;
    wait(&mut harness);
    assert_eq!(
        harness.state().reported,
        [PictureAction::AskPrice, PictureAction::AskPrice]
    );
}

#[test]
fn an_automated_press_neither_spends_nor_changes_anything() {
    let saved = |job: &mut Job| {
        job.state = JobState::Ready {
            file: PathBuf::from("a.png"),
        };
        job.private = Privacy::Failed;
    };
    for label in [GENERATE, words::PLACE, words::MAKE_PRIVATE, words::REMOVE] {
        let mut app = with_job(saved);
        app.actor = Actor::Automation;
        assert_eq!(press(&mut show(app), label), [], "{label}");
        assert_eq!(press(&mut show(with_job(saved)), label).len(), 1, "{label}");
    }
    let mut app = with_job(saved);
    app.actor = Actor::Automation;
    let shown = press(&mut show(app), words::SHOW_IN_FOLDER);
    assert_eq!(shown, [PictureAction::ShowInFolder(sample::job(1).id)]);
}

#[test]
fn every_reason_against_a_picture_is_shown_and_stops_the_press() {
    let long = "a".repeat(10_001);
    let cases: [(App, &str); 6] = [
        (
            App {
                draft: PictureDraft {
                    description: " ".to_owned(),
                    ..ready().draft
                },
                ..ready()
            },
            words::DESCRIBE_FIRST,
        ),
        (
            App {
                draft: PictureDraft {
                    description: long,
                    ..ready().draft
                },
                ..ready()
            },
            "The description is 1 character too long.",
        ),
        (
            App {
                balance: Some(3),
                ..ready()
            },
            "This picture costs 12 credits and you have 3 credits.",
        ),
        (
            App {
                sending: true,
                ..ready()
            },
            words::ONE_AT_A_TIME,
        ),
        (with_job(|_| {}), words::ONE_AT_A_TIME),
        (
            with_job(|job| job.state = JobState::Unsure),
            words::ANSWER_FIRST,
        ),
    ];
    for (app, why) in cases {
        let harness = show(app);
        harness.get_by_label(why);
        assert!(is_disabled(&harness, GENERATE), "{why}");
    }
    let stopped = show(with_job(|job| job.waiting = false));
    assert!(!is_disabled(&stopped, GENERATE));
}

#[test]
fn an_empty_and_a_kept_draft_ask_for_the_price_once_after_each_sign_in() {
    let kept = ready().draft.settings;
    for settings in [None, kept.clone()] {
        let mut app = ready();
        app.price = None;
        app.draft.settings = settings;
        let mut harness = show(app);
        assert_eq!(harness.state().reported, [PictureAction::AskPrice]);
        assert_eq!(harness.state().draft.settings, kept);

        harness.state_mut().signed_in = false;
        harness.step();
        harness.state_mut().signed_in = true;
        wait(&mut harness);
        assert_eq!(harness.state().reported.len(), 2);
    }
}

#[test]
fn another_model_keeps_what_it_has_and_asks_for_the_price() {
    let mut app = ready();
    app.models[1].shapes = vec![Shape::ThreeByTwo];
    app.models[1].default_shape = Shape::ThreeByTwo;
    app.draft.settings.as_mut().unwrap().size = Size::TwoK;
    let mut harness = show(app);
    harness
        .get_by_role_and_label(egui::accesskit::Role::ComboBox, words::MODEL)
        .click();
    wait(&mut harness);
    harness.state_mut().reported.clear();
    let second = press(&mut harness, "Second Model");
    assert_eq!(second, [PictureAction::AskPrice]);
    let settings = harness.state().draft.settings.clone().unwrap();
    assert_eq!(settings.model.as_str(), "second");
    assert_eq!(
        (settings.shape, settings.size),
        (Shape::ThreeByTwo, Size::TwoK)
    );
}

#[test]
fn a_model_that_is_gone_is_named_and_has_no_price() {
    let mut app = ready();
    app.models.remove(0);
    let harness = show(app);
    harness.get_by_label(words::MODEL_GONE);
    assert!(is_disabled(&harness, words::GENERATE));
}

#[test]
fn stop_waiting_and_a_new_try_need_a_second_press() {
    let id = sample::job(1).id;
    let cases = [
        (
            with_job(|_| {}),
            words::STOP_WAITING,
            words::STOP_WHY,
            words::KEEP_WAITING,
            words::STOP_WAITING,
            PictureAction::StopWaiting(id.clone()),
        ),
        (
            with_job(|job| job.state = JobState::Unsure),
            words::NONE_OF_THESE,
            words::NEW_TRY_WHY,
            words::CANCEL,
            words::ALLOW_NEW_TRY,
            PictureAction::AllowNewTry(id),
        ),
    ];
    for (app, first, why, no, yes, action) in cases {
        let mut harness = show(app);
        assert_eq!(press(&mut harness, first), []);
        harness.get_by_label(why);
        assert_eq!(press(&mut harness, no), []);
        assert!(harness.query_by_label(why).is_none());
        press(&mut harness, first);
        assert_eq!(press(&mut harness, yes), [action]);
        assert!(harness.query_by_label(why).is_none());
    }
}

#[test]
fn a_question_that_was_answered_elsewhere_closes_its_second_step() {
    let mut harness = show(with_job(|_| {}));
    press(&mut harness, words::STOP_WAITING);
    harness.state_mut().jobs[0].state = JobState::Finished { why: None };
    wait(&mut harness);
    harness.state_mut().jobs[0].state = JobState::Making { percent: Some(40) };
    wait(&mut harness);
    assert!(harness.query_by_label(words::STOP_WHY).is_none());
}

#[test]
fn a_found_picture_can_be_named_as_the_one() {
    let mut app = with_job(|job| job.state = JobState::Unsure);
    let id = app.jobs[0].id.clone();
    let found = sample::candidates(&id, &[60, 130]);
    app.found = Some((id.clone(), found.clone()));
    let mut harness = show(app);
    let labels = [
        "This Is Mine: A model, started 1 min 0 s after your press",
        "This Is Mine: A model, started 2 min 10 s after your press",
    ];
    for (label, candidate) in labels.into_iter().zip(found.found) {
        harness.get_by_role_and_label(egui::Role::Button, label);
        assert_eq!(
            press(&mut harness, label),
            [PictureAction::Adopt(id.clone(), candidate)]
        );
    }
}

#[test]
fn each_state_offers_what_can_be_done_with_it() {
    let id = sample::job(1).id;
    let file = PathBuf::from("a.png");
    let cases = [
        (
            JobState::Ready { file: file.clone() },
            words::PLACE,
            PictureAction::Place(id.clone()),
        ),
        (
            JobState::Finished {
                why: Some(SaveProblem::Disk),
            },
            words::TRY_DOWNLOAD,
            PictureAction::DownloadAgain(id.clone()),
        ),
        (
            JobState::FileMissing { file },
            words::TRY_DOWNLOAD,
            PictureAction::DownloadAgain(id.clone()),
        ),
        (
            JobState::Unsure,
            words::CHECK_ACCOUNT,
            PictureAction::FindCandidates(id.clone()),
        ),
        (
            JobState::Failed(Failure::Rules),
            words::REMOVE,
            PictureAction::Remove(id),
        ),
    ];
    for (state, label, action) in cases {
        let mut harness = show(with_job(|job| job.state = state));
        assert_eq!(press(&mut harness, label), [action], "{label}");
    }
}

#[test]
fn signed_out_offers_the_sign_in_and_keeps_the_saved_pictures() {
    let mut app = with_job(|job| {
        job.state = JobState::Finished {
            why: Some(SaveProblem::Download),
        };
    });
    app.signed_in = false;
    let mut harness = show(app);
    harness.get_by_label("Picture 1");
    assert!(is_disabled(&harness, words::TRY_DOWNLOAD));
    assert!(harness.query_by_label(GENERATE).is_none());
    assert_eq!(press(&mut harness, words::SIGN_IN), [PictureAction::SignIn]);
}

#[test]
fn leaving_names_only_the_pictures_with_work_left() {
    let done = with_job(|job| {
        job.state = JobState::Ready {
            file: PathBuf::from("a.png"),
        };
        job.private = Privacy::Private;
    });
    assert_eq!(words::leaving_text(&done.jobs, "An app"), None);
    let mut jobs = done.jobs;
    jobs.push(sample::job(2));
    let text = words::leaving_text(&jobs, "An app").unwrap();
    assert!(text.starts_with("1 picture is not finished"), "{text}");
}

#[test]
fn leaving_keeps_the_open_question_about_an_unsure_picture() {
    let mut unsure = sample::job(1);
    unsure.state = JobState::Unsure;
    let question = "A picture may have been made, and the question is still open.";
    assert_eq!(
        words::leaving_text(std::slice::from_ref(&unsure), "An app").as_deref(),
        Some(question)
    );
    let text = words::leaving_text(&[unsure, sample::job(2)], "An app").unwrap();
    assert!(text.starts_with("1 picture is not finished"));
    assert!(text.ends_with(question));
}

#[test]
fn a_ready_picture_with_privacy_pending_warns_and_keeps_its_file_buttons() {
    let mut harness = show(with_job(|job| {
        job.state = JobState::Ready {
            file: PathBuf::from("a.png"),
        };
        job.private = Privacy::NotYet;
    }));
    let warning = harness.get_by_label(words::PRIVACY_PENDING);
    assert_eq!(
        warning.accesskit_node().live(),
        egui::accesskit::Live::Polite
    );
    let id = sample::job(1).id;
    assert_eq!(
        press(&mut harness, words::PLACE),
        [PictureAction::Place(id.clone())]
    );
    assert_eq!(
        press(&mut harness, words::SHOW_IN_FOLDER),
        [PictureAction::ShowInFolder(id)]
    );
}

#[test]
fn unavailable_shape_or_size_stays_visible_without_a_price() {
    for (remove_shape, choice, replacement) in
        [(true, words::SHAPE, "3:2"), (false, words::SIZE, "2K")]
    {
        let mut harness = show(ready());
        if remove_shape {
            harness.state_mut().models[0].shapes.remove(0);
        } else {
            harness.state_mut().models[0].sizes.remove(0);
        }
        wait(&mut harness);
        assert_eq!(harness.state().draft.settings, ready().draft.settings);
        harness.get_by_label(words::SETTING_GONE);
        let picker = harness.get_by_role_and_label(egui::Role::ComboBox, choice);
        assert_eq!(
            picker.accesskit_node().value().as_deref(),
            Some(if remove_shape { "Square" } else { "1K" })
        );
        assert!(is_disabled(&harness, words::GENERATE));
        assert!(harness.state().reported.is_empty());

        picker.click();
        wait(&mut harness);
        assert_eq!(press(&mut harness, replacement), [PictureAction::AskPrice]);
        assert!(harness.query_by_label(words::SETTING_GONE).is_none());
    }
}

#[test]
fn an_automation_frame_keeps_the_draft_and_confirmation() {
    let mut harness = show(with_job(|_| {}));
    press(&mut harness, words::STOP_WAITING);
    let app = harness.state_mut();
    app.actor = Actor::Automation;
    app.draft.settings = None;
    assert_eq!(press(&mut harness, words::KEEP_WAITING), []);
    assert!(harness.state().draft.settings.is_none());

    harness.state_mut().actor = Actor::Person;
    wait(&mut harness);
    harness.get_by_label(words::STOP_WHY);
    assert_eq!(
        press(&mut harness, words::STOP_WAITING),
        [PictureAction::StopWaiting(sample::job(1).id)]
    );
}

#[test]
fn candidate_buttons_keep_their_ids_after_reordering() {
    let mut app = with_job(|job| job.state = JobState::Unsure);
    let id = app.jobs[0].id.clone();
    let found = sample::candidates(&id, &[60, 130]);
    let label = |at: usize| {
        format!(
            "{}: {}",
            words::THIS_IS_MINE,
            words::candidate_text(&found.found[at])
        )
    };
    app.found = Some((id.clone(), found.clone()));
    let mut harness = show(app);
    let button_id = |harness: &Harness<'static, App>, at| {
        harness.get_by_label(&label(at)).accesskit_node().id()
    };
    let before = [button_id(&harness, 0), button_id(&harness, 1)];
    assert_ne!(before[0], before[1]);
    harness
        .state_mut()
        .found
        .as_mut()
        .unwrap()
        .1
        .found
        .reverse();
    wait(&mut harness);
    assert_eq!(before, [button_id(&harness, 0), button_id(&harness, 1)]);
    assert_eq!(
        press(&mut harness, &label(0)),
        [PictureAction::Adopt(id, found.found[0].clone())]
    );
}

#[test]
fn row_status_is_a_polite_live_region_without_taking_focus() {
    let harness = show(with_job(|_| {}));
    let status = harness.get_by_label("Making your picture...");
    assert_eq!(
        status.accesskit_node().live(),
        egui::accesskit::Live::Polite
    );
    assert!(!status.accesskit_node().is_focused());

    // A percentage is not read out at each step.
    let harness = show(with_job(|job| {
        job.state = JobState::Making { percent: Some(40) };
    }));
    let status = harness.get_by_label("Making your picture... 40%");
    assert_eq!(status.accesskit_node().live(), egui::accesskit::Live::Off);
}

#[test]
fn unavailable_models_or_price_disable_generate_and_offer_a_retry() {
    for (models_failed, expected) in [
        (true, PictureAction::RetryModels),
        (false, PictureAction::AskPrice),
    ] {
        let mut app = ready();
        app.models_failed = models_failed;
        app.price = None;
        let mut harness = show(app);
        harness.state_mut().reported.clear();
        assert!(is_disabled(&harness, words::GENERATE));
        assert_eq!(press(&mut harness, words::TRY_AGAIN), [expected]);
    }
}
