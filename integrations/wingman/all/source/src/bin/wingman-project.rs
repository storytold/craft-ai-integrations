//! Emit the enabled source inputs for a maintainer's consolidation audit; never modify the editor.
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::PathBuf,
    process::Command,
};

#[path = "../root.rs"]
mod root;
pub(crate) use root::{CLOSE, OPEN, unwrap_root};
#[path = "../delta.rs"]
mod delta;

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let editor = args.next().ok_or("usage: wingman-project EDITOR CHECKOUT")?.into_string().map_err(|_| "invalid editor name")?;
    let workspace = PathBuf::from(args.next().ok_or("missing checkout")?).canonicalize()?;
    if args.next().is_some() {
        return Err("unexpected argument".into());
    }
    let tracked = Command::new("git").current_dir(&workspace).args(["ls-files", "-z", "--", "*.rs"]).output()?;
    if !tracked.status.success() {
        return Err("cannot enumerate tracked Rust sources".into());
    }
    let mut files = BTreeMap::new();
    for name in std::str::from_utf8(&tracked.stdout)?.split_terminator('\0') {
        let file = workspace.join(name);
        if !file.is_file() {
            continue;
        }
        let source = fs::read_to_string(&file)?;
        if !source.lines().any(|line| line == OPEN) {
            continue;
        }
        let package = file.ancestors().skip(1).take_while(|p| *p != workspace).find(|p| p.join("Cargo.toml").is_file()).ok_or("missing package")?;
        files.extend(delta::apply(&editor, &workspace, package.strip_prefix(&workspace)?, std::path::Path::new(name))?);
        let native = match files.get(std::path::Path::new(name)) {
            Some(bytes) => std::str::from_utf8(bytes)?.to_owned(),
            None => {
                let (head, body) = unwrap_root(&source)?;
                format!("{head}{body}")
            }
        };
        root::projected_body(&source, &native)?;
        files.insert(PathBuf::from(name), native.into_bytes());
    }
    let mut out = io::stdout().lock();
    for (path, bytes) in files {
        writeln!(out, "{}\t{}", path.to_str().ok_or("non-UTF8 path")?.replace('\\', "/"), bytes.len())?;
        out.write_all(&bytes)?;
        out.write_all(b"\n")?;
    }
    Ok(())
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            std::process::ExitCode::FAILURE
        }
    }
}
