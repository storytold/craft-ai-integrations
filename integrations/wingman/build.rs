use std::{env, fmt::Write, fs, io, path::PathBuf};

fn main() -> io::Result<()> {
    println!("cargo::rerun-if-changed=build.rs");
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("editors");
    let mut bindings = String::from("#[macro_export]\nmacro_rules! bind {\n");
    // The maintenance xtask needs a real directory even when file!() is remapped.
    let gridcraft = root.join("gridcraft");
    writeln!(bindings, "(gridcraft_index_root) => {{ {gridcraft:?} }};").map_err(io::Error::other)?;
    for editor in ["deckcraft", "designcraft", "filmcraft", "gridcraft", "pdfcraft", "photocraft", "soundcraft", "wordcraft"] {
        let path = root.join(editor).join("panel/mod.rs");
        let visibility = if editor == "gridcraft" { "pub " } else { "" };
        writeln!(bindings, "({editor}) => {{ #[path = {path:?}] {visibility}mod wingman; }};").map_err(io::Error::other)?;
    }
    for (key, name, file) in [
        ("gridcraft_xlsx_project_data", "project_data", "gridcraft/storage/xlsx_project_data.rs"),
        ("deckcraft_pptx_project_data", "project_data", "deckcraft/storage/pptx_project_data.rs"),
        ("designcraft_format_native", "native", "designcraft/storage/format_native.rs"),
        ("filmcraft_format_schema", "schema", "filmcraft/storage/format_schema.rs"),
        ("soundcraft_engine_project_data", "project_data", "soundcraft/storage/engine_project_data.rs"),
        ("soundcraft_engine_bundle", "bundle", "soundcraft/storage/engine_bundle.rs"),
        ("wordcraft_docx_project_data", "project_data", "wordcraft/storage/docx_project_data.rs"),
        ("wordcraft_engine_json_guard", "json_guard", "wordcraft/storage/engine_json_guard.rs"),
        ("gridcraft_index", "wingman_commands", "gridcraft/index/mod.rs"),
        ("gridcraft_project", "project_chats", "gridcraft/engine/project.rs"),
        ("deckcraft_project", "project_chats", "deckcraft/engine/project.rs"),
        ("designcraft_project", "project_chats", "designcraft/engine/project.rs"),
        ("filmcraft_project", "project_chats", "filmcraft/engine/project.rs"),
        ("pdfcraft_project", "project_chats", "pdfcraft/engine/project.rs"),
        ("wordcraft_project", "project_chats", "wordcraft/engine/project.rs"),
        ("gridcraft_transfer", "range_transfer", "gridcraft/engine/range_transfer.rs"),
        ("gridcraft_comments", "comment_column", "gridcraft/engine/comment_column.rs"),
        ("gridcraft_dependencies", "dependency_walk", "gridcraft/engine/dependency_walk.rs"),
        ("photocraft_hue", "hue_range", "photocraft/engine/hue_range.rs"),
        ("photocraft_project", "project_chats", "photocraft/engine/project.rs"),
        ("photocraft_sample", "regions", "photocraft/engine/regions.rs"),
        ("photocraft_marquee", "marquee_boxes", "photocraft/engine/marquee_boxes.rs"),
        ("soundcraft_muz", "muz", "soundcraft/engine/muz/mod.rs"),
        ("soundcraft_muz_tests", "muz", "soundcraft/engine/tests/muz.rs"),
        ("soundcraft_cli_score", "score_cli", "soundcraft/cli/muz.rs"),
    ] {
        let path = root.join(file);
        writeln!(bindings, "({key}) => {{ #[path = {path:?}] mod {name}; }};").map_err(io::Error::other)?;
    }
    for (key, file) in [
        ("wordcraft_position", "wordcraft/engine/position.rs"),
        ("photocraft_hue_tests", "photocraft/engine/hue_tests.rs"),
        ("photocraft_hue_commands", "photocraft/engine/hue_commands.rs"),
        ("photocraft_selection_tests", "photocraft/engine/selection_tests.rs"),
        ("photocraft_hue_math", "photocraft/engine/hue_math.rs"),
        ("photocraft_hue_math_tests", "photocraft/engine/hue_math_tests.rs"),
        ("soundcraft_midi_phrase", "soundcraft/engine/midi_phrase.rs"),
        ("soundcraft_midi_phrase_test", "soundcraft/engine/tests/midi_phrase.rs"),
        ("soundcraft_cli_score_test", "soundcraft/cli/tests/muz.rs"),
    ] {
        let path = root.join(file);
        writeln!(bindings, "({key}) => {{ include!({path:?}); }};").map_err(io::Error::other)?;
    }
    bindings.push_str("}\n");
    let out = env::var_os("OUT_DIR").ok_or_else(|| io::Error::other("Cargo did not provide OUT_DIR"))?;
    fs::write(PathBuf::from(out).join("bindings.rs"), bindings)
}
