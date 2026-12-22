//! A catalog made again under the same version is read again. A test program
//! of its own: the loaded catalog is the process's.

use logix_engine::catalog;
use std::path::Path;

#[test]
fn a_catalog_made_again_under_the_same_version_is_read_again() {
    // A catalog folder with one board, as a release's package has it.
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalog");
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path();
    for sub in ["boards", "fpgas"] {
        std::fs::create_dir(to.join(sub)).unwrap();
        for file in std::fs::read_dir(from.join(sub)).unwrap() {
            let file = file.unwrap();
            if sub == "fpgas" || file.file_name() == "soan-papdi-mini.json" {
                std::fs::copy(file.path(), to.join(sub).join(file.file_name())).unwrap();
            }
        }
    }
    let args = || {
        catalog::get().boards["soan-papdi-mini"].variants[0]
            .args
            .clone()
    };
    catalog::load(to, "2026-12-21", Some("aa"), false).unwrap();
    let first = args();

    // Made again the same day: same version, same folder, another file.
    let board = to.join("boards/soan-papdi-mini.json");
    let text = std::fs::read_to_string(&board).unwrap();
    let changed = text.replace("${BITSTREAM}", "${BITSTREAM} --made-again");
    assert_ne!(text, changed);
    std::fs::write(&board, changed).unwrap();

    // The same file: nothing to read.
    catalog::load(to, "2026-12-21", Some("aa"), false).unwrap();
    assert_eq!(args(), first);
    catalog::load(to, "2026-12-21", Some("bb"), false).unwrap();
    assert_ne!(args(), first);
    assert!(format!("{:?}", args()).contains("--made-again"));
}
