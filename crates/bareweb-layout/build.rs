use std::env;
use std::path::PathBuf;

fn main() {
    println!("cargo:rustc-link-lib=z");

    if env::var("CARGO_FEATURE_VISUAL").is_err() {
        return;
    }

    println!("cargo:rerun-if-changed=c/visual.c");
    println!("cargo:rerun-if-env-changed=HOMEBREW_PREFIX");
    println!("cargo:rerun-if-env-changed=BAREWEB_DISABLE_WEBP");

    let include_dirs = include_dirs();
    let lib_dirs = lib_dirs();
    for dir in &include_dirs {
        for header in [
            "fontconfig/fontconfig.h",
            "ft2build.h",
            "png.h",
            "jpeglib.h",
            "webp/decode.h",
        ] {
            println!("cargo:rerun-if-changed={}", dir.join(header).display());
        }
    }
    for dir in &lib_dirs {
        for lib in ["freetype", "fontconfig", "png", "jpeg", "webp"] {
            for ext in ["dylib", "a"] {
                println!(
                    "cargo:rerun-if-changed={}",
                    dir.join(format!("lib{lib}.{ext}")).display()
                );
            }
        }
    }
    let have_webp = webp_available(&include_dirs, &lib_dirs);

    cc_compile(&include_dirs, have_webp);
    for dir in &lib_dirs {
        println!("cargo:rustc-link-search=native={}", dir.display());
    }
    println!("cargo:rustc-link-lib=freetype");
    println!("cargo:rustc-link-lib=fontconfig");
    println!("cargo:rustc-link-lib=png");
    println!("cargo:rustc-link-lib=jpeg");
    if have_webp {
        println!("cargo:rustc-cfg=have_webp");
        println!("cargo:rustc-link-lib=webp");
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

fn include_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![
        PathBuf::from("/usr/include"),
        PathBuf::from("/usr/include/freetype2"),
    ];
    for prefix in homebrew_prefixes() {
        dirs.push(prefix.join("include"));
        dirs.push(prefix.join("include/freetype2"));
        for keg in ["freetype", "fontconfig", "libpng", "jpeg-turbo", "jpeg", "webp"] {
            let opt = prefix.join("opt").join(keg);
            dirs.push(opt.join("include"));
            dirs.push(opt.join("include/freetype2"));
        }
    }
    dedup_existing(dirs)
}

fn lib_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![PathBuf::from("/usr/lib")];
    for prefix in homebrew_prefixes() {
        dirs.push(prefix.join("lib"));
        for keg in ["freetype", "fontconfig", "libpng", "jpeg-turbo", "jpeg", "webp"] {
            dirs.push(prefix.join("opt").join(keg).join("lib"));
        }
    }
    dedup_existing(dirs)
}

fn dedup_existing(dirs: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for dir in dirs {
        if dir.is_dir() && !out.contains(&dir) {
            out.push(dir);
        }
    }
    out
}

fn webp_available(include_dirs: &[PathBuf], lib_dirs: &[PathBuf]) -> bool {
    if env::var("BAREWEB_DISABLE_WEBP").ok().as_deref() == Some("1") {
        return false;
    }
    let cc = env::var("CC").unwrap_or_else(|_| "cc".into());
    let out_dir = env::var("OUT_DIR").unwrap_or_else(|_| ".".into());
    let probe = format!("{}/webp_probe.c", out_dir);
    let obj = format!("{}/webp_probe.o", out_dir);
    if std::fs::write(&probe, "#include <webp/decode.h>\nint main(void){return 0;}\n").is_err() {
        return false;
    }
    let mut compile = std::process::Command::new(&cc);
    compile.args(["-c", &probe, "-o", &obj]);
    for dir in include_dirs {
        compile.arg("-I").arg(dir);
    }
    let compiled = compile
        .output()
        .map(|out| out.status.success())
        .unwrap_or(false);
    if !compiled {
        return false;
    }
    // Confirm the linker can find libwebp without failing the real build.
    let bin = format!("{}/webp_probe", out_dir);
    let mut link = std::process::Command::new(&cc);
    link.args([&obj, "-o", &bin, "-lwebp"]);
    for dir in lib_dirs {
        link.arg("-L").arg(dir);
    }
    link.output()
        .map(|out| out.status.success())
        .unwrap_or(false)
}

fn cc_compile(include_dirs: &[PathBuf], have_webp: bool) {
    let out_dir = env::var("OUT_DIR").expect("OUT_DIR");
    let obj = format!("{}/visual.o", out_dir);
    let mut cmd = std::process::Command::new(env::var("CC").unwrap_or_else(|_| "cc".into()));
    cmd.args([
        "-c",
        "c/visual.c",
        "-o",
        &obj,
        "-O2",
        "-fPIC",
        "-Wall",
        "-Wextra",
        "-Werror",
    ]);
    for dir in include_dirs {
        cmd.arg("-I").arg(dir);
    }
    if have_webp {
        cmd.arg("-DBW_HAVE_WEBP");
    }
    if let Ok(extra) = std::env::var("CFLAGS") {
        for flag in extra.split_whitespace() {
            cmd.arg(flag);
        }
    }
    let status = cmd.status().expect("failed to invoke C compiler");
    if !status.success() {
        panic!("failed to compile c/visual.c for --features visual");
    }

    let lib = format!("{}/libbareweb_visual.a", out_dir);
    let ar = std::env::var("AR").unwrap_or_else(|_| "ar".into());
    let status = std::process::Command::new(ar)
        .args(["crs", &lib, &obj])
        .status()
        .expect("failed to invoke ar");
    if !status.success() {
        panic!("failed to archive libbareweb_visual.a");
    }
    println!("cargo:rustc-link-search=native={}", out_dir);
    println!("cargo:rustc-link-lib=static=bareweb_visual");
}
