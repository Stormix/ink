use std::{env, fs, path::PathBuf};

fn main() {
    let path = "../../THIRD-PARTY-NOTICES.md";
    println!("cargo:rerun-if-changed={path}");
    let notices = fs::read_to_string(path).unwrap().replace("\r\n", "\n");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    for name in ["Lucide", "Phosphor", "Material Symbols Rounded"] {
        let start = format!("### {name}\n\n```text\n");
        let text = notices
            .split_once(&start)
            .and_then(|(_, rest)| rest.split_once("\n```"))
            .map(|(text, _)| text)
            .filter(|text| !text.trim().is_empty())
            .unwrap_or_else(|| panic!("Missing {name} notice in {path}"));
        fs::write(out.join(name), text).unwrap();
    }
}
