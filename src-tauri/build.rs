fn main() {
    for name in [
        "XAPI_REPOSITORY",
        "XAPI_UPDATE_ENDPOINT",
        "XAPI_UPDATE_PUBLIC_KEY",
    ] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        for library in ["Crypt32", "Advapi32", "Ws2_32", "Bcrypt", "User32"] {
            println!("cargo:rustc-link-lib={library}");
        }
    }
    tauri_build::build();
}
