// The vendored reader that turns a copied `text/uri-list` into files, on Wayland and X11.
#[path = "../vendor/gpui-linux/src/linux/file_list.rs"]
mod file_list;

use std::path::PathBuf;

#[test]
fn file_lists_name_local_files_only() {
    assert_eq!(
        file_list::paths(b"# copied\r\nfile:///tmp/a%20b.md\r\nfile:///tmp/c\r\n"),
        vec![PathBuf::from("/tmp/a b.md"), PathBuf::from("/tmp/c")]
    );
    assert!(file_list::paths(b"https://example.com/\n").is_empty());
    assert!(file_list::paths(b"just words").is_empty());
    assert!(file_list::paths(b"\xff\xfe").is_empty());
}
