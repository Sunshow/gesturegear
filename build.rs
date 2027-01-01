fn main() {
    println!("cargo:rerun-if-changed=src/macos_bridge.m");
    #[cfg(target_os = "macos")]
    {
        if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
            cc::Build::new()
                .file("src/macos_bridge.m")
                .flag("-fobjc-arc")
                .flag("-Wno-deprecated-declarations")
                .compile("gesturegear_macos_bridge");

            println!("cargo:rustc-link-lib=framework=AppKit");
            println!("cargo:rustc-link-lib=framework=Carbon");
            println!("cargo:rustc-link-lib=framework=Foundation");
            println!("cargo:rustc-link-lib=framework=CoreGraphics");
            println!("cargo:rustc-link-lib=framework=ApplicationServices");
            println!("cargo:rustc-link-lib=framework=QuartzCore");
            println!("cargo:rustc-link-lib=framework=ServiceManagement");
        }
    }
}
