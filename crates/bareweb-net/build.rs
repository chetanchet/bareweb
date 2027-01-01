use std::env;
use std::path::{Path, PathBuf};

fn main() {
    println!("cargo:rerun-if-env-changed=HOMEBREW_PREFIX");
    println!("cargo:rerun-if-env-changed=LIBRARY_PATH");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }

    let mut candidates: Vec<PathBuf> = Vec::new();
    for prefix in homebrew_prefixes() {
        candidates.push(prefix.join("lib"));
        for keg in [
            "openssl@4",
            "openssl@3",
            "openssl@3.6",
            "openssl@3.5",
            "openssl@3.4",
            "openssl@3.3",
            "openssl@3.2",
            "openssl@3.1",
            "openssl@1.1",
            "openssl",
            "brotli",
        ] {
            candidates.push(prefix.join("opt").join(keg).join("lib"));
        }
    }
    if let Ok(paths) = env::var("LIBRARY_PATH") {
        candidates.extend(env::split_paths(&paths));
    }

    let mut emitted: Vec<PathBuf> = Vec::new();
    for lib in ["ssl", "crypto", "brotlidec", "brotlienc"] {
        for dir in candidates.iter().filter(|dir| dir.is_dir()) {
            for ext in ["dylib", "a"] {
                println!(
                    "cargo:rerun-if-changed={}",
                    dir.join(format!("lib{lib}.{ext}")).display()
                );
            }
        }
        match candidates.iter().find(|dir| has_library(dir, lib)) {
            Some(dir) => {
                if !emitted.contains(dir) {
                    println!("cargo:rustc-link-search=native={}", dir.display());
                    emitted.push(dir.clone());
                }
            }
            None => println!(
                "cargo:warning=could not find lib{lib} on macOS; install it with `brew install openssl@3 brotli`"
            ),
        }
    }
}

fn homebrew_prefixes() -> Vec<PathBuf> {
    let mut prefixes = Vec::new();
    if let Ok(prefix) = env::var("HOMEBREW_PREFIX") {
        if !prefix.is_empty() {
            prefixes.push(PathBuf::from(prefix));
        }
    }
    for prefix in ["/opt/homebrew", "/usr/local"] {
        let path = PathBuf::from(prefix);
        if path.is_dir() && !prefixes.contains(&path) {
            prefixes.push(path);
        }
    }
    prefixes
}

fn has_library(dir: &Path, name: &str) -> bool {
    ["dylib", "a"]
        .iter()
        .any(|ext| dir.join(format!("lib{name}.{ext}")).exists())
}
