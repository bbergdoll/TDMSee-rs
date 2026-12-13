//! Embeds the app icon in the Windows executable. Does nothing on other systems,
//! where the icon comes from the app bundle or the package.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=assets/windows/tdmsee.rc");
        println!("cargo:rerun-if-changed=assets/windows/tdmsee.ico");
        embed_resource::compile("assets/windows/tdmsee.rc", embed_resource::NONE)
            .manifest_required()
            .expect("could not embed the Windows icon");
    }
}
