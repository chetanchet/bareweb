use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let vendor_dir = manifest_dir.join("../../vendor/quickjs-ng");
    let shim_c = manifest_dir.join("c/shim.c");
    let bootstrap_compiler_c = manifest_dir.join("c/compile_bootstrap.c");
    let bootstrap_js = manifest_dir.join("src/bootstrap.js");

    let cc = env::var("CC").unwrap_or_else(|_| "cc".to_string());
    let ar = env::var("AR").unwrap_or_else(|_| "ar".to_string());

    let qjs_sources = ["quickjs.c", "libregexp.c", "libunicode.c", "dtoa.c"];

    println!("cargo:rerun-if-changed={}", shim_c.display());
    println!("cargo:rerun-if-changed={}", bootstrap_compiler_c.display());
    println!("cargo:rerun-if-changed={}", bootstrap_js.display());
    println!(
        "cargo:rerun-if-changed={}",
        vendor_dir.join("quickjs.h").display()
    );

    let mut objects: Vec<PathBuf> = Vec::with_capacity(qjs_sources.len() + 1);

    for name in &qjs_sources {
        let src = vendor_dir.join(name);
        println!("cargo:rerun-if-changed={}", src.display());
        let obj = out_dir.join(format!("{}.o", name.trim_end_matches(".c")));
        compile_c(&cc, &src, &obj, &vendor_dir, true);
        objects.push(obj);
    }

    let shim_obj = out_dir.join("bareweb_qjs_shim.o");
    compile_c(&cc, &shim_c, &shim_obj, &vendor_dir, false);
    objects.push(shim_obj);

    let archive = out_dir.join("libbareweb_qjs.a");
    if archive.exists() {
        let _ = std::fs::remove_file(&archive);
    }

    let mut ar_cmd = Command::new(&ar);
    ar_cmd.arg("rcs").arg(&archive);
    for obj in &objects {
        ar_cmd.arg(obj);
    }
    let status = ar_cmd.status().expect("failed to invoke ar");
    assert!(status.success(), "ar failed to create libbareweb_qjs.a");

    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static=bareweb_qjs");
    println!("cargo:rustc-link-lib=m");
    println!("cargo:rustc-link-lib=pthread");

    let helper = out_dir.join("compile_bootstrap");
    let mut helper_cmd = Command::new(&cc);
    helper_cmd
        .arg("-O2")
        .arg("-D_GNU_SOURCE")
        .arg("-I")
        .arg(&vendor_dir)
        .arg(&bootstrap_compiler_c)
        .arg(&archive)
        .arg("-lm")
        .arg("-lpthread")
        .arg("-o")
        .arg(&helper);
    let helper_out = helper_cmd.output().expect("failed to compile bootstrap helper");
    if !helper_out.status.success() {
        panic!(
            "compile_bootstrap helper failed:\n{}",
            String::from_utf8_lossy(&helper_out.stderr)
        );
    }
    let bc_path = out_dir.join("bootstrap.bc");
    let status = Command::new(&helper)
        .arg(&bootstrap_js)
        .arg(&bc_path)
        .status()
        .expect("failed to run compile_bootstrap");
    assert!(status.success(), "failed to compile bootstrap.js to bytecode");
}

fn is_up_to_date(src: &Path, obj: &Path) -> bool {
    let (Ok(sm), Ok(om)) = (std::fs::metadata(src), std::fs::metadata(obj)) else {
        return false;
    };
    let (Ok(st), Ok(ot)) = (sm.modified(), om.modified()) else {
        return false;
    };
    ot >= st
}

fn compile_c(cc: &str, src: &Path, obj: &Path, include_dir: &Path, suppress_warnings: bool) {
    if suppress_warnings && is_up_to_date(src, obj) {
        return;
    }
    let mut cmd = Command::new(cc);
    cmd.arg("-O2")
        .arg("-fPIC")
        .arg("-D_GNU_SOURCE")
        .arg("-I")
        .arg(include_dir)
        .arg("-c")
        .arg(src)
        .arg("-o")
        .arg(obj);
    if suppress_warnings {
        cmd.arg("-w");
    } else {
        cmd.arg("-Wall").arg("-Wextra").arg("-Werror");
    }
    let output = cmd.output().expect("failed to invoke C compiler");
    if !output.status.success() {
        panic!(
            "C compilation failed for {}:\nstdout:\n{}\nstderr:\n{}",
            src.display(),
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
