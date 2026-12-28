//! The list of pictures, and the question about one whose answer was lost.
use super::{Confirm, PictureAction, PicturePanelState, PictureView};
use crate::account_text as words;
use craft_ai_artcraft::account::generate::{Job, JobState, Privacy};
use egui::{Button, ProgressBar, Response, Ui, UiBuilder, accesskit::Live};

/// Draws the pictures, newest first. Without a sign-in only what needs none can be pressed.
pub(super) fn jobs(
    ui: &mut Ui,
    view: &PictureView<'_>,
    state: &mut PicturePanelState,
) -> Option<PictureAction> {
    let is_open = |job: &Job| {
        matches!(
            (&job.state, state.confirm.as_ref()),
            (JobState::Unsure, Some((id, Confirm::NewTry)))
                | (JobState::Making { .. }, Some((id, Confirm::StopWaiting)))
                if *id == job.id
        )
    };
    if !view.jobs.iter().any(is_open) {
        // What was asked about has changed, so an answer would be about something else.
        state.confirm = None;
    }
    if view.jobs.is_empty() && view.unreadable == 0 {
        return None;
    }
    ui.separator();
    ui.strong(words::RECENT);
    let mut action = None;
    for job in view.jobs {
        let row_id = ui.make_persistent_id(("account picture", job.id.as_str()));
        let drawn = ui.scope_builder(UiBuilder::new().scope_id(row_id), |ui| {
            row(ui, view, job, state)
        });
        action = action.or(drawn.inner);
    }
    if view.unreadable > 0 {
        ui.label(words::unreadable_text(view.unreadable));
    }
    action
}

fn row(
    ui: &mut Ui,
    view: &PictureView<'_>,
    job: &Job,
    state: &mut PicturePanelState,
) -> Option<PictureAction> {
    ui.separator();
    ui.label(&job.description);
    if job.state == JobState::Unsure {
        return question(ui, view, job, state);
    }
    let text = ui.weak(words::state_text(job));
    if let JobState::Making {
        percent: Some(percent),
    } = job.state
    {
        ui.add(ProgressBar::new(f32::from(percent.min(100)) / 100.0).animate(false));
    } else {
        status(text);
    }
    let made = matches!(
        job.state,
        JobState::Finished { .. } | JobState::Ready { .. } | JobState::FileMissing { .. }
    );
    let exposed = made && job.private == Privacy::Failed;
    if exposed {
        ui.label(words::NOT_PRIVATE);
    } else if matches!(job.state, JobState::Ready { .. }) && job.private == Privacy::NotYet {
        status(ui.label(words::PRIVACY_PENDING));
    }
    if confirms(state, job, Confirm::StopWaiting) {
        ui.label(words::STOP_WHY);
        return confirm(ui, state, words::STOP_WAITING, words::KEEP_WAITING)
            .then(|| PictureAction::StopWaiting(job.id.clone()));
    }
    let buttons = ui.horizontal_wrapped(|ui| buttons(ui, view, job, state, exposed));
    buttons.inner
}

/// A screen reader reads this text out when it changes, without moving the focus.
fn status(response: Response) {
    response
        .ctx
        .accesskit_node_builder(response.id, |node| node.set_live(Live::Polite));
}

