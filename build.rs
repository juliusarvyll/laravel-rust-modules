use std::fs;
use std::path::{Path, PathBuf};

// Embeds every file under `stubs/` so generators work from the compiled binary alone.
fn main() {
    println!("cargo::rerun-if-changed=stubs");

    let root = Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("stubs");
    let mut stubs = Vec::new();
    collect(&root, &mut stubs);
    stubs.sort();

    let entries: String = stubs
        .iter()
        .map(|path| {
            let name = path
                .strip_prefix(&root)
                .unwrap()
                .with_extension("")
                .to_string_lossy()
                .replace('\\', "/");
            format!("    ({name:?}, include_str!({:?})),\n", path.display().to_string())
        })
        .collect();

    let out = Path::new(&std::env::var("OUT_DIR").unwrap()).join("stubs.rs");
    fs::write(out, format!("pub const STUBS: &[(&str, &str)] = &[\n{entries}];\n")).unwrap();
}

fn collect(dir: &Path, stubs: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect(&path, stubs);
        } else if path.extension().is_some_and(|extension| extension == "stub") {
            stubs.push(path);
        }
    }
}
