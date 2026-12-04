//! Hand-written scenarios for commands the models do not describe (the
//! commands and argument customizations of `awscli/customizations/`):
//! a command line, the files of the working directory, and the canned
//! responses of the stub, run with both CLIs and compared like a case
//! (stdout, stderr, exit code, the recorded requests, and output files).
//!
//! A scenario file is a JSON array of objects:
//!
//! ```json
//! {"name": "ecr get-login-password",
//!  "argv": ["ecr", "get-login-password", "--endpoint-url", "{endpoint}"],
//!  "files": {"key.pem": "text", "a.zip": "base64:UEsDBA=="},
//!  "responses": [{"status": 200, "headers": {"Content-Type": "application/x-amz-json-1.1"},
//!                 "body": "{}"}],
//!  "outputs": ["cert.pem"]}
//! ```
//!
//! `{endpoint}` and `{casedir}` in `argv`, `env` values, and file contents are replaced
//! with the stub URL and the scenario's working directory. A body that
//! starts with `base64:` is decoded.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use anyhow::{Context, Result};
use base64::Engine as _;
use serde::Deserialize;

use crate::case::{DIR_MARK, ENDPOINT_MARK};
use crate::compare::{self, Side};
use crate::response::Resp;
use crate::run::{self, Env, RunOut};
use crate::server::Stub;

#[derive(Debug, Clone, Deserialize)]
pub struct Scenario {
    pub name: String,
    pub argv: Vec<String>,
    /// Command lines run before `argv` in the same directory, whose
    /// outputs are not compared (their requests are).
    #[serde(default)]
    pub setup: Vec<Vec<String>>,
    #[serde(default)]
    pub files: BTreeMap<String, String>,
    #[serde(default)]
    pub responses: Vec<RespDef>,
    #[serde(default)]
    pub outputs: Vec<String>,
    /// Regular expressions for volatile values (random request tokens,
    /// times) replaced with `<masked>` in the outputs and the requests.
    #[serde(default)]
    pub masks: Vec<String>,
    /// Regular expressions whose matches in request targets and bodies
    /// are masked (values that depend on the time of the run).
    #[serde(default)]
    pub mask: Vec<String>,
    /// Request headers left out of the comparison (lower case), for
    /// known gaps outside the command under test.
    #[serde(default)]
    pub ignore_headers: Vec<String>,
    /// Compare only the stderr log records (a line starting with a
    /// `logging` timestamp and the lines after it) that match this
    /// regular expression, with the timestamps masked (`--debug`).
    #[serde(default)]
    pub stderr_records: Option<String>,
    /// Compare stdout as a help page the way `scripts/compare-help.sh`
    /// does: the candidate's name turned back into `aws`, and, when the
    /// longer name moved the line breaks, with the bold and underline
    /// codes, runs of whitespace, and hyphenations at line ends taken out.
    #[serde(default)]
    pub help_page: bool,
    /// Compare the `md/command#` part of the user agents (the command
    /// lineage), which the comparison otherwise masks with the rest of
    /// the user agent.
    #[serde(default)]
    pub user_agent_command: bool,
    /// The command sends its requests from several threads: compare the
    /// requests in sorted order, and the events of `history show` as the
    /// sorted groups of each request id with the `[n]` dropped.
    #[serde(default)]
    pub concurrent: bool,
    /// Compare the feature ids (`m/`) of the user agents, sorted, since
    /// the reference writes them in the order of a Python `set`, which
    /// varies between runs.
    #[serde(default)]
    pub user_agent_features: bool,
    /// `AWS_MAX_ATTEMPTS` of the runs in place of `--max-attempts`.
    #[serde(default)]
    pub max_attempts: Option<u32>,
    /// Variables added to the environment of the runs, with `{endpoint}`
    /// and `{casedir}` replaced as in `argv`.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

/// The output of `history show` with the events of each request id
/// grouped, the groups sorted, and their `[n]` dropped; the command's own
/// events stay before and after them.
fn history_groups(stdout: &[u8]) -> Vec<u8> {
    let text = String::from_utf8_lossy(stdout);
    let id = regex::Regex::new(r"^\[(\d+)\] ").expect("regex");
    let mut before = String::new();
    let mut after = String::new();
    let mut groups: BTreeMap<String, String> = BTreeMap::new();
    let mut current: Option<String> = None;
    for block in text.split_inclusive("\n\n") {
        let heading = block.trim_start_matches('\n');
        if let Some(m) = id.captures(heading) {
            let leading_newlines = &block[..block.len() - heading.len()];
            match &current {
                Some(n) => groups
                    .entry(n.clone())
                    .or_default()
                    .push_str(leading_newlines),
                None => before.push_str(leading_newlines),
            }
            let n = m[1].to_string();
            groups
                .entry(n.clone())
                .or_default()
                .push_str(&heading[m[0].len()..]);
            current = Some(n);
            continue;
        }
        if block.starts_with("AWS CLI command") {
            current = None;
        }
        match &current {
            Some(n) => groups.entry(n.clone()).or_default().push_str(block),
            None if groups.is_empty() => before.push_str(block),
            None => after.push_str(block),
        }
    }
    let mut sorted: Vec<String> = groups.into_values().collect();
    sorted.sort();
    format!("{before}{}{after}", sorted.concat()).into_bytes()
}

#[cfg(test)]
mod tests {
    use super::history_groups;

