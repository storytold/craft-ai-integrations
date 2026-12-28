# Pictures with an ArtCraft account, and AI Enlarge

This page adds two features to a desktop app:

- **Generate Image** makes a picture from a description. A person signs in to ArtCraft and pays with
  their own credits. It uses the network.
- **AI Enlarge** makes a small picture 4 times larger on the person's computer. It uses no credits,
  and the picture stays on the computer.

Neither one uses a connection, a key or a model choice from the shared store. The other guides
describe tools that do.

VectorCraft had both features at commit `a3b022d2ba7`. Read these files there as an example of an app
that uses them:

| File at `a3b022d2ba7` | What it does |
|---|---|
| `crates/ui-egui/src/artcraft_generate.rs` and `artcraft_generate/` | The panel, the calls, and how a picture gets into a document. |
| `crates/ui-egui/src/artcraft_account.rs` and `artcraft_account/` | The sign-in and the account menu. |
| `crates/ui-egui/src/ai_enlarge.rs` | When a picture is enlarged, and the progress window. |
| `apps/vectorcraft/src/enlarger.rs` | The model file and the call that enlarges. |

That commit takes the picture code from `craft-libs`. The calls here have the same shape, and the
sections below describe the sign-in and the permission, which differ.

## What to depend on

Pin a revision, as in [the layout](../LAYOUT.md).

| Crate and feature | What the app gets |
|---|---|
| `craft-ai-artcraft` with `account` | Models, price, the paid request, records and downloads. |
| `craft-ai-egui` with `artcraft-account` | The panel `account_pictures` and its sentences in `account_text`. |
| `craft-ai-client` with `rten` | `enlarge`, the model that enlarges. |

`account` and `craft-ai-egui` need Rust 1.95. Neither feature is on by default. There is no web version.

## What the app provides

| The app provides | Where it goes |
|---|---|
| The person's session or access token | `AccountSession` |
| A folder for its settings and a folder for pictures | `Folders::new` |
| Its app id, the one the shared consent file uses | `Folders::new` |
| Who pressed the button | `Actor` |
| A thread for each call | All calls that use the network or the disk can wait. |
| A way to place a picture file, with one undo step | `PictureAction::Place` |
| A logger that drops the targets `ureq::util` and `ureq_proto::util` | The module sends nothing while either one is logged at trace level. |

## Sign-in

This repository does not sign anybody in. The app gives the header for each request through
`AccountSession`, and the module asks for it right before a request goes out. An access token that is
about to end can be renewed there.

<!-- snippet: account_session -->
```rust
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
```

`SessionHeader::website` is for a session of the ArtCraft website. `SessionHeader::bearer` is for an
access token of an OAuth sign-in. `ErrorKind::Auth` means that the person has to sign in again. Any
other kind means that there is no header now and that the sign-in may still be good.

The module checks whose session it is each time `AccountSession` gives another header. When the person
signed in to another account meanwhile, the call ends with `NotSent::OtherAccount` or
`ErrorKind::OtherAccount`, and no credits of that account are spent. Make a new generator then.

Open the records once it is known whose session it is:

<!-- snippet: account_open -->
```rust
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
```

Make no call before the person signed in. `Records::open` needs no network, so an app that keeps the
account's id and name can list earlier pictures while it is offline.

## Price

<!-- snippet: account_price -->
```rust
let models = generator.models(cancel)?;
let quote = generator.quote(settings, cancel)?;
println!("{} models, {} credits", models.len(), quote.credits());
```

The price request has no description in it. Ask again when the person changes the model, the shape or
the size. Show the price before the button can be pressed, and put it into the button's name. The
panel does both, and it ignores a press until the price has been shown for half a second.

## Permission and the paid request

`Records::disclosure(description)` is what the shared consent prompt
(`consent_prompt_with_terms`) shows. The prompt has no price, so show `account_text::price_text` above
it. Skip the prompt while `Records::is_allowed` is true.

Set `press.pending` when the person presses Generate and `press.needs_prompt` when the press needs
consent. While the prompt is open, put the result from `consent_prompt_with_terms` into
`press.choice` each frame. Its type is `Option<craft_ai_egui::TimedConsentChoice>`.

<!-- snippet: account_press -->
```rust
use craft_ai_artcraft::account::generate::Submitted;
use craft_ai_egui::TimedConsentChoice;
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
```

- One press sends at most one paid request. An `Approval` cannot be copied, and it ends after 60 seconds.
  The request sends the random local job ID as `idempotency_token`. ArtCraft recognizes a repeat
  with the same ID.
- `submit` reads the model catalog, price, and balance again. A changed price gives
  `NotSent::PriceChanged`. Show the new price and wait for another press.
- `Submitted::Unsure` means that no usable answer came. The picture may have been started and charged.
  Do not send it again. Show the candidates, and call `Generator::adopt` with the one the person names,
  or `Records::allow_new_try` when the person goes on without it.
