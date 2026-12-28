//! The panel that makes pictures with a signed-in person's ArtCraft credits.
//!
//! The panel draws and reports, and sends nothing. The app calls
//! [`Generator`](craft_ai_artcraft::account::generate::Generator) on a thread of its own.
use crate::account_text as words;
use craft_ai_artcraft::account::generate::{
    Actor, Candidate, Candidates, Job, JobId, JobState, MAX_DESCRIPTION, Model, Settings,
};
use egui::{ComboBox, TextEdit, Ui};
use std::{fmt, time::Duration};

mod jobs;

/// How long the price has to be shown before a press counts, in seconds. The second half of a double
/// press, and a press that was meant for what stood there before, spend nothing.
const SHOWN_FOR: f64 = 0.5;

/// What the person typed and chose. The panel edits it, and the app keeps it.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct PictureDraft {
    /// The editable text that a Generate action copies.
    pub description: String,
    /// `None` until the models are known. The panel then sets those of the first model.
    pub settings: Option<Settings>,
}

/// Leaves out what the person wrote.
impl fmt::Debug for PictureDraft {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PictureDraft")
            .field("settings", &self.settings)
            .finish_non_exhaustive()
    }
}

/// The models a person can choose.
#[derive(Clone, Copy, Debug, Default)]
pub enum ModelsView<'a> {
    /// The app is waiting for the model catalog.
    #[default]
    Loading,
    /// The catalog request failed and the panel offers a retry.
    Failed,
    /// The models the person can choose from.
    Ready(&'a [Model]),
}

/// What a picture costs.
#[derive(Clone, Copy, Debug, Default)]
pub enum PriceView<'a> {
    /// The app is waiting for a price.
    #[default]
    Checking,
    /// The price request failed and the panel offers a retry.
    Unavailable,
    /// The price for these settings. The panel does not show it for other ones.
    Known {
        /// The exact settings covered by the quoted price.
        settings: &'a Settings,
        /// The quoted cost of one picture.
        credits: u64,
    },
}

/// What the panel shows beside the draft.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct PictureView<'a> {
    /// Who made the input of this frame. With [`Actor::Automation`] the panel reports only what
    /// spends and changes nothing: [`PictureAction::is_harmless`].
    pub actor: Actor,
    /// Whether the panel can show account controls.
    pub signed_in: bool,
    /// The latest catalog request state.
    pub models: ModelsView<'a>,
    /// The latest quote request state.
    pub price: PriceView<'a>,
    /// The credits of the account, when they are known.
    pub balance: Option<u64>,
    /// The app is sending a request now.
    pub sending: bool,
    /// Newest first, as [`Records::jobs`](craft_ai_artcraft::account::generate::Records::jobs) gives
    /// them.
    pub jobs: &'a [Job],
    /// How many records could not be read.
    pub unreadable: usize,
    /// What a search in the account found for the picture of an open question.
    pub found: Option<(&'a JobId, &'a Candidates)>,
    /// A picture can be placed.
    pub document_open: bool,
    /// Why the last press or call did not work, in words for the person.
    pub problem: Option<&'a str>,
}

impl PictureView<'_> {
    /// Nobody is signed in and nothing is known yet.
    pub fn new(actor: Actor) -> Self {
        Self {
            actor,
            signed_in: false,
            models: ModelsView::Loading,
            price: PriceView::Checking,
            balance: None,
            sending: false,
            jobs: &[],
            unreadable: 0,
            found: None,
            document_open: false,
            problem: None,
        }
    }
}

