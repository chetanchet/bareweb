fn main() {
    println!("cargo:rustc-link-lib=z");

    if std::env::var("CARGO_FEATURE_VISUAL").is_err() {
        return;
    }

    println!("cargo:rerun-if-changed=c/visual.c");
    cc_compile();
    println!("cargo:rustc-link-lib=freetype");
    println!("cargo:rustc-link-lib=fontconfig");
    println!("cargo:rustc-link-lib=png");
    println!("cargo:rustc-link-lib=jpeg");
}

fn cc_compile() {
    let out_dir = std::env::var("OUT_DIR").expect("OUT_DIR");
    let obj = format!("{}/visual.o", out_dir);
    let mut cmd = std::process::Command::new(std::env::var("CC").unwrap_or_else(|_| "cc".into()));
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
        "-I/usr/include/freetype2",
    ]);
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
