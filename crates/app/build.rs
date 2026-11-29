use std::{env, fs, path::Path, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=../../resources/ios/AppGroup.entitlements");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("ios") {
        return;
    }
    for extension in ["keyboard", "share"] {
        // Xcode app extension targets use the same Foundation startup entry.
        println!("cargo:rustc-link-arg-bin={extension}=-Wl,-e,_NSExtensionMain");
        println!("cargo:rustc-link-arg-bin={extension}=-fapplication-extension");
    }
    if env::var("CARGO_CFG_TARGET_ABI").as_deref() == Ok("sim") {
        let out_dir = env::var_os("OUT_DIR").expect("Cargo sets OUT_DIR");
        let out_dir = Path::new(&out_dir);
        for (bin, bundle) in [
            ("clip-history-app", "dev.cliphistory.rust"),
            ("keyboard", "dev.cliphistory.rust.keyboard"),
            ("share", "dev.cliphistory.rust.share"),
        ] {
            simulator_entitlements(out_dir, bin, bundle);
        }
    }
}

fn simulator_entitlements(out_dir: &Path, bin: &str, bundle: &str) {
    // CoreSimulator reads entitlements from Mach-O sections, as Xcode embeds them.
    let xml = out_dir.join(format!("{bin}-Simulated.xcent"));
    let der = xml.with_extension("xcent.der");
    let entitlements = include_str!("../../resources/ios/AppGroup.entitlements").replace(
        "</dict>",
        &format!("<key>application-identifier</key><string>FAKETEAMID.{bundle}</string></dict>"),
    );
    fs::write(&xml, entitlements).expect("write simulator entitlements");
    let status = Command::new("/usr/bin/derq")
        .args(["query", "-f", "xml", "-i"])
        .arg(&xml)
        .arg("-o")
        .arg(&der)
        .arg("--raw")
        .status()
        .expect("run derq");
    assert!(status.success(), "encode simulator entitlements");
    println!(
        "cargo:rustc-link-arg-bin={bin}=-Wl,-sectcreate,__TEXT,__entitlements,{}",
        xml.display()
    );
    println!(
        "cargo:rustc-link-arg-bin={bin}=-Wl,-sectcreate,__TEXT,__ents_der,{}",
        der.display()
    );
}
