# Stage 1 audit

Full-file static scan of 1,539 tracked files (34,326,113 bytes). Tree-sitter parsed 246 Rust files and 4,283 function items. Python AST and JSON parsing covered 31 scripts and 88 JSON files. Compressed model data counts toward bytes only. Checks include test bodies, direct forwarding, repeated declarations in comments, identifier references, identical function bodies over 140 bytes and sleep sites. Findings require independent verification.

No unconditional passing test confirmed. Golden helpers compare serialized requests, parsed responses, presigned bodies or formatter output. Short enum comments preserve reference identifiers and CLI spellings. The paused Tokio clock and unawaited test server in src/session/http.rs do not impose their nominal waits. Retry polling and cancellation victims are excluded.

## Findings for review

### S01 workflow bug

With no changed service models, grep exits 1. Under pipefail and errexit the classification step stops even for a help-only update. Reproduce with empty input to the services pipeline. Handle an empty match and skip the corpus command explicitly in that case. Passing zero service filters selects every service.

`.github/workflows/reference.yml:81`, `difftest/src/main.rs:311`

### S02 fixed wait

The parent waits 500 ms regardless of readiness. A late listener can still lose the first request. See ci-wins.md for measured readiness across all four stubs.

`difftest/scripts/credcompare.sh:32`

### S03 unused method

ArgDef::dest_name has no other identifier occurrence in tracked Rust. It is crate-private and the basic module suppresses dead_code. Verify with the lint enabled before removal.

`src/commands/services/basic.rs:135`, `src/commands/services/mod.rs:6`

### S04 forwarder

Private os_error passes the same two arguments and returns the result unchanged. A direct import preserves the local name.

`src/commands/s3/transfer.rs:49`, `src/cli/paramfile.rs:58`

### S05 forwarder

Private dumps forwards its sole argument to json_dumps_default. An import alias can retain the Python spelling.

`src/commands/services/datapipeline.rs:46`, `src/pyfmt.rs:240`

### S06 duplicate

Both ns_value bodies recursively map parsed namespace values to Value, including both null cases.

`src/cli/operation.rs:116`, `src/commands/services/basic.rs:311`

### S07 duplicate

Help and parsing independently decide which shapes allow shorthand. The bodies match but consult local document checks. Verify nested shapes together.

`src/cli/argprocess.rs:84`, `src/help/clidocs.rs:265`

### S08 duplicate

Five matches map Value variants to Python type names. Verify all variants against the same expected strings.

`src/cli/shorthand.rs:404`, `src/handlers/decode.rs:116`, `src/jmes.rs:1516`, `src/output/text.rs:16`, `src/paginate.rs:118`

### S09 duplicate

Three parse entry points build headers, parse output and invoke finish_parse. Keep protocol-specific parse_with_shape callbacks and exported signatures.

`src/protocol/cbor.rs:590`, `src/protocol/json.rs:437`, `src/protocol/rest_json.rs:458`

### S10 duplicate

Three shell quoting helpers share the empty string, safe character and embedded quote rules.

`src/cli/alias.rs:281`, `src/commands/configure/mod.rs:111`, `src/commands/services/ec2_instance_connect.rs:251`

### S11 duplicate

Two policy_arn_suffix bodies lowercase regions and choose the China, GovCloud or default partition.

`src/commands/services/dlm.rs:28`, `src/commands/services/emr/util.rs:564`

### S12 duplicate

Both path joins replace the base for absolute paths and handle empty bases and trailing slashes identically.

`src/commands/s3/utils.rs:199`, `src/commands/services/cloudformation/package.rs:126`

### S13 duplicate

Both list_repr bodies format quoted strings with comma-space separators. Check local str_repr behavior before sharing.

`src/commands/services/codeartifact.rs:239`, `src/commands/services/ssm.rs:67`

### S14 duplicate

XML repeats the common generic HTTP error predicate. Compare empty and nonempty bodies at the status boundaries.

`src/protocol/common.rs:514`, `src/protocol/xml_common.rs:1933`

### S15 duplicate

Both percent_encode_sequence bodies encode key-value pairs and join with ampersands. Keep the borrowed and owned key APIs and compare local encoders.

`src/session/client.rs:464`, `src/session/url.rs:35`

### S16 documentation bug

Rustdoc interprets the literal `<path>` placeholder as an unclosed HTML tag. Put the example message in a code span so that the placeholder renders.

`src/config/ini.rs:50`