/// What the panel keeps between two frames.
#[derive(Clone, Debug, Default)]
pub struct PicturePanelState {
    /// The price that is shown, and since when.
    shown: Option<(Settings, u64, f64)>,
    /// The last settings asked for or priced, along with the settings of the price known at that time.
    asked: Option<(Settings, Option<Settings>)>,
    /// The person pressed a button that needs a second one.
    confirm: Option<(JobId, Confirm)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Confirm {
    StopWaiting,
    NewTry,
}

/// What the person asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum PictureAction {
    /// Open the app's sign-in flow.
    SignIn,
    /// Request the catalog again.
    RetryModels,
    /// Ask for the price of the draft's settings. They are new, or the person wants to try again.
    AskPrice,
    /// The person pressed the button with this price. Show the consent prompt when no agreement is in
    /// force, then approve the quote with these settings and this price and submit it. The draft of the
    /// panel can change while the prompt is open, so use this copy.
    Generate {
        /// The text and settings shown at the press.
        draft: PictureDraft,
        /// The price shown on the button that was pressed.
        credits: u64,
    },
    /// Place the saved file in the open document.
    Place(JobId),
    /// Reveal the saved file in its folder.
    ShowInFolder(JobId),
    /// Download and save the finished picture again.
    DownloadAgain(JobId),
    /// Ask ArtCraft to make the finished picture private.
    MakePrivate(JobId),
    /// Let another picture start while this one finishes.
    StopWaiting(JobId),
    /// Hide the row while keeping the picture file.
    Remove(JobId),
    /// Look in the account for the picture of an open question.
    FindCandidates(JobId),
    /// The person said that this job is the picture.
    Adopt(JobId, Candidate),
    /// The person goes on without the picture of an open question.
    AllowNewTry(JobId),
}

impl PictureAction {
    /// Whether an automated press may ask for it: it spends nothing and changes no picture, record or
    /// document.
    pub fn is_harmless(&self) -> bool {
        matches!(
            self,
            Self::AskPrice | Self::RetryModels | Self::ShowInFolder(_)
        )
    }
}

/// Draws the panel. Returns what the person asked for on the frame of the press.
pub fn account_pictures(
    ui: &mut Ui,
    view: &PictureView<'_>,
    draft: &mut PictureDraft,
    state: &mut PicturePanelState,
) -> Option<PictureAction> {
    if view.actor == Actor::Automation {
        let mut preview = draft.clone();
        let mut preview_state = state.clone();
        let action = draw(ui, view, &mut preview, &mut preview_state);
        if preview.settings == draft.settings {
            state.asked = preview_state.asked;
        }
        state.shown = preview_state.shown;
        return action.filter(|action| {
            action.is_harmless()
                && (*action != PictureAction::AskPrice || preview.settings == draft.settings)
        });
    }
    draw(ui, view, draft, state)
}

fn draw(
    ui: &mut Ui,
    view: &PictureView<'_>,
    draft: &mut PictureDraft,
    state: &mut PicturePanelState,
) -> Option<PictureAction> {
    let mut action = None;
    if view.signed_in {
        ui.strong(words::TITLE);
        action = form(ui, view, draft, state);
        let pressed = footer(ui, view, draft, state);
        action = action.or(pressed);
    } else {
        (state.shown, state.asked) = (None, None);
        ui.label(words::INVITE);
        if ui.button(words::SIGN_IN).clicked() {
            action = Some(PictureAction::SignIn);
        }
    }
    let listed = jobs::jobs(ui, view, state);
    action.or(listed)
}

