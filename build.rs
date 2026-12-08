use std::path::Path;

fn main() {
    println!("cargo::rustc-check-cfg=cfg(armv6m)");
    println!("cargo::rustc-check-cfg=cfg(armv7m)");
    println!("cargo::rustc-check-cfg=cfg(armv8m_base)");
    println!("cargo::rustc-check-cfg=cfg(armv8m_main)");

    let target = std::env::var("TARGET").unwrap();
    println!("cargo::rerun-if-env-changed=TARGET");
    if target.starts_with("thumbv6m") {
        println!("cargo::rustc-cfg=armv6m");
    } else if target.starts_with("thumbv7m") || target.starts_with("thumbv7em") {
        println!("cargo::rustc-cfg=armv7m");
    } else if target.starts_with("thumbv8m.base") {
        println!("cargo::rustc-cfg=armv8m_base");
    } else if target.starts_with("thumbv8m.main") {
        println!("cargo::rustc-cfg=armv8m_main");
    }

    // It's surprisingly hard to get the package version as a _byte string_ at
    // compile time, so, we'll do it the hard way.
    let version = std::env::var("CARGO_PKG_VERSION").unwrap();
    let n = version.len();
    let versionfile = format!("
        #[cfg_attr(target_os = \"none\", link_section = \".hubris_abi_version\")]
        #[used]
        static HUBRIS_API_VERSION: [u8; {n}+1] = *b\"{version}\0\";
        ");
    let outdir = std::env::var("OUT_DIR").unwrap();
    std::fs::write(
        Path::new(&outdir).join("hubris_abi_version.rs"),
        versionfile,
    ).unwrap();
}
