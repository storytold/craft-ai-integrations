use super::apply_sections;
use std::path::Path;

#[test]
fn engine_integration_does_not_read_an_unrelated_ui_hunk() {
    let patch = "diff --git a/crates/engine/setting.rs b/crates/engine/setting.rs\nnew file mode 100644\n@@ -0,0 +1 @@\n+pub const VISIBLE: bool = false;\n\
                 diff --git a/crates/ui/changed.rs b/crates/ui/changed.rs\n@@ -1 +1 @@\n-old UI setting\n+new UI setting\n";
    // Neither file exists here. The new engine input is valid, while the UI
    // context genuinely cannot be applied. Only the UI build should fail.
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let engine = Path::new("crates/engine");
    let files = apply_sections("filmcraft", root, engine, &engine.join("src/lib.rs"), patch).unwrap();
    assert_eq!(files[Path::new("crates/engine/setting.rs")], b"pub const VISIBLE: bool = false;\n");
    let ui = Path::new("crates/ui");
    assert!(apply_sections("filmcraft", root, ui, &ui.join("src/lib.rs"), patch).unwrap_err().contains("crates/ui/changed.rs"));
}

#[test]
fn projections_leave_the_native_build_script_alone() {
    let patch = "diff --git a/crates/engine/build.rs b/crates/engine/build.rs\nnew file mode 100644\n@@ -0,0 +1 @@\n+fn main() {}\n";
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let package = Path::new("crates/engine");
    let files = apply_sections("gridcraft", root, package, &package.join("src/lib.rs"), patch).unwrap();
    assert!(files.is_empty());
}
