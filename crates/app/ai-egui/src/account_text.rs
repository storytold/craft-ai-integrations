//! The sentences of [`account_pictures`](crate::account_pictures()), for an app with a UI of its own.
use craft_ai_artcraft::account::generate::{
    Candidate, Failure, Job, JobState, Privacy, SaveProblem, Shape, Size,
};

pub const TITLE: &str = "Generate Image";
pub const INVITE: &str = "Make a picture from a description. You need an ArtCraft account. Each \
    picture costs credits, and you see the price first.";
pub const SIGN_IN: &str = "Sign In...";
pub const DESCRIBE: &str = "Describe the picture";
pub const MODEL: &str = "Model";
pub const SHAPE: &str = "Shape";
pub const SIZE: &str = "Size";
pub const CHOOSE: &str = "Choose...";
pub const MODELS_LOADING: &str = "Loading models...";
pub const MODELS_FAILED: &str = "The models could not be loaded.";
pub const MODEL_GONE: &str = "This model is no longer available. Choose another one.";
pub const TRY_AGAIN: &str = "Try Again";
pub const GENERATE: &str = "Generate";
pub const PRICE_CHECKING: &str = "Checking the price...";
pub const PRICE_UNKNOWN: &str = "The price is not available right now.";
pub const DESCRIBE_FIRST: &str = "Describe the picture first.";
pub const ONE_AT_A_TIME: &str =
    "One picture is being made. You can start another when it finishes.";
pub const ANSWER_FIRST: &str = "Answer the question about your last picture first.";
pub const RECENT: &str = "Recent Pictures";
pub const PLACE: &str = "Place";
pub const OPEN_DOCUMENT: &str = "Open a document to place the picture.";
pub const SHOW_IN_FOLDER: &str = "Show in Folder";
pub const TRY_DOWNLOAD: &str = "Try the Download Again";
pub const MAKE_PRIVATE: &str = "Make Private";
pub const NOT_PRIVATE: &str =
    "This picture could not be made private. Other people may be able to see it.";
pub const REMOVE: &str = "Remove from List";
pub const STOP_WAITING: &str = "Stop Waiting";
pub const KEEP_WAITING: &str = "Keep Waiting";
pub const STOP_WHY: &str = "The picture is already paid for, and stopping does not return the \
    credits. It will be in Recent Pictures if it finishes.";
pub const QUESTION: &str = "Did ArtCraft start this picture?";
pub const QUESTION_WHY: &str = "The answer from ArtCraft did not arrive. This picture may have \
    been started and charged.";
pub const QUESTION_FOUND: &str =
    "These pictures were started in your account at about the same time:";
pub const QUESTION_NONE: &str = "No picture from that time was found in your account.";
pub const THIS_IS_MINE: &str = "This Is Mine";
pub const CHECK_ACCOUNT: &str = "Check My Account";
pub const NONE_OF_THESE: &str = "None of These";
pub const NEW_TRY_WHY: &str = "A new try can be charged too. If ArtCraft did start the first one, \
    it is in your ArtCraft library, and other people may be able to see it.";
pub const ALLOW_NEW_TRY: &str = "Allow a New Try";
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

pub fn too_long_text(over_by: usize) -> String {
    match over_by {
        1 => "The description is 1 character too long.".to_owned(),
        _ => format!("The description is {over_by} characters too long."),
    }
}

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
    let pictures = match open {
        0 => return None,
        1 => "1 picture is not finished or not private yet.".to_owned(),
        _ => format!("{open} pictures are not finished or not private yet."),
    };
    Some(format!(
        "{pictures} {app} goes on with this when it runs again and you are signed in. Other people \
         may be able to see new pictures until then."
    ))
}