/// What can be done with a picture as it is now.
fn buttons(
    ui: &mut Ui,
    view: &PictureView<'_>,
    job: &Job,
    state: &mut PicturePanelState,
    exposed: bool,
) -> Option<PictureAction> {
    let id = || job.id.clone();
    let mut action = None;
    match &job.state {
        JobState::Making { .. } if job.waiting => {
            if ui.button(words::STOP_WAITING).clicked() {
                state.confirm = Some((id(), Confirm::StopWaiting));
            }
        }
        JobState::Ready { .. } => {
            let place = ui.add_enabled(view.document_open, Button::new(words::PLACE));
            if place.on_disabled_hover_text(words::OPEN_DOCUMENT).clicked() {
                action = Some(PictureAction::Place(id()));
            }
            if ui.button(words::SHOW_IN_FOLDER).clicked() {
                action = Some(PictureAction::ShowInFolder(id()));
            }
        }
        JobState::Finished { why: Some(_) } | JobState::FileMissing { .. } => {
            let again = Button::new(words::TRY_DOWNLOAD);
            if ui.add_enabled(view.signed_in, again).clicked() {
                action = Some(PictureAction::DownloadAgain(id()));
            }
        }
        _ => {}
    }
    if exposed {
        let private = Button::new(words::MAKE_PRIVATE);
        if ui.add_enabled(view.signed_in, private).clicked() {
            action = Some(PictureAction::MakePrivate(id()));
        }
    }
    let can_go = match job.state {
        JobState::Failed(_) => true,
        JobState::Finished { .. } | JobState::Ready { .. } | JobState::FileMissing { .. } => {
            job.private != Privacy::NotYet
        }
        _ => false,
    };
    if can_go && ui.button(words::REMOVE).clicked() {
        action = Some(PictureAction::Remove(id()));
    }
    action
}

/// Only the person can say whether ArtCraft started this picture.
fn question(
    ui: &mut Ui,
    view: &PictureView<'_>,
    job: &Job,
    state: &mut PicturePanelState,
) -> Option<PictureAction> {
    let mut action = None;
    status(ui.strong(words::QUESTION));
    ui.label(words::QUESTION_WHY);
    let found = view.found.filter(|(id, _)| **id == job.id);
    if let Some((_, candidates)) = found {
        if let Some(now) = candidates.balance_now {
            let was = words::credits_text(candidates.balance_was);
            ui.label(format!(
                "Your balance was {was}. It is now {}.",
                words::credits_text(now)
            ));
        }
        ui.label(if candidates.found.is_empty() {
            words::QUESTION_NONE
        } else {
            words::QUESTION_FOUND
        });
        for candidate in &candidates.found {
            let id = ui.make_persistent_id(("candidate", candidate.key()));
            ui.scope_builder(UiBuilder::new().scope_id(id), |ui| {
                ui.horizontal_wrapped(|ui| {
                    let text = words::candidate_text(candidate);
                    ui.label(&text);
                    let button = ui.button(words::THIS_IS_MINE);
                    button.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::Role::Button,
                            button.enabled(),
                            format!("{}: {text}", words::THIS_IS_MINE),
                        )
                    });
                    if button.clicked() {
                        action = Some(PictureAction::Adopt(job.id.clone(), candidate.clone()));
                    }
                });
            });
        }
    }
    if confirms(state, job, Confirm::NewTry) {
        ui.label(words::NEW_TRY_WHY);
        let agreed = confirm(ui, state, words::ALLOW_NEW_TRY, words::CANCEL);
        return action.or(agreed.then(|| PictureAction::AllowNewTry(job.id.clone())));
    }
    ui.horizontal_wrapped(|ui| {
        let check = Button::new(words::CHECK_ACCOUNT);
        if ui.add_enabled(view.signed_in, check).clicked() {
            action = Some(PictureAction::FindCandidates(job.id.clone()));
        }
        if ui.button(words::NONE_OF_THESE).clicked() {
            state.confirm = Some((job.id.clone(), Confirm::NewTry));
        }
    });
    action
}

fn confirms(state: &PicturePanelState, job: &Job, what: Confirm) -> bool {
    state.confirm.as_ref() == Some(&(job.id.clone(), what))
}

/// The two answers. Returns whether the person agreed.
fn confirm(ui: &mut Ui, state: &mut PicturePanelState, yes: &str, no: &str) -> bool {
    let (agreed, closed) = ui
        .horizontal_wrapped(|ui| {
            let keep = ui.button(no).clicked();
            let agree = ui.button(yes).clicked();
            (agree, keep || agree)
        })
        .inner;
    if closed {
        state.confirm = None;
    }
    agreed
}
