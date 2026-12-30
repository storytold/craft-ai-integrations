//! What stays on the disk, for one account and one person.
use super::*;
use craft_ai_artcraft::account::ErrorKind;
use std::time::{Duration, SystemTime};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// Makes `file` look as if it was changed so many days ago.
fn age(file: &Path, days: u32) {
    let file = std::fs::File::options().write(true).open(file).unwrap();
    file.set_modified(SystemTime::now() - DAY * days).unwrap();
}

#[test]
fn accounts_share_nothing_even_when_only_the_case_differs() {
    let folder = tempfile::tempdir().unwrap();
    let open =
        |id: &str| Records::open(&folders(folder.path()), &Account::new(id, "mira")).unwrap();
    let (small, large) = (open("user_a"), open("user_A"));
    small.set_low_told("2026-12-23").unwrap();
    assert_eq!(small.low_told().as_deref(), Some("2026-12-23"));
    assert_eq!(large.low_told(), None);
    let records = std::fs::read_dir(folder.path().join("records")).unwrap();
    assert_eq!(records.count(), 1);

    let studio = Studio::new();
    studio.started();
    let theirs = studio.records_of(&Account::new("user_2", "mira"));
    assert!(theirs.jobs().unwrap().jobs.is_empty());
}

#[test]
fn a_file_of_a_later_version_is_left_alone() {
    let studio = Studio::new();
    let file = studio.dir().join("account.json");
    let later = r#"{"version":2,"low_told":"2026-12-24"}"#;
    for text in ["", "[", later] {
        std::fs::write(&file, text).unwrap();
        assert_eq!(studio.records.low_told(), None, "{text}");
    }
    let error = studio.records.set_low_told("2026-12-25").unwrap_err();
    assert_eq!(error.kind, ErrorKind::Storage);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), later);
}

