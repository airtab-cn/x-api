fn main() {
    for name in [
        "XAPI_REPOSITORY",
        "XAPI_UPDATE_ENDPOINT",
        "XAPI_UPDATE_PUBLIC_KEY",
        "XAPI_STORAGE_TEST_NAMESPACE",
    ] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        for library in ["Crypt32", "Advapi32", "Ws2_32", "Bcrypt", "User32"] {
            println!("cargo:rustc-link-lib={library}");
        }
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=src/mac_storage.m");
        cc::Build::new()
            .file("src/mac_storage.m")
            .flag("-fobjc-arc")
            .flag("-mmacosx-version-min=13.0")
            .compile("xapi_mac_storage");
    }
    tauri_build::build();
}