fn form(
    ui: &mut Ui,
    view: &PictureView<'_>,
    draft: &mut PictureDraft,
    state: &mut PicturePanelState,
) -> Option<PictureAction> {
    let label = ui.label(words::DESCRIBE);
    let description = TextEdit::multiline(&mut draft.description)
        .desired_rows(4)
        .desired_width(f32::INFINITY);
    ui.add(description).labelled_by(label.id);
    match view.models {
        ModelsView::Loading => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(words::MODELS_LOADING);
            });
            None
        }
        ModelsView::Failed => {
            ui.label(words::MODELS_FAILED);
            let again = ui.push_id("models", |ui| ui.button(words::TRY_AGAIN));
            again.inner.clicked().then_some(PictureAction::RetryModels)
        }
        ModelsView::Ready(models) => {
            settings(ui, models, &mut draft.settings);
            let Some(settings) = draft
                .settings
                .as_ref()
                .filter(|settings| available(models, settings))
            else {
                state.asked = None;
                return None;
            };
            let known = match view.price {
                PriceView::Known { settings, .. } => Some(settings),
                _ => None,
            };
            let changed = state.asked.as_ref().is_none_or(|(asked, before)| {
                asked != settings || known.is_some_and(|known| before.as_ref() != Some(known))
            });
            if changed {
                state.asked = Some((settings.clone(), known.cloned()));
            }
            (changed && known != Some(settings)).then_some(PictureAction::AskPrice)
        }
    }
}

/// Settings that `model` has, as near to `before` as they can be.
fn settings_of(model: &Model, before: Option<&Settings>) -> Settings {
    let shape = before.map(|before| before.shape);
    let size = before.map(|before| before.size);
    Settings {
        model: model.id.clone(),
        shape: shape
            .filter(|shape| model.shapes.contains(shape))
            .unwrap_or(model.default_shape),
        size: size
            .filter(|size| model.sizes.contains(size))
            .unwrap_or(model.default_size),
    }
}

fn available(models: &[Model], settings: &Settings) -> bool {
    chosen(models, Some(settings)).is_some_and(|model| {
        model.shapes.contains(&settings.shape) && model.sizes.contains(&settings.size)
    })
}

fn chosen<'a>(models: &'a [Model], settings: Option<&Settings>) -> Option<&'a Model> {
    let id = &settings?.model;
    models.iter().find(|model| model.id == *id)
}

/// Shows the current choices, including a shape or size the model no longer offers.
fn settings(ui: &mut Ui, models: &[Model], settings: &mut Option<Settings>) {
    if settings.is_none() {
        *settings = models.first().map(|model| settings_of(model, None));
    }
    let model = chosen(models, settings.as_ref());
    let name = model.map_or(words::CHOOSE, |model| &model.name);
    ComboBox::from_label(words::MODEL)
        .selected_text(name)
        .show_ui(ui, |ui| {
            for offered in models {
                let is_chosen = model.is_some_and(|model| model.id == offered.id);
                if ui.selectable_label(is_chosen, &offered.name).clicked() && !is_chosen {
                    *settings = Some(settings_of(offered, settings.as_ref()));
                }
            }
        });
    // The list above can have changed it.
    let model = chosen(models, settings.as_ref());
    match (model, settings.as_mut()) {
        (Some(model), Some(settings)) => {
            choice(
                ui,
                words::SHAPE,
                &mut settings.shape,
                &model.shapes,
                words::shape_label,
            );
            choice(
                ui,
                words::SIZE,
                &mut settings.size,
                &model.sizes,
                words::size_label,
            );
            if !available(models, settings) {
                ui.label(words::SETTING_GONE);
            }
        }
        (None, Some(_)) => {
            ui.label(words::MODEL_GONE);
        }
        _ => {}
    }
}

/// A list of the values that have a name.
fn choice<T: Copy + PartialEq>(
    ui: &mut Ui,
    label: &str,
    value: &mut T,
    offered: &[T],
    name: impl Fn(T) -> Option<&'static str>,
) {
    ComboBox::from_label(label)
        .selected_text(name(*value).unwrap_or(words::CHOOSE))
        .show_ui(ui, |ui| {
            for &other in offered {
                if let Some(name) = name(other) {
                    ui.selectable_value(value, other, name);
                }
            }
        });
}

/// The price of the draft's settings, when the app gave that one.
fn price_of(view: &PictureView<'_>, draft: &PictureDraft) -> Option<u64> {
    let ModelsView::Ready(models) = view.models else {
        return None;
    };
    if !available(models, draft.settings.as_ref()?) {
        return None;
    }
    match view.price {
        PriceView::Known { settings, credits } => {
            (draft.settings.as_ref() == Some(settings)).then_some(credits)
        }
        _ => None,
    }
}

