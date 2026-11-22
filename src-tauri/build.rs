fn main() {
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap();
    let file = match os.as_str() {
        "windows" => "native/windows.c",
        "macos" => "native/mac.c",
        _ => panic!("KMShare requires Windows or macOS"),
    };
    println!("cargo:rerun-if-changed={file}");
    println!("cargo:rerun-if-changed=native/input.h");
    cc::Build::new().file(file).compile("km_input");
    if os == "macos" {
        println!("cargo:rustc-link-lib=framework=ApplicationServices");
        println!("cargo:rustc-link-lib=framework=CoreFoundation");
    } else {
        println!("cargo:rustc-link-lib=user32");
    }
    tauri_build::build()
}
