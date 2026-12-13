use std::{env, fs, path::Path, process::Command};

pub fn embed(ico: &Path) {
    let dir = ico.parent().expect("icon output directory");
    // Keep paths to the build directory out of the resource script.
    let filename = ico.file_name().unwrap().to_str().unwrap();
    fs::write(dir.join("seere.rc"), format!("1 ICON \"{filename}\"\n"))
        .expect("write Windows icon resource script");

    let (tool, output, args) = if env::var("CARGO_CFG_TARGET_ENV").unwrap() == "msvc" {
        (
            "rc.exe".to_owned(),
            "seere.res",
            &["/nologo", "/fo", "seere.res", "seere.rc"][..],
        )
    } else {
        // LLVM windres selects the COFF machine from the executable's target prefix.
        let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap();
        (
            format!("{arch}-w64-mingw32-windres"),
            "seere.o",
            &["-O", "coff", "seere.rc", "seere.o"][..],
        )
    };
    let status = Command::new(&tool)
        .current_dir(dir)
        .args(args)
        .status()
        .unwrap_or_else(|err| panic!("could not run {tool} to embed the Windows icon: {err}"));
    assert!(status.success(), "{tool} failed with {status}");
    println!(
        "cargo:rustc-link-arg-bin=seere={}",
        dir.join(output).display()
    );
}
