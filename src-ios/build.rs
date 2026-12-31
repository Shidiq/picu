fn main() {
    // The Simulator reads entitlements from the binary itself, and without them there is no Keychain.
    println!("cargo:rerun-if-changed=Simulator.entitlements");
    if std::env::var("TARGET").is_ok_and(|target| target.ends_with("ios-sim")) {
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/Simulator.entitlements");
        println!("cargo:rustc-link-arg-bins=-Wl,-sectcreate,__TEXT,__entitlements,{file}");
    }
    tauri_build::build()
}
