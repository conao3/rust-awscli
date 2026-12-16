//! Exercise the real CLI against a loopback-only DynamoDB fixture.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Command, Output};
use std::thread;
use std::time::{Duration, Instant};

use base64::Engine;
use serde_json::{Value, json};

const WAIT: Duration = Duration::from_secs(5);

fn accept(listener: &TcpListener) -> TcpStream {
    let deadline = Instant::now() + WAIT;
    loop {
        match listener.accept() {
            Ok((stream, _)) => return stream,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(5));
            }
            Err(e) => panic!("expected a request to the local fixture: {e}"),
        }
    }
}

fn respond(mut stream: TcpStream, response: Value) -> Value {
    stream.set_read_timeout(Some(WAIT)).unwrap();
    let mut reader = BufReader::new(&mut stream);
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    assert!(line.starts_with("POST / HTTP/1.1"));
    let mut length: usize = 0;
    loop {
        line.clear();
        assert_ne!(reader.read_line(&mut line).unwrap(), 0);
        if line == "\r\n" {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().unwrap();
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    let request = serde_json::from_slice(&body).unwrap();

    let body = response.to_string();
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: application/x-amz-json-1.0\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    request
}

fn run(args: &[&str], pages: Vec<Value>) -> (Output, Vec<Value>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = thread::spawn(move || {
        pages
            .into_iter()
            .map(|page| respond(accept(&listener), page))
            .collect::<Vec<_>>()
    });

    let home = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_awsr"))
        .env_clear()
        .env("HOME", home.path())
        .env("AWS_EC2_METADATA_DISABLED", "true")
        .env("AWS_MAX_ATTEMPTS", "1")
        .args([
            "dynamodb",
            "list-tables",
            "--region",
            "us-east-1",
            "--no-sign-request",
            "--no-cli-pager",
            "--cli-connect-timeout",
            "2",
            "--cli-read-timeout",
            "2",
            "--endpoint-url",
            &endpoint,
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    (output, server.join().unwrap())
}

#[test]
fn extreme_negative_max_items_keeps_exact_resume_index() {
    let (output, requests) = run(
        &["--output", "json", "--max-items=-9223372036854775808"],
        vec![json!({"TableNames": ["one", "two"], "LastEvaluatedTableName": "raw-token"})],
    );
    let next_token = base64::engine::general_purpose::STANDARD.encode(
        br#"{"ExclusiveStartTableName": null, "boto_truncate_amount": -9223372036854775808}"#,
    );
    assert_eq!(requests, [json!({})]);
    assert_eq!(
        output.stderr,
        b"warning: Non-positive values for --max-items may result in undefined behavior.\n"
    );
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!("{{\n    \"TableNames\": [],\n    \"NextToken\": \"{next_token}\"\n}}\n")
    );
}

#[test]
fn large_legacy_offset_is_not_sent_as_part_of_the_service_token() {
    let (output, requests) = run(
        &[
            "--output",
            "json",
            "--query",
            "TableNames",
            "--starting-token",
            "sample-token___9223372036854775808",
        ],
        vec![
            json!({"TableNames": ["one", "two"], "LastEvaluatedTableName": "page-token"}),
            json!({"TableNames": ["three", "four"]}),
        ],
    );
    assert_eq!(
        requests,
        [
            json!({"ExclusiveStartTableName": "sample-token"}),
            json!({"ExclusiveStartTableName": "page-token"}),
        ]
    );
    assert_eq!(output.stdout, b"[\n    \"three\",\n    \"four\"\n]\n");
    assert!(output.stderr.is_empty());
}

#[test]
fn off_consumes_all_pages_without_writing_stdout() {
    let (output, requests) = run(
        &["--output", "off", "--page-size", "2"],
        vec![
            json!({"TableNames": ["one", "two"], "LastEvaluatedTableName": "page-token"}),
            json!({"TableNames": ["three", "four"]}),
        ],
    );
    assert_eq!(
        requests,
        [
            json!({"Limit": 2}),
            json!({"Limit": 2, "ExclusiveStartTableName": "page-token"}),
        ]
    );
    assert!(output.stdout.is_empty());
    assert!(output.stderr.is_empty());
}
