//! The environment, stdout, and output files the CLI is given by the
//! process that starts it. Expected values come from the reference AWS CLI
//! run the same way.
#![cfg(unix)]

use std::ffi::OsStr;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::os::unix::ffi::OsStrExt;
use std::process::{Command, Output, Stdio};

fn awsr(home: &std::path::Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_awsr"));
    command
        .env_clear()
        .env("HOME", home)
        .env("AWS_ACCESS_KEY_ID", "AK")
        .env("AWS_SECRET_ACCESS_KEY", "SK")
        .env("AWS_DEFAULT_REGION", "us-east-1")
        .env("AWS_EC2_METADATA_DISABLED", "true")
        .env("AWS_MAX_ATTEMPTS", "1");
    command
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// Answers one request on each connection with the next of `responses`.
fn serve(responses: Vec<String>) -> (String, std::thread::JoinHandle<()>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        for response in responses {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut buf = [0; 4096];
            while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = stream.read(&mut buf).unwrap();
                assert_ne!(n, 0);
                request.extend_from_slice(&buf[..n]);
            }
            stream.write_all(response.as_bytes()).unwrap();
        }
    });
    (endpoint, server)
}

#[test]
fn environment_variables_that_are_not_utf8() {
    let home = tempfile::tempdir().unwrap();
    for (name, value) in [(&b"OTHER"[..], &b"\xff"[..]), (b"\xffNAME", b"v")] {
        let output = awsr(home.path())
            .env(OsStr::from_bytes(name), OsStr::from_bytes(value))
            .args(["configure", "list"])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    }
    // The variable stays set: the default profile does not replace it.
    let output = awsr(home.path())
        .env("AWS_PROFILE", OsStr::from_bytes(b"\xff"))
        .args(["configure", "list"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(255));
    assert!(
        stderr(&output).contains("could not be found"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn stdout_without_a_reader() {
    let home = tempfile::tempdir().unwrap();
    for args in [
        &["--version"][..],
        &["dynamodb", "list-tables", "--generate-cli-skeleton"],
        &["configure", "list"],
    ] {
        let (reader, writer) = std::io::pipe().unwrap();
        drop(reader);
        let output = awsr(home.path())
            .args(args)
            .stdout(writer)
            .stderr(Stdio::piped())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(120), "{args:?}");
        assert_eq!(
            stderr(&output),
            "Exception ignored while flushing sys.stdout:\nBrokenPipeError: [Errno 32] Broken pipe\n",
            "{args:?}"
        );
    }
}

#[test]
fn streaming_output_to_a_missing_directory() {
    let (endpoint, server) = serve(vec![
        "HTTP/1.1 200 OK\r\nContent-Length: 1\r\nConnection: close\r\n\r\nx".into(),
    ]);
    let home = tempfile::tempdir().unwrap();
    let output = awsr(home.path())
        .args(["s3api", "get-object", "--bucket", "b", "--key", "k"])
        .args(["--endpoint-url", &endpoint, "/nonexistent/dir/out"])
        .output()
        .unwrap();
    server.join().unwrap();
    assert_eq!(output.status.code(), Some(255));
    assert_eq!(
        stderr(&output),
        "\nawsr: [ERROR]: [Errno 2] No such file or directory: '/nonexistent/dir/out'\n"
    );
}

/// A body smaller than the buffer of Python's stdout fails as the process
/// exits, and a larger one fails the transfer.
#[test]
fn s3_download_to_stdout_without_a_reader() {
    for (size, code, expected) in [
        (
            128 * 1024 - 1,
            120,
            "Exception ignored while flushing sys.stdout:\nBrokenPipeError: [Errno 32] Broken pipe\n",
        ),
        (
            128 * 1024,
            1,
            "download failed: s3://b/k to - [Errno 32] Broken pipe\n",
        ),
    ] {
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {size}\r\nETag: \"e\"\r\nLast-Modified: Thu, 01 Jan 2026 00:00:00 GMT\r\nConnection: close\r\n\r\n"
        );
        let body = "x".repeat(size);
        let (endpoint, server) = serve(vec![head.clone(), head + &body]);
        let home = tempfile::tempdir().unwrap();
        let (reader, writer) = std::io::pipe().unwrap();
        drop(reader);
        let output = awsr(home.path())
            .args(["s3", "cp", "s3://b/k", "-", "--endpoint-url", &endpoint])
            .stdout(writer)
            .stderr(Stdio::piped())
            .output()
            .unwrap();
        server.join().unwrap();
        assert_eq!(output.status.code(), Some(code), "{}", stderr(&output));
        assert_eq!(stderr(&output), expected);
    }
}
