#[cfg(unix)]
#[test]
fn non_utf8_arg_does_not_panic() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    use std::process::Command;

    let output = Command::new(env!("CARGO_BIN_EXE_awsr"))
        .arg("s3")
        .arg("ls")
        .arg(OsStr::from_bytes(b"\xff"))
        .output()
        .expect("spawn awsr");

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_ne!(
        output.status.code(),
        Some(101),
        "awsr panicked on non-UTF-8 arg: {stderr}"
    );
    assert_eq!(
        output.status.code(),
        Some(255),
        "expected exit code 255, got {:?}: {stderr}",
        output.status.code()
    );
    assert!(
        !stderr.contains("panicked"),
        "stderr unexpectedly contains panic output: {stderr}"
    );
    assert!(
        stderr.contains("awsr: [ERROR]:"),
        "expected awsr error message on stderr: {stderr}"
    );
}
