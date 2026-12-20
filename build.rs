//! Rebuilds the crate when a file in skills/ changes, is added or is removed.
//! `include_dir!` embeds the folder, but Cargo does not see a new file in it
//! on its own.

fn main() {
    println!("cargo::rerun-if-changed=skills");
}
