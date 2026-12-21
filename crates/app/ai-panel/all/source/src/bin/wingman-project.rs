//! Emit the enabled source inputs for a maintainer's consolidation audit; never modify the editor.
use std::{
    io::{self, Write},
    path::PathBuf,
};

#[path = "../audit.rs"]
mod audit;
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
    let files = audit::inputs(&editor, &workspace)?;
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
