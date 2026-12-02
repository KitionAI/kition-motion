use std::{env, path::PathBuf};

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-env-changed=KITION_FONTS_DIR");
    let root = env::var_os("KITION_FONTS_DIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("../../../../kition-fonts"));
    let fonts = root.join("fonts").canonicalize()?;
    println!("cargo:rustc-env=MOTION_SHARED_FONTS={}", fonts.display());
    Ok(())
}
