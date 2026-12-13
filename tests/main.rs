use assert_cmd::cargo::cargo_bin_cmd;

#[test]
fn version_includes_commit_time() {
    let expected = concat!("gitvim ", env!("CARGO_PKG_VERSION"), " built on ", env!("BUILD_TIME"), "\n");
    for flag in ["-V", "--version"] {
        cargo_bin_cmd!("gitvim").arg(flag).assert().success().stdout(expected).stderr("");
    }
}

#[test]
fn requires_one_file() {
    cargo_bin_cmd!("gitvim").assert().code(2);
    cargo_bin_cmd!("gitvim").args(["one", "two"]).assert().code(2);
}

#[test]
fn reports_file_errors_to_git() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("COMMIT_EDITMSG");
    let output = cargo_bin_cmd!("gitvim").arg(&path).output().unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("COMMIT_EDITMSG"));
    assert!(!path.exists());
}
