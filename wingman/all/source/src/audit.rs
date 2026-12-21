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
        crate::root::projected_body(&wrapped, std::str::from_utf8(&native)?)?;
        inputs.extend(files);
        inputs.insert(path.to_owned(), native);
    }
    if inputs.is_empty() {
        return Err(format!("{editor}: no tracked host bridges").into());
    }
    check_coverage(editor, crate::delta::patch(editor)?, &inputs)?;
    Ok(inputs)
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
fn a_partial_application_is_not_a_successful_audit() {
    let patch = "diff --git a/engine/lib.rs b/engine/lib.rs\n\ndiff --git a/ui/lib.rs b/ui/lib.rs\n";
    let mut inputs = Inputs::from([(PathBuf::from("engine/lib.rs"), Vec::new())]);
    assert!(check_coverage("example", patch, &inputs).is_err_and(|e| e.contains("ui/lib.rs")));
    inputs.insert(PathBuf::from("ui/lib.rs"), Vec::new());
    assert!(check_coverage("example", patch, &inputs).is_ok());
}
