# Independent disproof at 8413d5975f5b79b7bd3e3e5d909b39230e7d24f2

**10 survived, 5 disproved, 2 vetoed** including the grid benchmark. The audit alone has 9 survivors, 5 disproved and 2 vetoed.

The 16 audit findings include the readiness lead from ci-wins.md as S02. The separate 10wh.md benchmark adds one survivor. No cache change has measured support.

Only the six audit artifacts differ from the baseline at the pin. Reviewed the 1,201-line API inventory, module visibility, callers and relevant tests. Preserve every public path and signature. Vetoes protect public entry points. Disproved includes accurate similarities that do not justify changes.

No victim sleeps qualify. Keep the paused slow-chunk test and missing-CA server in src/session/http.rs intact, along with pagination polling. Eight four-stub trials timed a fresh Python TCP probe after the final spawn. All processes remained alive and no requests were logged. Times in ms were 67.2, 41.1, 52.0, 53.4, 51.3, 52.0, 61.9 and 72.2.

This review used source inspection, isolated Rust extracts and local probes. The ten Cargo runs in baseline.json belong to Stage 1. The full suite and hosted workflows were not rerun. No implementation changes are included.

## S01 Empty service selection (survived)

`.github/workflows/reference.yml:81`, `difftest/src/main.rs:311`

Running reference.yml lines 81-82 under the configured Bash options on the clean pin returned 1. With no .json.zst changes grep has no match and pipefail aborts classification. The corpus loop at main.rs:311 accepts every service when filters are empty. Handle no matches without masking Git errors and skip only the corpus invocation. Keep the release build for scenarios and preserve summary logging.

## S02 Stub startup (survived)

`difftest/scripts/credcompare.sh:32`

The parent sleeps after launching four ThreadingHTTPServer processes. No child is a timeout victim. In eight fresh starts all four accepted loopback connections in 41.1 to 72.2 ms. Use bounded readiness with process and timeout checks, preserve the exit trap and send no HTTP requests. This removes a fixed delay and handles late startup. Hosted job speedup is unknown.

## S03 Unused ArgDef method (survived)

`src/commands/services/basic.rs:135`, `src/commands/services/mod.rs:6`

A full Rust search including tests finds only the declaration. ArgDef and its module are crate-private and services/mod.rs suppresses dead_code. arguments.rs reads spec.dest directly and argparse stores the action destination. The scalar_and_list_args and schema_shorthand tests use parse_args. Remove only dest_name and its comment. Keep the dest builder. This is static evidence, with no full-crate lint run.

## S04 S3 error wrapper (disproved)

`src/commands/s3/transfer.rs:49`, `src/cli/paramfile.rs:58`

The private function really delegates to paramfile::os_error, but transfer has live file and deletion error paths using the local spelling. Replacing the single expression with an import has no demonstrated correctness or timing benefit. The transfer tests cover paths and ranges. Reject as minor churn.

## S05 Data Pipeline JSON wrapper (disproved)

`src/commands/services/datapipeline.rs:46`, `src/pyfmt.rs:240`

Both conversion sites at lines 107 and 136 call dumps. The comment records the reference JSON convention and the public json_dumps_default has other consumers, including JMESPath tests. An import alias would save little and fix no defect.

## S06 Namespace conversion (survived)

`src/cli/operation.rs:116`, `src/commands/services/basic.rs:311`

operation:292 and basic:399 consume the same argparse::NsVal. The recursive bodies are identical for every variant, including None and NotSpecified mapping to Null and recursive lists. One crate-private conversion on NsVal can serve both. Preserve cloning and check scalar_and_list_args and command_lines_match_the_reference.

## S07 Shorthand eligibility (disproved)

`src/cli/argprocess.rs:84`, `src/help/clidocs.rs:265`

The equal outer bodies hide a difference. For a list of maps ending in a structure, both walks visit the list member and map value. Help uses get_bool, which prefers member traits (model.rs:407-417). Parsing uses is_document, which reads only def (477). A member document override can change the result. No proof that the help and parser goldens cover that case. Keep both decisions.

## S08 Python type names (survived)

`src/cli/shorthand.rs:404`, `src/handlers/decode.rs:116`, `src/jmes.rs:1516`, `src/output/text.rs:16`, `src/paginate.rs:118`

All five extracted matches passed all eight expected labels with representative payloads (NoneType, bool, int, float, str, bytes, list, dict). Decode errors, JMESPath, pagination, shorthand and text/table output use these spellings. Use one internal mapping, preserving crate callers such as validate and output/table. Keep public Shape::type_name and JMESPath semantic types separate.