/// Why no picture can be started now, beside the price.
fn obstacle(view: &PictureView<'_>, draft: &PictureDraft, price: u64) -> Option<String> {
    let is = |state: fn(&Job) -> bool| view.jobs.iter().any(state);
    if is(|job| job.state == JobState::Unsure) {
        return Some(words::ANSWER_FIRST.to_owned());
    }
    let being_made =
        |job: &Job| job.waiting && matches!(job.state, JobState::Sending | JobState::Making { .. });
    if view.sending || is(being_made) {
        return Some(words::ONE_AT_A_TIME.to_owned());
    }
    if draft.description.trim().is_empty() {
        return Some(words::DESCRIBE_FIRST.to_owned());
    }
    let ModelsView::Ready(models) = view.models else {
        return Some(words::MODELS_LOADING.to_owned());
    };
    let model = chosen(models, draft.settings.as_ref());
    let limit = model.and_then(|model| model.description_limit);
    let length = draft.description.chars().count();
    match length.checked_sub(limit.unwrap_or(MAX_DESCRIPTION)) {
        Some(over) if over > 0 => return Some(words::too_long_text(over)),
        _ => {}
    }
    // The line above says how much is missing.
    let short = view.balance.is_some_and(|balance| balance < price);
    short.then(String::new)
}

/// The price and the button that spends it.
fn footer(
    ui: &mut Ui,
    view: &PictureView<'_>,
    draft: &PictureDraft,
    state: &mut PicturePanelState,
) -> Option<PictureAction> {
    if let Some(problem) = view.problem {
        ui.label(problem);
    }
    let Some(credits) = price_of(view, draft) else {
        state.shown = None;
        ui.add_enabled(false, egui::Button::new(words::GENERATE));
        if let ModelsView::Ready(models) = view.models
            && !draft
                .settings
                .as_ref()
                .is_some_and(|settings| available(models, settings))
        {
            return None;
        }
        return match (view.models, view.price) {
            (ModelsView::Ready(_), PriceView::Unavailable) => {
                ui.label(words::PRICE_UNKNOWN);
                let again = ui.push_id("price", |ui| ui.button(words::TRY_AGAIN));
                again.inner.clicked().then_some(PictureAction::AskPrice)
            }
            (ModelsView::Ready(_), _) => {
                ui.label(words::PRICE_CHECKING);
                None
            }
            _ => None,
        };
    };
    ui.label(words::price_text(credits, view.balance));
    let obstacle = obstacle(view, draft, credits);
    let button = egui::Button::new(words::generate_label(credits));
    let was_shown = shown_long_enough(ui, state, draft.settings.as_ref()?, credits);
    let enabled = obstacle.is_none() && was_shown;
    let pressed = ui.add_enabled(enabled, button).clicked();
    if let Some(why) = obstacle.filter(|why| !why.is_empty()) {
        ui.label(why);
    }
    if pressed {
        // The next press counts once this price was shown for a while again.
        state.shown = None;
        let draft = draft.clone();
        return Some(PictureAction::Generate { draft, credits });
    }
    None
}

/// Whether this price has stood there long enough for the person to have read it. Asks for another frame
/// when that is still to come.
fn shown_long_enough(
    ui: &Ui,
    state: &mut PicturePanelState,
    settings: &Settings,
    credits: u64,
) -> bool {
    let now = ui.input(|input| input.time);
    let since = match &state.shown {
        Some((of, price, since)) if of == settings && *price == credits => *since,
        _ => {
            state.shown = Some((settings.clone(), credits, now));
            now
        }
    };
    let left = SHOWN_FOR - (now - since);
    if left > 0.0 {
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f64(left.min(SHOWN_FOR)));
    }
    left <= 0.0
}
