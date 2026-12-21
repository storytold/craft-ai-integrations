use std::{env, fs};

/// Exercise the production matcher against every tracked bridge in the eight
/// editor checkouts without compiling their GUIs or writing to their trees.
#[test]
#[ignore = "requires WINGMAN_EDITORS_DIR with all eight editor checkouts"]
fn current_editor_bridges() -> Result<(), Box<dyn std::error::Error>> {
    let parent = fs::canonicalize(env::var("WINGMAN_EDITORS_DIR")?)?;
    for app in super::EDITORS {
        let files = crate::audit::inputs(app, &parent.join(app))?;
        eprintln!("{app}: {} projected input(s)", files.len());
    }
    Ok(())
}