    #[test]
    fn history_groups_reorders_interleaved_requests_after_xml() {
        let sequential = concat!(
            "AWS CLI command entered\n\n",
            "[0] API call made\n\n",
            "[0] HTTP response received\nwith body: <xml />\n\n\n",
            "[0] HTTP response parsed\n\n",
            "[1] API call made\n\n",
            "[1] HTTP response parsed\n\n",
            "AWS CLI command exited\n",
        );
        let interleaved = concat!(
            "AWS CLI command entered\n\n",
            "[1] API call made\n\n",
            "[0] API call made\n\n",
            "[0] HTTP response received\nwith body: <xml />\n\n\n",
            "[1] HTTP response parsed\n\n",
            "[0] HTTP response parsed\n\n",
            "AWS CLI command exited\n",
        );
        assert_eq!(
            history_groups(sequential.as_bytes()),
            history_groups(interleaved.as_bytes())
        );
    }
}

/// The `md/command#` part of the user agent of `request`, as a header the
/// comparison does not mask.
fn add_user_agent_command(request: &mut crate::server::Recorded) {
    let command = request
        .headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("user-agent"))
        .map(|(_, v)| {
            String::from_utf8_lossy(v)
                .split(' ')
                .filter(|p| p.starts_with("md/command#"))
                .collect::<Vec<_>>()
                .join(" ")
        })
        .unwrap_or_default();
    request.headers.push((
        "x-difftest-user-agent-command".to_string(),
        command.into_bytes(),
    ));
}

/// The sorted feature ids of the user agent of `request`, as a header the
/// comparison does not mask.
fn add_user_agent_features(request: &mut crate::server::Recorded) {
    let features = request
        .headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("user-agent"))
        .and_then(|(_, v)| {
            String::from_utf8_lossy(v)
                .split(' ')
                .find_map(|p| p.strip_prefix("m/").map(str::to_string))
        })
        .map(|m| {
            let mut ids: Vec<&str> = m.split(',').collect();
            ids.sort_unstable();
            ids.join(",")
        })
        .unwrap_or_default();
    request.headers.push((
        "x-difftest-user-agent-features".to_string(),
        features.into_bytes(),
    ));
}

/// `compare-help.sh`'s `flow`.
fn flow(page: &str) -> String {
    let page = regex::Regex::new("\x1b\\[[0-9;]*m")
        .expect("regex")
        .replace_all(page, "");
    let page = regex::Regex::new("\\s+")
        .expect("regex")
        .replace_all(&page, " ");
    regex::Regex::new("([[:alpha:]])- ")
        .expect("regex")
        .replace_all(&page, "$1")
        .into_owned()
}

/// The candidate's help page `candidate` as the reference's `reference`
/// when they match the way [`Scenario::help_page`] compares them.
fn help_page(reference: &[u8], candidate: &[u8]) -> Vec<u8> {
    let candidate = String::from_utf8_lossy(candidate);
    let candidate = regex::Regex::new("(?m)awsr([^[:alnum:]_]|$)")
        .expect("regex")
        .replace_all(&candidate, "aws$1");
    let candidate = regex::Regex::new("(?m)AWSR([^[:alnum:]_]|$)")
        .expect("regex")
        .replace_all(&candidate, "AWS$1")
        .into_owned();
    let reference_text = String::from_utf8_lossy(reference);
    if candidate != reference_text && flow(&candidate) == flow(&reference_text) {
        return reference.to_vec();
    }
    candidate.into_bytes()
}

