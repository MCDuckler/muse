//! Windows: the icon put in the program (GPUI's window takes icon resource 1 from it).
fn main() {
    println!("cargo:rerun-if-changed=data/wetowl.rc");
    println!("cargo:rerun-if-changed=data/icons/wetowl.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("data/wetowl.rc", embed_resource::NONE).manifest_optional().unwrap();
    }
}
