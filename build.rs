//! Every icon in `assets/icons` goes into the program, and on Windows its own too.
use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=assets/icons");
    // Asked of the computer that builds, for only Windows has the tool for it.
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=assets/desktop/berth.ico");
        embed_resource::compile("assets/desktop/berth.rc", embed_resource::NONE).manifest_optional().unwrap();
    }
    let dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("assets/icons");
    let mut files: Vec<PathBuf> = fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "svg"))
        .collect();
    files.sort();
    let mut code = String::from("pub static ICONS: &[(&str, &[u8])] = &[\n");
    for f in files {
        let name = f.file_name().unwrap().to_string_lossy();
        code.push_str(&format!("    (\"icons/{name}\", include_bytes!({:?})),\n", f.display().to_string()));
    }
    code.push_str("];\n");
    fs::write(PathBuf::from(env::var("OUT_DIR").unwrap()).join("icons.rs"), code).unwrap();
}
