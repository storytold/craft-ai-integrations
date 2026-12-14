use super::*;

struct Fixture(PathBuf);
impl Fixture {
    fn new(tag: &str) -> io::Result<Self> {
        for i in 0u32.. {
            let path = Path::new(env!("OUT_DIR")).join(format!("{tag}-{}-{i}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::other("fixture IDs exhausted"))
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn native_sources_can_include_hidden_inputs_without_copying_checkout_state() -> io::Result<()> {
    let tmp = Fixture::new("hidden")?;
    let rel = Path::new("apps/demo/src");
    let src = tmp.0.join(rel);
    fs::create_dir_all(&src)?;
    for dir in [".git", ".private-dir", "target", "node_modules"] {
        fs::create_dir(src.join(dir))?;
    }
    for name in [".build-label", ".relative-label", ".other", ".inner", ".deep", ".secret", ".env", ".env.local", ".not-read"] {
        fs::write(src.join(name), b"fixture")?;
    }
    fs::write(src.join(".module.rs"), r#"const BYTES: &[u8] = include_bytes!(".inner");"#)?;
    fs::write(src.join(".forwarded"), r#"const LABEL: &str = include_str!(".deep");"#)?;
    fs::write(src.join(".loader"), r#"include!(".forwarded");"#)?;
    fs::write(src.join(".macro-body"), r#"const INCLUDED: &str = include_str!(".macro-label");"#)?;
    fs::write(src.join(".macro-label"), b"nested macro input")?;
    fs::write(src.join(".literal-rust"), r#"const TEXT: &str = include_str!(".secret");"#)?;
    fs::write(
        src.join("other.rs"),
        r#"macro_rules! lookup { ($p:literal) => { include_str!($p) } } const OTHER: &str = lookup!("./.other"); const LITERAL: &str = lookup!(".literal-rust");"#,
    )?;
    let root = rel.join("lib.rs");
    let contents = br##"
        const LABEL: &str = include_str!(r#".build-label"#);
        const RELATIVE_LABEL: &str = include_str!("../src/.relative-label");
        #[path=".module.rs"] mod more;
        // include_str!(".secret");
        const EXAMPLE: &str = r#"include_str!(".not-read")"#;
        const PRIVATE: &str = include_str!(".env.local");
        const FORWARDED_TEXT: &str = include_str!(".forwarded");
        include!(".loader");
        macro_rules! forward { ($p:literal) => { include!($p) } }
        forward!(".macro-body");
    "##;
    let changed = BTreeMap::from([(root, contents.to_vec())]);
    let mut entries = BTreeMap::new();
    layout(&tmp.0, rel, &changed, &BTreeSet::new(), &mut entries)?;
    let expected: BTreeSet<_> = [
        "lib.rs",
        "other.rs",
        ".build-label",
        ".relative-label",
        ".other",
        ".module.rs",
        ".inner",
        ".deep",
        ".loader",
        ".forwarded",
        ".macro-body",
        ".macro-label",
        ".literal-rust",
    ]
    .into_iter()
    .map(|s| rel.join(s))
    .collect();
    assert_eq!(entries.into_keys().collect::<BTreeSet<_>>(), expected);
    Ok(())
}

#[cfg(windows)]
#[test]
fn windows_projection_publishes_only_the_bytes_in_its_fingerprint() -> io::Result<()> {
    let tmp = Fixture::new("stamp")?;
    let from = tmp.0.join("source");
    let dest = tmp.0.join("published");
    fs::write(&from, b"AAAA")?;
    let modified = fs::metadata(&from)?.modified()?;
    let a = inputs::stamp(&from)?;
    inputs::publish(&from, &dest, &a)?;
    fs::write(&from, b"BBBB")?;
    fs::File::options().write(true).open(&from)?.set_modified(modified)?;
    assert_ne!(inputs::stamp(&from)?, a);
    assert!(inputs::publish(&from, &tmp.0.join("wrong"), &a).is_err());
    assert_eq!(fs::read(dest)?, b"AAAA");
    Ok(())
}
