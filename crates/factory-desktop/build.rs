use std::{env, fs, path::PathBuf};
fn main() {
    println!("cargo:rerun-if-changed=assets/icons");
    let mut arms = String::new();
    for entry in fs::read_dir("assets/icons").unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|ext| ext == "svg") {
            let name = path.file_stem().unwrap().to_str().unwrap();
            arms.push_str(&format!(
                "{name:?} => include_bytes!({:?}),\n",
                path.canonicalize().unwrap()
            ));
        }
    }
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("icons.rs"),
        format!("match path {{ {arms} _ => return Ok(None) }}"),
    )
    .unwrap();
}
