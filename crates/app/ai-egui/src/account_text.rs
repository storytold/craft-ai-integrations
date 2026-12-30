//! The sentences of [`account_pictures`](crate::account_pictures()), for an app with a UI of its own.
use craft_ai_artcraft::account::generate::{
    Candidate, Failure, Job, JobState, Privacy, SaveProblem, Shape, Size,
};

/// Heading above the signed-in form.
pub const TITLE: &str = "Generate Image";
/// Intro above Sign In when the person is signed out.
pub const INVITE: &str = "Make a picture from a description. You need an ArtCraft account. Each \
    picture costs credits, and you see the price first.";
/// Button below the signed-out intro.
pub const SIGN_IN: &str = "Sign In...";
/// Label above the description field.
pub const DESCRIBE: &str = "Describe the picture";
/// Label beside the model picker.
pub const MODEL: &str = "Model";
/// Label beside the aspect ratio picker.
pub const SHAPE: &str = "Shape";
/// Label beside the resolution picker.
pub const SIZE: &str = "Size";
/// Placeholder in a picker without a displayable choice.
pub const CHOOSE: &str = "Choose...";
/// Status beside the catalog spinner.
pub const MODELS_LOADING: &str = "Loading models...";
/// Status above the catalog retry button.
pub const MODELS_FAILED: &str = "The models could not be loaded.";
/// Message below the model picker when the selected model is gone.
pub const MODEL_GONE: &str = "This model is no longer available. Choose another one.";
/// Below the choices when the model no longer offers the selected shape or size.
pub const SETTING_GONE: &str = "The selected shape or size is no longer available.";
/// Button after a catalog or price request fails.
pub const TRY_AGAIN: &str = "Try Again";
/// Disabled button label before a price is available.
pub const GENERATE: &str = "Generate";
/// Status beside the disabled button while the price is pending.
pub const PRICE_CHECKING: &str = "Checking the price...";
/// Status above the price retry button.
pub const PRICE_UNKNOWN: &str = "The price is not available right now.";
/// Message below Generate when the description is blank.
pub const DESCRIBE_FIRST: &str = "Describe the picture first.";
/// Message below Generate while another request blocks it.
pub const ONE_AT_A_TIME: &str =
    "One picture is being made. You can start another when it finishes.";
/// Message below Generate when an earlier request needs an answer.
pub const ANSWER_FIRST: &str = "Answer the question about your last picture first.";
/// Heading above the picture rows.
pub const RECENT: &str = "Recent Pictures";
/// Button on a row with a saved file.
pub const PLACE: &str = "Place";
/// Tooltip on the disabled Place button.
pub const OPEN_DOCUMENT: &str = "Open a document to place the picture.";
/// Button on a row with a file to reveal.
pub const SHOW_IN_FOLDER: &str = "Show in Folder";
/// Button on a row with a missing or unsaved file.
pub const TRY_DOWNLOAD: &str = "Try the Download Again";
/// Button on a row whose privacy update failed.
pub const MAKE_PRIVATE: &str = "Make Private";
/// Warning on a row whose privacy update failed.
pub const NOT_PRIVATE: &str =
    "This picture could not be made private. Other people may be able to see it.";
/// Warning on a saved picture whose privacy update is pending.
pub const PRIVACY_PENDING: &str =
    "Other people may still be able to see this picture until it is marked private.";
/// Button on a row that can be hidden.
pub const REMOVE: &str = "Remove from List";
/// Button on a waiting row and in its confirmation.
pub const STOP_WAITING: &str = "Stop Waiting";
/// Button that dismisses the Stop Waiting confirmation.
pub const KEEP_WAITING: &str = "Keep Waiting";
/// Message in the Stop Waiting confirmation.
pub const STOP_WHY: &str = "The picture is already paid for, and stopping does not return the \
    credits. It will be in Recent Pictures if it finishes.";
/// Heading on a row whose paid request outcome is unknown.
pub const QUESTION: &str = "Did ArtCraft start this picture?";
/// Message below the heading of an open question.
pub const QUESTION_WHY: &str = "The answer from ArtCraft did not arrive. This picture may have \
    been started and charged.";
/// Message above the list of possible matches.
pub const QUESTION_FOUND: &str =
    "These pictures were started in your account at about the same time:";
/// Message when the account search finds no matches.
pub const QUESTION_NONE: &str = "No picture from that time was found in your account.";
/// Button beside each possible match.
pub const THIS_IS_MINE: &str = "This Is Mine";
/// Button that searches the account for possible matches.
pub const CHECK_ACCOUNT: &str = "Check My Account";
/// Button that opens the confirmation for a new try.
pub const NONE_OF_THESE: &str = "None of These";
/// Warning in the confirmation for a new try.
pub const NEW_TRY_WHY: &str = "A new try can be charged too. If ArtCraft did start the first one, \
    it is in your ArtCraft library, and other people may be able to see it.";
/// Button that closes the question in the confirmation.
pub const ALLOW_NEW_TRY: &str = "Allow a New Try";
/// Button that dismisses the confirmation for a new try.
pub const CANCEL: &str = "Cancel";

/// Such as `1 credit` and `512 credits`.
pub fn credits_text(credits: u64) -> String {
    match credits {
        1 => "1 credit".to_owned(),
        _ => format!("{credits} credits"),
    }
}

