use std::path::Path;

fn main() {
    let icon = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../all/source/assets/artcraft-ai.ico");
    println!("cargo::rerun-if-changed={}", icon.display());
    println!("cargo::metadata=enabled=1");
    println!("cargo::metadata=icon={}", icon.display());
}
