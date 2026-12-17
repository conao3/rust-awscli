//! Running `aws s3` scenarios: each scenario sets up local files, S3
//! state, and configuration, runs the reference and the candidate CLI
//! against the stateful S3 stub, and compares stdout, stderr, the exit
//! code, the requests (as a multiset: transfers run concurrently), and the
//! final local and S3 state.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;
use std::time::Duration;

use anyhow::{Context, Result};
use regex::Regex;
use similar::TextDiff;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;

use crate::compare::visible;
use crate::s3scenarios::Scenario;
use crate::s3stub::{Bucket, Object, S3Stub, md5_hex};
use crate::server::Recorded;

pub struct Side {
    pub stdout: String,
    pub stderr: String,
    pub code: Option<i32>,
    pub requests: Vec<String>,
    pub s3: String,
    pub local: String,
}

const MASKED: &[&str] = &[
    "authorization",
    "x-amz-date",
    "x-amz-content-sha256",
    "x-amz-security-token",
    "user-agent",
    "x-amz-user-agent",
    "amz-sdk-invocation-id",
];

fn render(r: &Recorded) -> String {
    let mut out = format!("{} {}\n", r.method, r.target);
    let mut headers: Vec<(String, String)> = r
        .headers
        .iter()
        .map(|(k, v)| {
            let k = k.to_ascii_lowercase();
            let v = if MASKED.contains(&k.as_str()) {
                "<masked>".to_string()
            } else {
                String::from_utf8_lossy(v).into_owned()
            };
            (k, v)
        })
        .collect();
    headers.sort();
    for (k, v) in headers {
        let _ = writeln!(out, "{k}: {v}");
    }
    match std::str::from_utf8(&r.body) {
        Ok(s) if r.body.len() <= 4096 => out.push_str(&visible(s.as_bytes())),
        _ => {
            let _ = writeln!(out, "<{} bytes md5={}>", r.body.len(), md5_hex(&r.body));
        }
    }
    out
}

fn progress_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new("Completed [^\r\n]*[\r\n]").unwrap())
}

fn name_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(awsr|AWSR)(\W|$)").unwrap())
}

fn flow(s: &str) -> String {
    static SGR: OnceLock<Regex> = OnceLock::new();
    static SPACE: OnceLock<Regex> = OnceLock::new();
    static HYPHEN: OnceLock<Regex> = OnceLock::new();
    let s = SGR
        .get_or_init(|| Regex::new("\x1b\\[[0-9;]*m").unwrap())
        .replace_all(s, "");
    let s = SPACE
        .get_or_init(|| Regex::new(r"\s+").unwrap())
        .replace_all(&s, " ");
    HYPHEN
        .get_or_init(|| Regex::new(r"([[:alpha:]])- ").unwrap())
        .replace_all(&s, "$1")
        .into_owned()
}

fn trailing_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(" +([\r\n])").unwrap())
}

fn presign_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new("(X-Amz-Date|X-Amz-Signature)=[0-9A-Za-z]+").unwrap())
}

fn uses_inline_progress(args: &[String]) -> bool {
    args.first().is_some_and(|arg| arg == "s3")
        && args
            .get(1)
            .is_some_and(|arg| matches!(arg.as_str(), "cp" | "mv" | "rm" | "sync"))
        && !args.iter().skip(2).any(|arg| {
            matches!(
                arg.as_str(),
                "-" | "--dryrun"
                    | "--no-progress"
                    | "--only-show-errors"
                    | "--progress-multiline"
                    | "--quiet"
            )
        })
}

/// In awscli/customizations/s3/results.py, the last Success can print (or
/// rate-limit) a fresh inline progress update if it arrives before
/// FinalTotalSubmissionsResult. The latter then clears it with spaces and a
/// newline. That erase operation is not part of the transfer output.
fn strip_final_progress_clear(text: &str) -> &str {
    let Some((_, last)) = text
        .strip_suffix('\n')
        .and_then(|body| body.rsplit_once(['\r', '\n']))
    else {
        return text;
    };
    if !last.is_empty()
        && last.bytes().all(|b| b == b' ')
        && text
            .split_inclusive(['\r', '\n'])
            .any(|line| line.starts_with("Completed ") && line.ends_with('\r'))
    {
        &text[..text.len() - last.len() - 1]
    } else {
        text
    }
}

