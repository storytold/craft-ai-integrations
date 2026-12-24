use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

type Inputs = BTreeMap<PathBuf, Vec<u8>>;

/// Audit the same tracked host roots in the CLI and the checkout regression test.
pub(super) fn inputs(editor: &str, workspace: &Path) -> Result<Inputs, Box<dyn std::error::Error>> {
    let matches = Command::new("git").current_dir(workspace).args(["grep", "-l", "-z", "-F", crate::OPEN, "--", "*.rs"]).output()?;
    if !matches.status.success() && matches.status.code() != Some(1) {
        return Err(format!("{editor}: cannot enumerate host bridges: {}", String::from_utf8_lossy(&matches.stderr)).into());
    }
    let mut inputs = Inputs::new();
    for name in std::str::from_utf8(&matches.stdout)?.split_terminator('\0') {
        let path = Path::new(name);
        let file = workspace.join(path);
        let package = file.ancestors().skip(1).take_while(|p| *p != workspace).find(|p| p.join("Cargo.toml").is_file()).ok_or(name)?;
        let mut files = crate::delta::apply(editor, workspace, package.strip_prefix(workspace)?, path)?;
        let wrapped = fs::read_to_string(&file)?;
        let (head, body) = crate::unwrap_root(&wrapped)?;
        let native = files.remove(path).unwrap_or_else(|| format!("{head}{body}").into_bytes());
        let projected = crate::root::projected_body(&wrapped, std::str::from_utf8(&native)?)?;
        preserve_modules(body, &projected).map_err(|error| format!("{editor}: {name}: {error}"))?;
        inputs.extend(files);
        inputs.insert(path.to_owned(), native);
    }
    if inputs.is_empty() {
        return Err(format!("{editor}: no tracked host bridges").into());
    }
    check_coverage(editor, crate::delta::patch(editor)?, &inputs)?;
    Ok(inputs)
}

// Check the Rust tokens rather than counting occurrences of declarations in
// comments or strings. Private test modules count just like public API modules.
fn preserve_modules(stock: &str, projected: &str) -> Result<(), String> {
    use proc_macro2::{TokenStream, TokenTree};
    fn modules(source: &str) -> Result<std::collections::BTreeSet<String>, String> {
        let mut tokens = source.parse::<TokenStream>().map_err(|error| error.to_string())?.into_iter();
        let mut names = std::collections::BTreeSet::new();
        while let Some(token) = tokens.next() {
            if matches!(token, TokenTree::Ident(word) if word == "mod")
                && let Some(TokenTree::Ident(name)) = tokens.next()
            {
                names.insert(name.to_string());
            }
        }
        Ok(names)
    }
    let original = modules(stock)?;
    let current = modules(projected)?;
    if let Some(missing) = original.difference(&current).next() {
        return Err(format!("projection dropped native module {missing}"));
    }
    Ok(())
}

fn check_coverage(editor: &str, patch: &str, inputs: &Inputs) -> Result<(), String> {
    for section in crate::delta::sections(editor, patch)? {
        let (name, _) = section?;
        if !inputs.contains_key(Path::new(name)) {
            return Err(format!("{editor}: no tracked host bridge projects {name}"));
        }
    }
    Ok(())
}

#[test]
fn comments_and_strings_cannot_stand_in_for_native_test_modules() {
    let original = "#[cfg(test)] mod tests;";
    assert!(preserve_modules(original, "mod panel; #[cfg(test)] mod tests;").is_ok());
    assert!(preserve_modules(original, r#"const HELP: &str = "mod tests;"; // mod tests;"#).is_err());
}

#[test]
fn a_partial_application_is_not_a_successful_audit() {
    let patch = "diff --git a/engine/lib.rs b/engine/lib.rs\n\ndiff --git a/ui/lib.rs b/ui/lib.rs\n";
    let mut inputs = Inputs::from([(PathBuf::from("engine/lib.rs"), Vec::new())]);
    assert!(check_coverage("example", patch, &inputs).is_err_and(|e| e.contains("ui/lib.rs")));
    inputs.insert(PathBuf::from("ui/lib.rs"), Vec::new());
    assert!(check_coverage("example", patch, &inputs).is_ok());
}
