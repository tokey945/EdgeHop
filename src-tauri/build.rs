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
        cc::Build::new()
            .file("native/permissions.m")
            .file("native/activity.m")
            .flag("-fobjc-arc")
            .compile("km_permissions");
        println!("cargo:rerun-if-changed=native/permissions.m");
        println!("cargo:rerun-if-changed=native/activity.m");
        cc::Build::new()
            .file("native/clipboard.m")
            .compile("km_clipboard");
        println!("cargo:rerun-if-changed=native/clipboard.m");
        println!("cargo:rustc-link-lib=framework=AppKit");
        println!("cargo:rustc-link-lib=framework=ApplicationServices");
        println!("cargo:rustc-link-lib=framework=CoreFoundation");
    } else {
        println!("cargo:rustc-link-lib=user32");
    }
    tauri_build::build()
}
