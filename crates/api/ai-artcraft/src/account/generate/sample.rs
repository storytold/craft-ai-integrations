//! Values for the tests of an app's own UI. They come from no server and belong to no record.
//!
//! A test changes the public fields to what it shows. This module needs the feature
//! `account-samples`, which an app turns on under `[dev-dependencies]` only.
use super::{
    Candidate, Candidates, Job, JobId, JobState, Model, ModelId, Privacy, Settings, Shape, Size,
};

/// A model with the shapes square and 3:2, and the sizes 1K and 2K.
pub fn model(id: &str, name: &str) -> Model {
    Model {
        id: ModelId::new(id),
        name: name.to_owned(),
        shapes: vec![Shape::Square, Shape::ThreeByTwo],
        default_shape: Shape::Square,
        sizes: vec![Size::OneK, Size::TwoK],
        default_size: Size::OneK,
        description_limit: None,
    }
}

/// A picture for 12 credits that is being made. Each `number` gives another identifier.
pub fn job(number: u32) -> Job {
    Job {
        id: JobId::numbered(number),
        description: format!("Picture {number}"),
        model_name: "A model".to_owned(),
        settings: Settings {
            model: ModelId::new("a_model"),
            shape: Shape::Square,
            size: Size::OneK,
        },
        price: 12,
        pressed_at: 1_000_000,
        state: JobState::Making { percent: None },
        private: Privacy::NotYet,
        waiting: true,
        unsaved: false,
        media: None,
    }
}

/// What a search found for the picture `id`: one job for each number of seconds after the press.
pub fn candidates(id: &JobId, after_press: &[i64]) -> Candidates {
    let candidate = |(at, &after_press): (usize, &i64)| Candidate {
        picture: id.clone(),
        job: format!("sample_{at}"),
        model_name: Some("A model".to_owned()),
        created_at: 1_000_000 + after_press,
        after_press,
    };
    Candidates {
        found: after_press.iter().enumerate().map(candidate).collect(),
        balance_was: 100,
        balance_now: None,
    }
}