/// Mask the per-run parts of the output: the case directory, the progress
/// lines (they carry the transfer speed) with the padding they leave, and
/// the time-dependent parts of presigned URLs.
fn normalize(bytes: &[u8], dir: &Path, inline_progress: bool) -> String {
    let text = String::from_utf8_lossy(bytes);
    // Do this before padding removal turns the erase operation into a blank line.
    let text = if inline_progress {
        strip_final_progress_clear(&text)
    } else {
        &text
    };
    let text = text.replace(&dir.display().to_string(), "<DIR>");
    let text = progress_re().replace_all(&text, "");
    let text = trailing_re().replace_all(&text, "$1");
    let text = text.replace("\r\n", "\n").replace('\r', "");
    let text = presign_re().replace_all(&text, "$1=<masked>");
    visible(text.as_bytes())
}

fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, String>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        let rel = p.strip_prefix(root).unwrap_or(&p).display().to_string();
        let Ok(meta) = std::fs::symlink_metadata(&p) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            let target = std::fs::read_link(&p).unwrap_or_default();
            out.insert(rel, format!("-> {}", target.display()));
        } else if meta.is_dir() {
            out.insert(format!("{rel}/"), String::new());
            walk(root, &p, out);
        } else {
            use std::os::unix::fs::MetadataExt;
            let data = std::fs::read(&p).unwrap_or_default();
            out.insert(
                rel,
                format!(
                    "size={} md5={} mtime={}",
                    data.len(),
                    md5_hex(&data),
                    meta.mtime()
                ),
            );
        }
    }
}

fn local_dump(work: &Path) -> String {
    let mut m = BTreeMap::new();
    walk(work, work, &mut m);
    let mut out = String::new();
    for (k, v) in m {
        let _ = writeln!(out, "{k} {v}");
    }
    out
}

fn set_mtime(path: &Path, secs: i64) -> Result<()> {
    use nix::sys::stat::utimes;
    use nix::sys::time::TimeVal;
    let tv = TimeVal::new(secs, 0);
    utimes(path, &tv, &tv).with_context(|| format!("utimes {}", path.display()))?;
    Ok(())
}

fn setup(sc: &Scenario, dir: &Path) -> Result<PathBuf> {
    let home = dir.join("home");
    let aws = home.join(".aws");
    std::fs::create_dir_all(&aws)?;
    std::fs::write(
        aws.join("config"),
        format!("[default]\nregion = us-east-1\n{}", sc.config),
    )?;
    std::fs::write(
        aws.join("credentials"),
        "[default]\naws_access_key_id = AKIDEXAMPLE\naws_secret_access_key = difftest-fake-secret-key\n",
    )?;
    let work = dir.join("work");
    std::fs::create_dir_all(&work)?;
    for f in &sc.local {
        let p = work.join(&f.path);
        if f.path.ends_with('/') {
            std::fs::create_dir_all(&p)?;
            continue;
        }
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent)?;
        }
        if let Some(target) = &f.symlink {
            std::os::unix::fs::symlink(target, &p)?;
            continue;
        }
        std::fs::write(&p, &f.content)?;
        set_mtime(&p, f.mtime)?;
    }
    // Directory mtimes do not take part in the comparison; files do.
    Ok(work)
}

fn initial_buckets(sc: &Scenario) -> BTreeMap<String, Bucket> {
    let mut out = BTreeMap::new();
    for b in &sc.buckets {
        let mut bucket = Bucket {
            created: 1_700_000_000,
            ..Default::default()
        };
        for o in &b.objects {
            let mut obj = Object::new(o.content.clone(), o.mtime);
            for (k, v) in &o.headers {
                obj.headers.insert(k.to_string(), v.to_string());
            }
            for (k, v) in &o.tags {
                obj.tags.push((k.to_string(), v.to_string()));
            }
            bucket.objects.insert(o.key.clone(), obj);
        }
        out.insert(b.name.clone(), bucket);
    }
    out
}