#[test]
fn a_record_that_cannot_be_used_is_counted_and_left_as_it_is() {
    let studio = Studio::new();
    let good = studio.write(json!({ "stage": "refused" }));
    let other = "2".repeat(32);
    let mut newer = record();
    newer["id"] = json!(other);
    let mut texts = vec!["".to_owned(), "{".to_owned(), "x".repeat(300_000)];
    for (field, value) in [
        ("version", json!(2)),
        ("stage", json!("a_new_one")),
        ("account", json!("user_2")),
        ("id", json!(ID)),
        ("price", json!(-1)),
    ] {
        let mut changed = newer.clone();
        changed[field] = value;
        texts.push(changed.to_string());
    }
    let file = studio.dir().join(format!("{other}.json"));
    for text in texts {
        std::fs::write(&file, &text).unwrap();
        let list = studio.records_of(&mira()).jobs().unwrap();
        let shown: Vec<&JobId> = list.jobs.iter().map(|job| &job.id).collect();
        assert_eq!((shown, list.unreadable), (vec![&good], 1), "{text:.60}");
        let id = JobId::parse(&other).unwrap();
        let read = studio.records.job(&id).unwrap_err();
        assert_eq!(read.kind, ErrorKind::Damaged);
        assert_eq!(studio.advance(&id).unwrap_err().kind, ErrorKind::Damaged);
        assert!(studio.records.stop_waiting(&id).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
    }
    studio.started();
    assert_eq!(studio.paid(), 1, "it holds up nothing");
}

#[test]
fn a_row_can_go_when_nothing_is_open() {
    let studio = Studio::new();
    let job = json!({ "job": "needle_job", "media": "needle_media", "file": "/none.png" });
    let cases = [
        ("sending", "not_yet", false),
        ("started", "not_yet", false),
        ("finished", "not_yet", false),
        ("finished", "failed", true),
        ("saved", "not_yet", false),
        ("saved", "failed", true),
        ("saved", "yes", true),
        ("refused", "not_yet", true),
        ("failed", "not_yet", true),
    ];
    for (stage, private, can_go) in cases {
        let mut record = job.clone();
        record["stage"] = json!(stage);
        record["private"] = json!(private);
        let id = studio.write(record);
        let (removed, case) = (studio.records.remove(&id), format!("{stage}, {private}"));
        assert_eq!(removed.is_ok(), can_go, "{case}");
        let list = studio.records.jobs().unwrap();
        assert_eq!(list.jobs.is_empty(), can_go, "{case}");
        let kept = studio.records.job(&id).unwrap();
        assert!(kept.is_some(), "the record is still there");
    }
}

#[test]
fn erasing_leaves_only_what_is_not_done() {
    let studio = Studio::new();
    let made = studio.follow(&studio.started().id);
    let numbered = |number: u32| format!("{number:032}");
    let job = json!({ "job": "needle_job", "media": "needle_media", "file": "/none.png" });
    let write = |number: u32, change: Value| {
        let mut record = job.clone();
        record["id"] = json!(numbered(number));
        let changes = change.as_object().unwrap().clone();
        record.as_object_mut().unwrap().extend(changes);
        studio.write(record)
    };
    let gone = [
        made.id.clone(),
        write(1, json!({ "stage": "refused" })),
        write(2, json!({ "stage": "failed", "removed": true })),
        write(3, json!({ "stage": "new_try" })),
        write(4, json!({ "stage": "saved", "private": "failed" })),
    ];
    let stay = [
        write(5, json!({ "stage": "sending" })),
        write(6, json!({ "stage": "started" })),
        write(7, json!({ "stage": "saved" })),
        write(8, json!({ "stage": "finished" })),
    ];
    // Before the other account gets a folder too.
    let dir = studio.dir();
    let damaged = dir.join(format!("{}.json", numbered(9)));
    std::fs::write(&damaged, "{").unwrap();
    let now = SystemTime::now();
    let agreed = studio
        .records
        .allow(ConsentTerm::UntilRevoked, now, Actor::Person);
    agreed.unwrap();
    let theirs = studio.records_of(&Account::new("user_2", "mira"));
    theirs.set_low_told("2026-12-24").unwrap();

    assert_eq!(studio.records.erase().unwrap(), stay.len() + 1);
    for id in &gone {
        let file = dir.join(format!("{}.json", id.as_str()));
        assert!(!file.exists(), "{id:?}");
    }
    let is_there = |id: &JobId| studio.records.job(id).unwrap().is_some();
    assert!(stay.iter().all(is_there) && damaged.exists());
    assert_eq!(studio.pictures().len(), 1);
    assert!(studio.records.is_allowed(now));
    assert_eq!(theirs.low_told().as_deref(), Some("2026-12-24"));
}

#[test]
fn erasing_nothing_makes_no_folder() {
    let folder = tempfile::tempdir().unwrap();
    let records = Records::open(&folders(folder.path()), &mira()).unwrap();
    assert_eq!(records.erase().unwrap(), 0);
    assert!(!folder.path().join("records").exists());
}

#[test]
fn the_record_of_a_removed_row_goes_after_a_month() {
    let studio = Studio::new();
    let id = studio.write(json!({ "stage": "refused", "removed": true }));
    let file = studio.dir().join(format!("{ID}.json"));
    let is_there_after = |days: u32| {
        age(&file, days);
        studio.records_of(&mira()).job(&id).unwrap().is_some()
    };
    assert!(is_there_after(29));
    assert!(!is_there_after(31));
    assert!(!file.exists());
    studio.write(json!({ "stage": "refused" }));
    assert!(is_there_after(400), "a row that was not removed stays");
}

#[test]
fn the_record_of_a_removed_row_with_work_left_stays_after_a_month() {
    let job = json!({
        "job": "needle_job", "media": "needle_media", "file": "/none.png", "removed": true,
    });
    let cases = [
        // The stage, whether it is private, since when ArtCraft has no such job, and whether work
        // is left.
        ("started", "not_yet", None, true),
        ("finished", "yes", None, true),
        ("finished", "failed", None, true),
        ("saved", "failed", None, true),
        ("saved", "yes", None, false),
        ("failed", "not_yet", Some(100), true),
        ("failed", "not_yet", None, false),
    ];
    for (stage, private, missing_since, work) in cases {
        let studio = Studio::new();
        let mut record = job.clone();
        record["stage"] = json!(stage);
        record["private"] = json!(private);
        record["missing_since"] = json!(missing_since);
        let id = studio.write(record);
        let file = studio.dir().join(format!("{ID}.json"));
        age(&file, 31);
        let next_start = studio.records_of(&mira());
        let expected = if work { vec![id] } else { Vec::new() };
        let case = format!("{stage}, {private}, {missing_since:?}");
        assert_eq!(next_start.unfinished().unwrap(), expected, "{case}");
        assert_eq!(file.exists(), work, "{case}");
    }
}

#[test]
fn the_newest_press_comes_first() {
    let studio = Studio::new();
    for (n, pressed_at) in [(1, 30), (2, 50), (3, 40)] {
        studio.write(json!({ "id": format!("{n:032}"), "pressed_at": pressed_at }));
    }
    let list = studio.records.jobs().unwrap();
    let times: Vec<i64> = list.jobs.iter().map(|job| job.pressed_at).collect();
    assert_eq!(times, [50, 40, 30]);
}

#[test]
fn the_records_have_a_folder_for_each_app() {
    let base = Path::new("base");
    let of = |app: &str| Folders::new(base, AppId::new(app).unwrap(), "pictures".into());
    // A computer without a settings folder has no usual place for the consent file.
    let app = AppId::new("draw").unwrap();
    assert_eq!(
        of("draw").map(|folders| (folders.records, folders.pictures)),
        ConsentFile::at_default_location(&app)
            .map(|_| (base.join("generated").join("draw"), "pictures".into()))
    );
    for app in ["../up", "a/b", ".."] {
        if let Ok(app) = AppId::new(app) {
            assert!(Folders::new(base, app, PathBuf::new()).is_none());
        }
    }
}

#[cfg(unix)]
#[test]
fn only_this_person_can_read_the_records() {
    use std::os::unix::fs::PermissionsExt;
    let studio = Studio::new();
    let id = studio.started().id;
    let record = studio.dir().join(format!("{}.json", id.as_str()));
    for path in [&studio.dir(), &record] {
        let mode = std::fs::metadata(path).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "{}", path.display());
    }
}

#[test]
fn an_invalid_save_problem_or_missing_time_damages_the_record() {
    for change in [
        json!({"save_problem": "unknown"}),
        json!({"save_problem": true}),
        json!({"missing_since": "123"}),
    ] {
        let studio = Studio::new();
        let id = studio.write(change);
        assert_eq!(
            studio.records.job(&id).unwrap_err().kind,
            ErrorKind::Damaged
        );
    }
}