/// The name of the button that spends credits. It always has the price.
pub fn generate_label(credits: u64) -> String {
    format!("{GENERATE} for {}", credits_text(credits))
}

/// The line above the button. Show it above the consent prompt too, which has no price.
pub fn price_text(credits: u64, balance: Option<u64>) -> String {
    let price = credits_text(credits);
    match balance.map(|balance| (balance, balance.checked_sub(credits))) {
        None => format!("This picture costs {price}."),
        Some((_, Some(left))) => {
            format!(
                "This picture costs {price}. You will have {} left.",
                credits_text(left)
            )
        }
        Some((balance, None)) => {
            format!(
                "This picture costs {price} and you have {}.",
                credits_text(balance)
            )
        }
    }
}

/// Message below Generate with the number of excess characters.
pub fn too_long_text(over_by: usize) -> String {
    match over_by {
        1 => "The description is 1 character too long.".to_owned(),
        _ => format!("The description is {over_by} characters too long."),
    }
}

/// Message below the picture rows with the count that could not be read.
pub fn unreadable_text(pictures: usize) -> String {
    match pictures {
        1 => "1 picture could not be listed.".to_owned(),
        _ => format!("{pictures} pictures could not be listed."),
    }
}

/// `None` for a shape that this version has no name for.
pub fn shape_label(shape: Shape) -> Option<&'static str> {
    Some(match shape {
        Shape::Square => "Square",
        Shape::ThreeByTwo => "3:2",
        Shape::TwoByThree => "2:3",
        Shape::FourByThree => "4:3",
        Shape::ThreeByFour => "3:4",
        Shape::FiveByFour => "5:4",
        Shape::FourByFive => "4:5",
        Shape::SixteenByNine => "16:9",
        Shape::NineBySixteen => "9:16",
        Shape::TwentyOneByNine => "21:9",
        Shape::NineByTwentyOne => "9:21",
        _ => return None,
    })
}

/// `None` for a size that this version has no name for.
pub fn size_label(size: Size) -> Option<&'static str> {
    Some(match size {
        Size::OneK => "1K",
        Size::TwoK => "2K",
        Size::FourK => "4K",
        _ => return None,
    })
}

/// Where a picture is, and what is known about its credits when there will be none.
pub fn state_text(job: &Job) -> String {
    let charged = credits_text(job.price);
    match &job.state {
        JobState::Sending => "Sending...".to_owned(),
        JobState::Unsure => "May have been charged".to_owned(),
        JobState::Making { percent: None } => "Making your picture...".to_owned(),
        JobState::Making {
            percent: Some(percent),
        } => format!("Making your picture... {percent}%"),
        JobState::Finished { why: None } => "Saving...".to_owned(),
        JobState::Finished {
            why: Some(SaveProblem::Disk),
        } => "Finished. It could not be written to its folder.".to_owned(),
        JobState::Finished { why: Some(_) } => "Finished. It could not be downloaded.".to_owned(),
        JobState::Ready { .. } => "Ready".to_owned(),
        JobState::FileMissing { .. } => "The file is no longer in its folder.".to_owned(),
        JobState::Failed(Failure::Rules) => format!(
            "The model's rules do not allow this picture. It was charged {charged} when it started."
        ),
        JobState::Failed(Failure::Refused) => {
            "ArtCraft refused this picture. Check your credits.".to_owned()
        }
        JobState::Failed(_) => {
            format!("This picture could not be made. It was charged {charged} when it started.")
        }
        _ => String::new(),
    }
}

/// When a job in the person's account started, to the second, so that two of one model can be told apart.
pub fn candidate_text(candidate: &Candidate) -> String {
    let model = candidate.model_name.as_deref().unwrap_or("Unknown model");
    let seconds = candidate.after_press.unsigned_abs();
    let side = if candidate.after_press < 0 {
        "before"
    } else {
        "after"
    };
    let (minutes, seconds) = (seconds / 60, seconds % 60);
    format!("{model}, started {minutes} min {seconds} s {side} your press")
}

/// What to tell a person who quits `app` or signs out now. `None` when nothing is open.
pub fn leaving_text(jobs: &[Job], app: &str) -> Option<String> {
    let is_open = |job: &&Job| {
        let making = matches!(job.state, JobState::Sending | JobState::Making { .. });
        let made = matches!(
            job.state,
            JobState::Finished { .. } | JobState::Ready { .. } | JobState::FileMissing { .. }
        );
        making || (made && job.private == Privacy::NotYet)
    };
    let open = jobs.iter().filter(is_open).count();
    let question = "A picture may have been made, and the question is still open.";
    let unsure = jobs.iter().any(|job| job.state == JobState::Unsure);
    let pictures = match open {
        0 => return unsure.then(|| question.to_owned()),
        1 => "1 picture is not finished or not private yet.".to_owned(),
        _ => format!("{open} pictures are not finished or not private yet."),
    };
    let mut text = format!(
        "{pictures} {app} goes on with this when it runs again and you are signed in. Other people \
         may be able to see new pictures until then."
    );
    if unsure {
        text.push(' ');
        text.push_str(question);
    }
    Some(text)
}