/// Keep the `logging` records of `stderr` that match `filter`.
fn filter_records(stderr: &[u8], filter: &regex::Regex) -> Vec<u8> {
    let stamp =
        regex::Regex::new(r"^[0-9]{4}-[0-9]{2}-[0-9]{2} [0-9]{2}:[0-9]{2}:[0-9]{2},[0-9]{3} ")
            .expect("timestamp regex");
    let text = String::from_utf8_lossy(stderr);
    let mut records: Vec<String> = Vec::new();
    let mut open = false;
    for line in text.split_inclusive('\n') {
        match (stamp.find(line), records.last_mut()) {
            (Some(m), _) => {
                records.push(format!("<time> {}", &line[m.end()..]));
                open = true;
            }
            // An empty line ends the record (the error message after the
            // log).
            _ if line == "\n" => open = false,
            (None, Some(last)) if open => last.push_str(line),
            _ => {}
        }
    }
    records
        .into_iter()
        .filter(|r| filter.is_match(r))
        .collect::<String>()
        .into_bytes()
}

fn apply_masks(masks: &[regex::Regex], out: &mut RunOut, reqs: &mut [crate::server::Recorded]) {
    let mask = |b: &[u8]| -> Vec<u8> {
        let mut text = String::from_utf8_lossy(b).into_owned();
        for re in masks {
            text = re.replace_all(&text, "<masked>").into_owned();
        }
        text.into_bytes()
    };
    if masks.is_empty() {
        return;
    }
    out.stdout = mask(&out.stdout);
    out.stderr = mask(&out.stderr);
    for r in reqs {
        if std::str::from_utf8(&r.body).is_ok() {
            r.body = mask(&r.body);
            let len = r.body.len().to_string();
            for (k, v) in &mut r.headers {
                if k.eq_ignore_ascii_case("content-length") {
                    *v = len.clone().into_bytes();
                }
            }
        }
        r.target = String::from_utf8_lossy(&mask(r.target.as_bytes())).into_owned();
        for (k, v) in &mut r.headers {
            if !k.eq_ignore_ascii_case("content-length") {
                *v = mask(v);
            }
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct RespDef {
    #[serde(default = "ok")]
    pub status: u16,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub body: String,
}

fn ok() -> u16 {
    200
}

fn bytes_of(text: &str) -> Result<Vec<u8>> {
    match text.strip_prefix("base64:") {
        Some(b) => Ok(base64::engine::general_purpose::STANDARD.decode(b.trim())?),
        None => Ok(text.as_bytes().to_vec()),
    }
}

pub fn load(path: &Path) -> Result<Vec<Scenario>> {
    let text = std::fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("parse {}", path.display()))
}

fn fixture_mtime() -> std::time::SystemTime {
    std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000)
}

pub struct Outcome {
    pub pass: bool,
    pub detail: String,
}

type SideOut = (
    RunOut,
    Vec<crate::server::Recorded>,
    Vec<Option<Vec<u8>>>,
    Vec<String>,
);

async fn run_side(
    bin: &Path,
    s: &Scenario,
    stub: &Stub,
    work: &Path,
    env: &Env,
) -> Result<SideOut> {
    let tmp = tempfile::Builder::new()
        .prefix("scenario-")
        .tempdir_in(work)?;
    let dir = tmp.path().to_path_buf();
    run::write_home(&dir)?;
    let endpoint = format!("http://difftest.localhost:{}", stub.port);
    let dir_text = dir.display().to_string();
    let subst = |a: &str| {
        a.replace(ENDPOINT_MARK, &endpoint)
            .replace(DIR_MARK, &dir_text)
    };
    for (name, content) in &s.files {
        let path = dir.join(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let data = match content.strip_prefix("base64:") {
            Some(_) => bytes_of(content)?,
            None => subst(content).into_bytes(),
        };
        std::fs::write(&path, data)?;
        std::fs::File::options()
            .write(true)
            .open(&path)?
            .set_modified(fixture_mtime())?;
    }
    let env = &Env {
        extra: s.env.iter().map(|(k, v)| (k.clone(), subst(v))).collect(),
        ..env.clone()
    };
    for step in &s.setup {
        let step: Vec<String> = step.iter().map(|a| subst(a)).collect();
        run::run(bin, &step, &dir, env, None, None).await?;
    }
    let argv: Vec<String> = s.argv.iter().map(|a| subst(a)).collect();
    let mut out = run::run(bin, &argv, &dir, env, None, None).await?;
    let requests = stub.take_log();
    let outputs = s
        .outputs
        .iter()
        .map(|f| std::fs::read(dir.join(f)).ok())
        .collect();
    // Paths of the working directory differ between the two runs.
    out.stdout = String::from_utf8_lossy(&out.stdout)
        .replace(&dir_text, DIR_MARK)
        .replace(&endpoint, ENDPOINT_MARK)
        .into_bytes();
    out.stderr = String::from_utf8_lossy(&out.stderr)
        .replace(&dir_text, DIR_MARK)
        .replace(&endpoint, ENDPOINT_MARK)
        .into_bytes();
    Ok((out, requests, outputs, argv))
}

pub async fn exec(
    s: &Scenario,
    reference: &Path,
    candidate: &Path,
    work: &Path,
    env: &Env,
) -> Result<Outcome> {
    std::fs::create_dir_all(work)?;
    let responses: Vec<Resp> = if s.responses.is_empty() {
        vec![Resp {
            status: 200,
            headers: vec![],
            body: vec![],
        }]
    } else {
        s.responses
            .iter()
            .map(|r| {
                Ok(Resp {
                    status: r.status,
                    headers: r.headers.clone().into_iter().collect(),
                    body: bytes_of(&r.body)?,
                })
            })
            .collect::<Result<_>>()?
    };
    let stub = Stub::start(responses).await?;
    let env = &Env {
        max_attempts: s.max_attempts.unwrap_or(env.max_attempts),
        timeout: env.timeout,
        extra: vec![],
    };
    let (mut ra, mut qa, oa, argv) = run_side(reference, s, &stub, work, env).await?;
    let (mut rb, mut qb, ob, _) = run_side(candidate, s, &stub, work, env).await?;
    let masks = s
        .masks
        .iter()
        .map(|m| regex::Regex::new(m))
        .collect::<Result<Vec<_>, _>>()?;
    apply_masks(&masks, &mut ra, &mut qa);
    apply_masks(&masks, &mut rb, &mut qb);
    if s.help_page {
        rb.stdout = help_page(&ra.stdout, &rb.stdout);
    }
    if s.concurrent {
        ra.stdout = history_groups(&ra.stdout);
        rb.stdout = history_groups(&rb.stdout);
        qa.sort_by_cached_key(compare::render_request);
        qb.sort_by_cached_key(compare::render_request);
    }
    if s.user_agent_features {
        qa.iter_mut()
            .chain(qb.iter_mut())
            .for_each(add_user_agent_features);
    }
    if s.user_agent_command {
        qa.iter_mut()
            .chain(qb.iter_mut())
            .for_each(add_user_agent_command);
    }
    if let Some(f) = &s.stderr_records {
        let re = regex::Regex::new(f)?;
        ra.stderr = filter_records(&ra.stderr, &re);
        rb.stderr = filter_records(&rb.stderr, &re);
    }
    for r in qa.iter_mut().chain(qb.iter_mut()) {
        r.headers
            .retain(|(k, _)| !s.ignore_headers.contains(&k.to_ascii_lowercase()));
    }
    for pattern in &s.mask {
        let re = regex::bytes::Regex::new(pattern)?;
        for r in qa.iter_mut().chain(qb.iter_mut()) {
            r.body = re.replace_all(&r.body, &b"<masked>"[..]).into_owned();
            r.target =
                String::from_utf8_lossy(&re.replace_all(r.target.as_bytes(), &b"<masked>"[..]))
                    .into_owned();
        }
    }
    let mut detail = format!("scenario: {}\nargv: aws {}\n", s.name, argv.join(" "));
    let _ = writeln!(detail, "== reference exit: {:?}", ra.code);
    let _ = writeln!(
        detail,
        "== reference stdout\n{}",
        compare::visible(&ra.stdout)
    );
    let _ = writeln!(
        detail,
        "== reference stderr\n{}",
        compare::visible(&ra.stderr)
    );
    let mut diffs = compare::compare(
        &Side {
            run: &ra,
            requests: &qa,
        },
        &Side {
            run: &rb,
            requests: &qb,
        },
    );
    for (i, name) in s.outputs.iter().enumerate() {
        if oa[i] != ob[i] {
            let a = oa[i]
                .as_deref()
                .map(compare::visible)
                .unwrap_or("<missing>\n".into());
            let b = ob[i]
                .as_deref()
                .map(compare::visible)
                .unwrap_or("<missing>\n".into());
            diffs.push((
                format!("output {name}"),
                format!("reference:\n{a}candidate:\n{b}"),
            ));
        }
    }
    let _ = writeln!(
        detail,
        "== reference requests\n{}",
        compare::render_requests(&qa)
    );
    for (name, d) in &diffs {
        let _ = writeln!(detail, "== {name}\n{d}");
    }
    Ok(Outcome {
        pass: diffs.is_empty(),
        detail,
    })
}
