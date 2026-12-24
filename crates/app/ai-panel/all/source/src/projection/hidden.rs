//! Keep explicit relative Rust inputs, not every hidden file in a developer's checkout.
use proc_macro2::{Delimiter, TokenStream, TokenTree};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
};

const INCLUDES: [&str; 3] = ["include", "include_bytes", "include_str"];

fn permitted(name: &OsString) -> bool {
    let name = name.to_string_lossy().to_ascii_lowercase();
    !name.starts_with(".git") && !name.starts_with(".env") && !matches!(name.as_str(), ".netrc" | ".npmrc" | ".pypirc" | ".credentials")
}

fn bang(t: &TokenTree) -> bool {
    matches!(t, TokenTree::Punct(p) if p.as_char() == '!')
}

fn includes_input(stream: TokenStream, rust: bool) -> bool {
    let tokens: Vec<_> = stream.into_iter().collect();
    tokens.windows(2).any(|p| {
        matches!(&p[0], TokenTree::Ident(name) if if rust { name == "include" } else { INCLUDES.contains(&name.to_string().as_str()) }) && bang(&p[1])
    }) || tokens.into_iter().any(|t| matches!(t, TokenTree::Group(g) if includes_input(g.stream(), rust)))
}

#[derive(Default)]
struct Refs {
    directory: PathBuf,
    scope: PathBuf,
    forwarding_macros: BTreeSet<String>,
    forwarding_rust: BTreeSet<String>,
    calls: BTreeMap<String, BTreeSet<PathBuf>>,
}

impl Refs {
    fn record(&mut self, caller: &str, token: &TokenTree, candidates: &BTreeSet<PathBuf>) {
        let TokenTree::Literal(lit) = token else { return };
        let literal = lit.to_string();
        let literal = literal.strip_prefix('r').map_or(literal.as_str(), |s| s.trim_matches('#'));
        let Some(value) = literal.strip_prefix('"').and_then(|s| s.strip_suffix('"')) else { return };
        let mut path = PathBuf::new();
        for component in self.directory.join(value).components() {
            match component {
                std::path::Component::CurDir => {}
                std::path::Component::Normal(part) => path.push(part),
                std::path::Component::ParentDir if path.pop() => {}
                _ => return,
            }
        }
        if let Ok(path) = path.strip_prefix(&self.scope)
            && let Some(path) = candidates.get(path)
        {
            self.calls.entry(caller.into()).or_default().insert(path.clone());
        }
    }

    fn scan(&mut self, stream: TokenStream, candidates: &BTreeSet<PathBuf>) {
        let tokens: Vec<_> = stream.into_iter().collect();
        for parts in tokens.windows(4) {
            if let [TokenTree::Ident(rule), b, TokenTree::Ident(alias), TokenTree::Group(body)] = parts
                && rule == "macro_rules"
                && bang(b)
                && includes_input(body.stream(), false)
            {
                self.forwarding_macros.insert(alias.to_string());
                if includes_input(body.stream(), true) {
                    self.forwarding_rust.insert(alias.to_string());
                }
            }
        }
        for parts in tokens.windows(3) {
            if let [TokenTree::Ident(name), b, TokenTree::Group(args)] = parts
                && bang(b)
            {
                for arg in args.stream() {
                    self.record(&name.to_string(), &arg, candidates);
                }
            }
        }
        for parts in tokens.windows(2) {
            if let [TokenTree::Punct(hash), TokenTree::Group(attr)] = parts
                && hash.as_char() == '#'
                && attr.delimiter() == Delimiter::Bracket
            {
                let tokens: Vec<_> = attr.stream().into_iter().collect();
                if let [TokenTree::Ident(key), TokenTree::Punct(eq), file] = &tokens[..]
                    && key == "path"
                    && eq.as_char() == '='
                {
                    self.record("include", file, candidates);
                }
            }
        }
        for token in tokens {
            if let TokenTree::Group(g) = token {
                self.scan(g.stream(), candidates);
            }
        }
    }
}

pub(super) fn referenced(
    workspace: &Path,
    rel: &Path,
    names: &BTreeSet<PathBuf>,
    changed: &BTreeMap<PathBuf, Vec<u8>>,
    hidden: Vec<OsString>,
) -> io::Result<BTreeSet<PathBuf>> {
    let candidates: BTreeSet<PathBuf> = hidden.into_iter().filter(permitted).map(Into::into).collect();
    let mut included = BTreeSet::new();
    if candidates.is_empty() {
        return Ok(included);
    }
    let mut scan: BTreeSet<_> = names
        .iter()
        .chain(changed.keys().filter(|p| p.parent() == Some(rel)))
        .filter(|p| p.extension().is_some_and(|e| e == "rs"))
        .cloned()
        .collect();
    let mut refs = Refs { scope: rel.to_path_buf(), ..Default::default() };
    let mut scanned = BTreeSet::new();
    while !scan.is_empty() {
        for file in std::mem::take(&mut scan) {
            if !scanned.insert(file.clone()) {
                continue;
            }
            let disk;
            let bytes = if let Some(edited) = changed.get(&file) {
                edited
            } else {
                if !workspace.join(&file).is_file() {
                    continue;
                }
                disk = fs::read(workspace.join(&file))?;
                &disk
            };
            if let Some(tokens) = std::str::from_utf8(bytes).ok().and_then(|s| s.parse().ok()) {
                refs.directory = file.parent().unwrap_or(rel).to_path_buf();
                refs.scan(tokens, &candidates);
            }
        }
        for name in INCLUDES.into_iter().chain(refs.forwarding_macros.iter().map(String::as_str)) {
            for path in refs.calls.get(name).into_iter().flatten() {
                let path = rel.join(path);
                included.insert(path.clone());
                if !scanned.contains(&path)
                    && (name == "include" || refs.forwarding_rust.contains(name) || path.extension().is_some_and(|e| e == "rs"))
                {
                    scan.insert(path);
                }
            }
        }
    }
    Ok(included)
}