- `Actor::Automation` is for a script, a recorded action, a plug-in, an assistant, a control request and
  injected input. It cannot approve a picture, save a permission or answer the question above. A press
  through a screen reader is `Actor::Person`.
- Do not wrap these calls in a command, a tool for assistants or a `Provider`. Only the panel's own
  button may lead to `submit`.

Saved permissions are in the consent file that the app's other AI features use, with one entry for
each account. `Records::forbid` takes one back.

## Records and restarts

The record of a request is on the disk before the request goes out. After a crash or a restart, the
app finishes what was paid for:

<!-- snippet: account_restart -->
```rust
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
```

Call this when the app starts with a saved sign-in and after each sign-in. Each thread follows one
picture. Apps that use a timer can call `Generator::advance` for each job.

- Records are in `<settings folder>/generated/<app id>/<account key>`. The module
  creates the folder for the person's own user alone.
- Pictures are in `<pictures folder>/<account name>-<account key>`. The module does not delete a picture file.
- ArtCraft can show a new picture to other people until it is marked private. `follow` marks it as soon
  as it is finished. `account_text::leaving_text` has the sentence for a person who quits or signs out
  before that.
- `Records::erase` deletes this account's descriptions and picture list from this computer. It can
  leave records behind and returns the number left. Tell the person when that number is greater than zero.

## The panel

`craft_ai_egui::account_pictures` draws the description, the model, shape and size, the price, the button and the
list of pictures. It sends nothing. The app keeps a `PictureDraft` and a `PicturePanelState`, fills in a
`PictureView` for each frame, and handles the `PictureAction` that comes back:

| `PictureAction` | What the app calls |
|---|---|
| `SignIn` | Its own sign-in |
| `RetryModels`, `AskPrice` | `Generator::models`, `Generator::quote` |
| `Generate` | The consent prompt when it is needed, then `Quote::approve` and `Generator::submit` |
| `Place`, `ShowInFolder` | Its own code, with the file in `JobState::Ready` |
| `DownloadAgain`, `MakePrivate` | `Generator::download_again`, `Generator::make_private` |
| `StopWaiting`, `Remove` | `Records::stop_waiting`, `Records::remove` |
| `FindCandidates`, `Adopt`, `AllowNewTry` | `Generator::candidates`, `Generator::adopt`, `Records::allow_new_try` |

After `Generator::adopt` succeeds, follow the returned job with `Generator::follow`, as after
`Submitted::Started`.

The app drops any price reply whose settings no longer match the draft before updating `PictureView::price`.

`Generate` has a copy of the draft and the price that were shown at the press. Keep the quote of that
moment too. Approve it with that description, and only when its settings and its price are those of
`Generate`: the panel's draft and its price can change while the consent prompt is open.

After `ErrorKind::Storage` from `Records::stop_waiting`, `Records::remove`, or `Records::allow_new_try`,
read the row again to see if the change is in effect. If the change is only in memory, tell the person
it can be lost after a restart.

`PictureView::actor` says who made the input of the frame. With `Actor::Automation` the panel reports
nothing that spends credits or changes a picture.

An app with a UI of its own uses the sentences in `account_text`. The feature `account-samples` of
`craft-ai-artcraft` has made-up models and pictures for the tests of such a UI.

## AI Enlarge

The model file has 19 MB and is downloaded once for all Craft apps. Ask the person before the download.

<!-- snippet: account_enlarge -->
```rust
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
```

- Keep the `Enlarger` in memory after the first use. Reading the file is slow.
- A picture can have at most 1,048,576 pixels and 4,096 pixels on a side.
- The model needs no sign-in. VectorCraft offers it to signed-in people only, and that check is in
  VectorCraft.
- A script that runs without a person uses the model only when its file is already there.

## Tests

`AccountConfig::new` takes the address of a server on the same computer, such as
`http://127.0.0.1:8080`. Any other address than that and the ArtCraft service is an error.
`crates/api/ai-artcraft/tests/account` has such a server and a clock that a test moves. Never use a real
session in a test.

```sh
cargo test -p craft-ai-artcraft --test account
cargo test -p craft-ai-egui --test account_pictures
```

## What is missing

- No app uses these crates for account pictures yet, and nobody has run them against the real service.
- `craft-libs` has the sign-in window and keeps the sign-in, and it has no public call that gives the
  header for `AccountSession`. Until it does, an app can read a website session from its saved sign-in.
  It cannot get a Craft ID access token.
- An agreement that ends at a time lasts longer when the computer's clock is set back.
- On macOS, extra access entries that the records folder inherits from its parent folder are kept.
- The panel's text is English only. An app can translate the sentences in a UI of its own.
- There is no picture from a picture, no editing and no video on this route.