pub async fn run_side(bin: &Path, sc: &Scenario, stub: &S3Stub, base: &Path) -> Result<Side> {
    let tmp = tempfile::Builder::new().prefix("s3-").tempdir_in(base)?;
    let dir = tmp.path().canonicalize()?;
    let work = setup(sc, &dir)?;
    stub.set_state(initial_buckets(sc));
    stub.take_log();
    let home = dir.join("home");
    let endpoint = format!("http://difftest.localhost:{}", stub.port);
    let mut argv: Vec<String> = vec![];
    if !sc.no_endpoint {
        argv.push("--endpoint-url".into());
        argv.push(endpoint);
    }
    argv.extend(sc.args.iter().cloned());
    let mut cmd = Command::new(bin);
    cmd.args(&argv)
        .current_dir(&work)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", &home)
        .env("AWS_CONFIG_FILE", home.join(".aws/config"))
        .env("AWS_SHARED_CREDENTIALS_FILE", home.join(".aws/credentials"))
        .env("AWS_PAGER", "")
        .env("LC_ALL", "C.UTF-8")
        .env("TZ", sc.tz)
        .env("AWS_EC2_METADATA_DISABLED", "true")
        .env("AWS_MAX_ATTEMPTS", "1")
        .env("NO_PROXY", "*")
        .env("no_proxy", "*")
        .stdin(if sc.stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    for (k, v) in &sc.env {
        cmd.env(k, v);
    }
    let mut child = cmd
        .spawn()
        .with_context(|| format!("spawn {}", bin.display()))?;
    if let Some(input) = sc.stdin.clone() {
        let mut stdin = child.stdin.take().unwrap();
        tokio::spawn(async move {
            let _ = stdin.write_all(&input).await;
        });
    }
    let mut out = child.stdout.take().unwrap();
    let mut err = child.stderr.take().unwrap();
    let so = tokio::spawn(async move {
        let mut b = vec![];
        let _ = out.read_to_end(&mut b).await;
        b
    });
    let se = tokio::spawn(async move {
        let mut b = vec![];
        let _ = err.read_to_end(&mut b).await;
        b
    });
    let code = match tokio::time::timeout(Duration::from_secs(120), child.wait()).await {
        Ok(s) => s?.code(),
        Err(_) => {
            let _ = child.kill().await;
            Some(-1)
        }
    };
    let stdout = so.await.unwrap_or_default();
    let stderr = se.await.unwrap_or_default();
    let mut requests: Vec<String> = stub.take_log().iter().map(render).collect();
    requests.sort();
    let side = Side {
        stdout: normalize(&stdout, &dir, uses_inline_progress(&sc.args)),
        stderr: normalize(&stderr, &dir, false),
        code,
        requests,
        s3: stub.dump(),
        local: local_dump(&work),
    };
    Ok(side)
}

fn diff(name: &str, a: &str, b: &str, out: &mut Vec<(String, String)>) {
    if a != b {
        let d = TextDiff::from_lines(a, b)
            .unified_diff()
            .context_radius(3)
            .header("reference", "candidate")
            .to_string();
        out.push((name.to_string(), d));
    }
}

fn sorted_lines(s: &str) -> Vec<&str> {
    let mut v: Vec<&str> = s.split_inclusive('\n').collect();
    v.sort_unstable();
    v
}

pub fn compare(a: &Side, b: &Side, compare_requests: bool) -> Vec<(String, String)> {
    let mut out = vec![];
    diff(
        "exit",
        &format!("{:?}\n", a.code),
        &format!("{:?}\n", b.code),
        &mut out,
    );
    // Concurrent transfers finish in any order: lines may come in any
    // order as long as they are the same lines.
    let b_stdout = name_re().replace_all(&b.stdout, |c: &regex::Captures| {
        format!("{}{}", &c[1][..3], &c[2])
    });
    if sorted_lines(&a.stdout) != sorted_lines(&b_stdout) && flow(&a.stdout) != flow(&b_stdout) {
        diff("stdout", &a.stdout, &b_stdout, &mut out);
    }
    let a_stderr = awsr::progname::messages(&a.stderr);
    if sorted_lines(&a_stderr) != sorted_lines(&b.stderr) {
        diff("stderr", &a_stderr, &b.stderr, &mut out);
    }
    if compare_requests {
        diff(
            "requests",
            &a.requests.join("---\n"),
            &b.requests.join("---\n"),
            &mut out,
        );
    }
    diff("s3 state", &a.s3, &b.s3, &mut out);
    diff("local state", &a.local, &b.local, &mut out);
    out
}

pub fn report(sc: &Scenario, a: &Side, diffs: &[(String, String)]) -> String {
    let mut s = format!("scenario: {}\nargv: aws {}\n", sc.name, sc.args.join(" "));
    let _ = writeln!(s, "== reference exit: {:?}", a.code);
    let _ = writeln!(s, "== reference stdout\n{}", a.stdout);
    let _ = writeln!(s, "== reference stderr\n{}", a.stderr);
    for (n, d) in diffs {
        let _ = writeln!(s, "== {n}\n{d}");
    }
    if diffs.iter().any(|(n, _)| n == "requests") {
        let _ = writeln!(s, "== reference requests\n{}", a.requests.join("---\n"));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::{Side, compare, normalize, uses_inline_progress};
    use std::path::Path;

    const PROGRESS: &str =
        "Completed 1 Byte/~1 Byte (0 Bytes/s) with ~1 file(s) remaining (calculating...)\r";
    const DONE: &str = "download: s3://src/a.txt to a.txt";
    const ZERO_REMAINING: &str =
        "Completed 1 Byte/~1 Byte (0 Bytes/s) with ~0 file(s) remaining (calculating...)\r";

    #[test]
    fn normalizes_both_final_total_orderings() {
        let early = format!("{PROGRESS}{DONE}  \n");
        let late = format!("{PROGRESS}{DONE}  \n{ZERO_REMAINING}     \n");
        // When progress is rate-limited the clear may follow a success line,
        // because the newer progress message was never actually written.
        let throttled = format!("{PROGRESS}{DONE}  \n     \n");
        for transcript in [&early, &late, &throttled] {
            assert_eq!(
                normalize(transcript.as_bytes(), Path::new("/case"), true),
                format!("{DONE}\n")
            );
        }

        let side = |stdout: &str, inline_progress| Side {
            stdout: normalize(stdout.as_bytes(), Path::new("/case"), inline_progress),
            stderr: String::new(),
            code: Some(0),
            requests: vec![],
            s3: String::new(),
            local: String::new(),
        };
        // Transfer lines can also arrive in either order. The prose
        // comparison alone cannot accept both differences at once.
        let other = "download: s3://src/b.txt to b.txt";
        let early = format!("{PROGRESS}{DONE}  \n{other}\n");
        let late = format!("{PROGRESS}{other}  \n{DONE}\n{ZERO_REMAINING}     \n");
        assert!(!compare(&side(&early, false), &side(&late, false), true).is_empty());
        assert!(compare(&side(&early, true), &side(&late, true), true).is_empty());
    }

    #[test]
    fn preserves_blank_lines_that_are_not_a_final_progress_clear() {
        let dir = Path::new("/case");
        for (transcript, inline_progress, expected) in [
            (format!("{DONE}\n     \n"), true, format!("{DONE}\n\n")),
            (format!("{PROGRESS}{DONE}\n\n"), true, format!("{DONE}\n\n")),
            (
                format!("{PROGRESS}{DONE}\n     \nmore\n"),
                true,
                format!("{DONE}\n\nmore\n"),
            ),
            (
                format!("{PROGRESS}{DONE}\n     \n     \n"),
                true,
                format!("{DONE}\n\n"),
            ),
            (
                format!("{PROGRESS}{DONE}\n \t\n"),
                true,
                format!("{DONE}\n \t\n"),
            ),
            (
                format!("{PROGRESS}{DONE}\n     \n"),
                false,
                format!("{DONE}\n\n"),
            ),
        ] {
            assert_eq!(
                normalize(transcript.as_bytes(), dir, inline_progress),
                expected
            );
        }
    }

    #[test]
    fn enables_clear_normalization_only_for_inline_transfers() {
        for (command, expected) in [
            ("s3 sync s3://src out", true),
            ("s3 cp s3://src/ out --recursive", true),
            ("s3 cp s3://src/a.txt out --progress-frequency 5", true),
            ("s3 cp s3://src/a.txt -", false),
            ("s3 cp - s3://dst/a.txt", false),
            ("s3 cp s3://src/a.txt out --no-progress", false),
            ("s3 cp s3://src/a.txt out --only-show-errors", false),
            ("s3 cp s3://src/a.txt out --progress-multiline", false),
            ("s3 cp s3://src/a.txt out --quiet", false),
            ("s3 cp s3://src/a.txt out --dryrun", false),
            ("s3 ls", false),
            ("s3 presign s3://src/a.txt", false),
        ] {
            let args: Vec<String> = command.split_whitespace().map(str::to_string).collect();
            assert_eq!(uses_inline_progress(&args), expected, "{command}");
        }
    }
}
