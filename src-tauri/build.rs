fn main() {
    println!("cargo:rerun-if-changed=icons");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=target/mirror-ffmpeg/install/build-key");
        if cfg!(feature = "native-mirror") {
            let runtime = std::process::Command::new("xcrun")
                .args(["--sdk", "macosx", "clang", "--print-runtime-dir"])
                .output()
                .expect("无法定位 Xcode 的 Clang 运行库");
            assert!(runtime.status.success(), "无法定位 Xcode 的 Clang 运行库");
            let directory = std::str::from_utf8(&runtime.stdout).expect("Clang 运行库路径无效");
            let library = std::path::Path::new(directory.trim()).join("libclang_rt.osx.a");
            assert!(library.is_file(), "缺少 {}", library.display());
            // Static SDL uses Clang availability checks even when rustc links without default libs.
            println!(
                "cargo:rustc-link-arg-bin=rscrcpy-mirror={}",
                library.display()
            );
            if std::env::var("PROFILE").as_deref() == Ok("debug") {
                // Cargo runs unit test binaries from an extra `deps` directory.
                println!("cargo:rustc-link-arg-bin=rscrcpy-mirror=-Wl,-rpath,@executable_path/../../Frameworks");
            }
        }
    }
    tauri_build::build()
}