## S09 Protocol parse entry points (vetoed)

`src/protocol/cbor.rs:590`, `src/protocol/json.rs:437`, `src/protocol/rest_json.rs:458`

protocol/mod.rs:110-113 dispatches to three public parse functions also callable directly. Each supplies a different parse_with_shape callback for initial and modeled error parsing. Removing any entry breaks callers. Sharing the small remaining glue adds callback plumbing around finish_parse with no verified benefit. Preserve all paths and parse_matches_botocore behavior.

## S10 Shell quoting (survived)

`src/cli/alias.rs:281`, `src/commands/configure/mod.rs:111`, `src/commands/services/ec2_instance_connect.rs:251`

The three bodies match byte for byte, including empty input, ASCII punctuation and embedded single quotes. Alias quote and EC2 quoting_and_frames exercise these cases. Reuse the existing crate-private alias helper in configure section headers and EC2 command construction. Preserve local names where tests depend on them.

## S11 Partition choice (disproved)

`src/commands/services/dlm.rs:28`, `src/commands/services/emr/util.rs:564`

DLM default roles and EMR roles share the same short China, GovCloud and fallback rules today. EMR Containers also calls emr::util twice. Cross-linking service modules or adding a shared abstraction for two short reference ports has no demonstrated benefit. No partition bug established.

## S12 POSIX path joining (disproved)

`src/commands/s3/utils.rs:199`, `src/commands/services/cloudformation/package.rs:126`

The bodies agree for absolute paths, empty bases and trailing slashes. S3 paths tests include a relative join. CloudFormation paths tests check normalization and S3 URL parsing. Coupling packaging to S3 utilities just for this small rule is low signal. Native path joining would also risk changing slash semantics.

## S13 List representation (survived)

`src/commands/services/codeartifact.rs:239`, `src/commands/services/ssm.rs:67`

SSM plugin diagnostics and CodeArtifact both import pyfmt::str_repr. Existing debuglog::list_repr at line 41 uses the same function, brackets, ordering and comma-space separator, including [] for empty input. Reuse it internally. Preserve the public helper used by driver.rs:277.

## S14 Generic HTTP errors (survived)

`src/protocol/common.rs:514`, `src/protocol/xml_common.rs:1933`

The XML branch at 1603 repeats the public common predicate used by JSON, REST JSON and CBOR. Extracted bodies agreed on 24 combinations of 499, 500, 501 and 599 with empty, whitespace, padded lowercase HTML, uppercase HTML, XML and plain text. Only trimmed empty or lowercase <html> prefixes at 500 or above qualify. Reuse common directly and retain XML parsing and error location tests.

## S15 Query sequence encoders (vetoed)

`src/session/client.rs:464`, `src/session/url.rs:35`

Both paths are exported with distinct slice types, (&str, String) versus (String, String) pairs. Extracted functions matched for all ASCII characters plus two multibyte characters with repeated keys and empty values. Equal output cannot make the function types interchangeable. Keep both APIs for login, SSO, presigning, S3 and downstream function pointers. A generic internal adapter for this short loop is unjustified.

## S16 Config error documentation (survived)

`src/config/ini.rs:50`

Rustdoc 1.100.1 on the extracted public LoadError enum reported an unclosed HTML tag path on Parse. Mark the message as inline code. Preserve the public variant, loaders and runtime diagnostic.

## 10WH ASCII grid borders (survived)

`src/help/docutils/tables.rs:136`, `src/help/docutils/tables.rs:188`

Grid::parse_table calls scan_cell, which scans horizontal borders forward and via scan_down and scan_left in reverse. Repeated chars().nth(i) rescans prefixes. An isolated rustc 1.100.1 -O harness used the pinned scan methods, ch and update with a minimal string block. The alternative checked is_ascii once per horizontal loop, used checked byte access with a zero fallback and kept ch for Unicode. Complete results including separator maps agreed across 32 single-column cells per width and on truncated and non-ASCII top borders. Nine alternating-order pairs per width used black_box on inputs and results, with 300 passes per batch at widths 40 and 100 and two at 4096. Median paired ratios were 8.834x, 16.650x and 239.449x respectively (minimum across all pairs 3.114x). This qualifies only for these scan loops. Whole help rendering was not measured. Preserve vertical indexing and test mixed Unicode and malformed borders before adoption.
