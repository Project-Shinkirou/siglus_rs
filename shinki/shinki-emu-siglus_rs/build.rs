use shinki_emu_build::{BuildAsset, CoreBuildManifest, write_core_build_manifest};
use std::{env, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=build.rs");
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").ok_or("missing CARGO_MANIFEST_DIR")?)
        .join("../..")
        .canonicalize()?;
    let mut manifest = CoreBuildManifest::new("siglus_rs", "rust-cdylib")?;
    if manifest.target.ends_with("-apple-darwin") {
        println!("cargo:rustc-cdylib-link-arg=-Wl,-install_name,@rpath/libshinki_emu_siglus_rs.dylib");
    } else if manifest.target.contains("-apple-ios") {
        println!("cargo:rustc-cdylib-link-arg=-Wl,-install_name,@rpath/siglus_rs.framework/siglus_rs");
    }
    for path in [
        "LICENSE-MPL-2.0",
        "shinki/THIRD_PARTY_NOTICES.md",
        "shinki/MODIFICATIONS.md",
        "shinki/licenses/kira/LICENSE-MIT",
        "shinki/licenses/kira/LICENSE-APACHE",
        "vendor/eluna_rs/LICENSE-MPL-2.0",
        "crates/na_mpeg2_decoder/LICENSE-LGPL-2.1",
        "crates/na_mpeg2_decoder/NOTICE.md",
        "crates/na_wmv_player/LICENSE-LGPL-2.1",
        "crates/na_wmv_player/NOTICE.md",
        "crates/theora-rs/COPYING",
        "crates/theora-rs/NOTICE.md",
        "crates/siglus_scene_vm/assets/font-fallback/OFL-NotoSansSC.txt",
    ] {
        manifest.licenses.push(BuildAsset {
            source: root.join(path),
            dest: format!("licenses/siglus_rs/{path}"),
        });
    }
    write_core_build_manifest(&manifest)?;
    Ok(())
}
