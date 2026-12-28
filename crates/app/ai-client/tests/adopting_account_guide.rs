//! Compiles every Rust block in `docs/adopting/account-pictures.md`.
//!
//! Nothing here runs a block, because each one would use the person's sign-in, records or network.
//! `crates/api/ai-artcraft/tests/account` runs the same calls against a server on this computer.
//! `adopting_drift` fails if the guide and a block differ.

#![allow(dead_code)]

use craft_ai_artcraft::account::{
    ArtCraftAccount, CancelToken, SessionCheck,
    generate::{Actor, Generator, Quote, Records, Settings},
};
use craft_ai_core::ConsentTerm;
use std::path::Path;

type TestResult = Result<(), Box<dyn std::error::Error>>;

mod session {
    // snippet: account_session
    use craft_ai_artcraft::account::{AccountSession, Error, ErrorKind, SessionHeader};
    use craft_ai_core::SecretString;

    struct SignIn {
        // The app's own sign-in gives this, and `None` after a sign-out.
        session: Option<SecretString>,
    }

    impl AccountSession for SignIn {
        fn header(&self) -> Result<SessionHeader, Error> {
            match &self.session {
                Some(session) => SessionHeader::website(session),
                None => Err(Error::new(ErrorKind::Auth, "nobody is signed in")),
            }
        }
    }
    // end snippet
}

fn open(
    settings_folder: &Path,
    pictures_folder: &Path,
    session: std::sync::Arc<dyn craft_ai_artcraft::account::AccountSession>,
) -> TestResult {
    // snippet: account_open
    use craft_ai_artcraft::account::{AccountConfig, generate::Folders};
    use craft_ai_core::AppId;

    let artcraft = ArtCraftAccount::new(AccountConfig::default())?;
    let SessionCheck::SignedIn(account) = artcraft.check_session(&session)? else {
        return Ok(()); // The person signs in again.
    };
    let app = AppId::new("wordcraft")?;
    let folders = Folders::new(settings_folder, app, pictures_folder.join("ArtCraft"))
        .ok_or("this computer has no folder for the settings")?;
    let records = Records::open(&folders, &account)?;
    let generator = artcraft.generator(session, &records);
    // end snippet
    drop(generator);
    Ok(())
}

fn price(generator: &Generator, settings: &Settings, cancel: &CancelToken) -> TestResult {
    // snippet: account_price
    let models = generator.models(cancel)?;
    let quote = generator.quote(settings, cancel)?;
    println!("{} models, {} credits", models.len(), quote.credits());
    // end snippet
    Ok(())
}

enum TimedConsentChoice {
    Allow(ConsentTerm),
    Deny,
}

struct Press {
    pending: bool,
    needs_prompt: bool,
    choice: Option<TimedConsentChoice>,
}

fn press(
    generator: &Generator,
    records: &Records,
    quote: &Quote,
    description: &str,
    actor: Actor,
    press: &mut Press,
    cancel: &CancelToken,
) -> TestResult {
    // snippet: account_press
    use craft_ai_artcraft::account::generate::Submitted;
    use std::time::SystemTime;

    if !press.pending {
        return Ok(());
    }
    let chosen = if press.needs_prompt {
        match press.choice.take() {
            Some(TimedConsentChoice::Allow(term)) => Some(term),
            Some(TimedConsentChoice::Deny) => {
                press.pending = false;
                return Ok(());
            }
            None => return Ok(()), // Keep the press pending.
        }
    } else {
        None
    };
    press.pending = false;
    let once = match chosen {
        Some(term) if term.remembers() => {
            records.allow(term, SystemTime::now(), actor)?;
            None
        }
        other => other,
    };
    // A term of `None` uses the saved agreement.
    let approval = quote.approve(description, once, actor)?;
    match generator.submit(approval, cancel)? {
        Submitted::Started(job) => {
            generator.follow(&job.id, cancel, &mut |job| println!("{:?}", job.state))?;
        }
        Submitted::Unsure(job) => {
            let found = generator.candidates(&job.id, cancel)?;
            println!("{} pictures to choose from", found.found.len());
        }
        other => println!("no picture: {other:?}"),
    }
    // end snippet
    Ok(())
}

fn restart(generator: &Generator, cancel: &CancelToken) -> TestResult {
    // snippet: account_restart
    for id in generator.unfinished()? {
        let generator = generator.clone();
        let cancel = cancel.clone();
        std::thread::spawn(move || {
            if let Err(error) =
                generator.follow(&id, &cancel, &mut |job| println!("{:?}", job.state))
            {
                eprintln!("{error}");
            }
        });
    }
    // end snippet
    Ok(())
}

#[cfg(feature = "rten")]
fn enlarge(picture: &craft_ai_client::enlarge::Picture) -> TestResult {
    // snippet: account_enlarge
    use craft_ai_client::enlarge::{Enlarger, check_size};
    use craft_ai_client::{FolderDesk, ModelDownloadConfig, ModelDownloader, NativeInstall};
    use craft_ai_features::enlarge_picture;
    use craft_ai_native::shared::SharedStore;
    use std::sync::atomic::AtomicBool;

    check_size(picture.width, picture.height)?;
    let route = enlarge_picture();
    let cancel = AtomicBool::new(false);
    let request = NativeInstall {
        downloader: &ModelDownloader::new(ModelDownloadConfig::default()),
        token: None,
        licences_accepted: false,
        cancel: &cancel,
        progress: &mut |_, now| println!("{} of {} bytes", now.done, now.total),
    };
    let file =
        FolderDesk::new(SharedStore::at_default_location()?).ready_native(&route, request)?;
    let sha256 = &route.weights().ok_or("the route has no file")?.sha256;
    let model = Enlarger::load(&file, sha256)?;
    let large = model.enlarge(picture, &cancel, &mut |step| {
        println!("{} of {} parts", step.done, step.total);
    })?;
    // end snippet
    drop(large);
    Ok(())
}
