//! Everything compiled into the server must be inside what the Dockerfile
//! copies into its build stage; otherwise `cargo test` passes here and the
//! image build fails. (`docs/` and `*.md` at the root are in .dockerignore.)

use std::fs;
use std::path::{Path, PathBuf};

/// The folders the Dockerfile's builder stage copies.
const IN_IMAGE: [&str; 4] = ["src", "templates", "migrations", "assets"];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("read dir").flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn compiled_in_files_are_in_the_image_build() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dockerfile = fs::read_to_string(root.join("Dockerfile")).expect("Dockerfile");
    for dir in IN_IMAGE {
        assert!(
            dockerfile.contains(&format!("COPY {dir} ./{dir}")),
            "the Dockerfile no longer copies {dir}"
        );
    }
    let mut files = Vec::new();
    rust_files(&root.join("src"), &mut files);
    let mut checked = 0;
    for file in files {
        let text = fs::read_to_string(&file).expect("read");
        for macro_name in ["include_str!(\"", "include_bytes!(\""] {
            for (at, _) in text.match_indices(macro_name) {
                let rest = &text[at + macro_name.len()..];
                let Some(end) = rest.find('"') else { continue };
                let target = file.parent().expect("parent").join(&rest[..end]);
                let target = target.canonicalize().unwrap_or(target);
                let relative = target.strip_prefix(root).unwrap_or(&target);
                let top = relative
                    .components()
                    .next()
                    .and_then(|c| c.as_os_str().to_str())
                    .unwrap_or("");
                assert!(
                    IN_IMAGE.contains(&top),
                    "{} includes {}, which the image build can't see",
                    file.display(),
                    relative.display()
                );
                checked += 1;
            }
        }
    }
    assert!(checked > 0);
}
