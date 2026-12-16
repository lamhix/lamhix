//! Gives the Windows executable its icon.

fn main() {
    println!("cargo:rerun-if-changed=lamhix.rc");
    println!("cargo:rerun-if-changed=resources/lamhix.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("lamhix.rc", embed_resource::NONE)
            .manifest_optional()
            .expect("compiling the icon resource");
    }
}
