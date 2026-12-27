<p align="center">
  <img src="docs/assets/banner.png" alt="awsr" width="100%">
</p>

<p align="center">
  <b>A fast, output-compatible Rust reimplementation of the AWS CLI v2</b>
</p>

<p align="center">
  <a href="https://github.com/conao3/rust-awscli/releases/latest"><img src="https://img.shields.io/github/v/release/conao3/rust-awscli" alt="Latest release"></a>
  <a href="https://github.com/conao3/rust-awscli/actions/workflows/ci.yml"><img src="https://github.com/conao3/rust-awscli/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-blue" alt="License: Apache-2.0"></a>
  <a href="Cargo.toml"><img src="https://img.shields.io/badge/rust-1.94-orange?logo=rust" alt="Rust 1.94"></a>
  <a href="https://github.com/conao3/rust-awscli/stargazers"><img src="https://img.shields.io/github/stars/conao3/rust-awscli?style=social" alt="GitHub stars"></a>
</p>

<p align="center">
  <a href="#quick-start">Quick Start</a> |
  <a href="#performance">Performance</a> |
  <a href="#install">Install</a> |
  <a href="#development">Development</a> |
  <a href="docs/reference.md">Reference</a>
</p>

The official [AWS CLI v2](https://github.com/aws/aws-cli) spends 380 to 860 ms starting Python and loading botocore before a single byte hits the network. `awsr` runs the same command line in native Rust and prints byte-identical output in under 3 ms against a local stub endpoint.

## Quick Start

Install from crates.io (or grab a prebuilt binary with pre-formatted help pages under [Install](#install)):

```console
$ cargo install awsr
$ awsr sts get-caller-identity
```

Replace `aws` with `awsr` in existing commands and scripts. It reads the same `~/.aws/config`, `~/.aws/credentials`, SSO token cache, and environment variables:

```console
$ awsr dynamodb list-tables --output table
$ awsr ec2 describe-instances --query 'Reservations[].Instances[].InstanceId' --output text
```

### Before and After

Against the local stub endpoint in [`bench/`](bench/):

```console
$ time aws ec2 describe-regions --output table > aws.txt
real 0.935 s
$ time awsr ec2 describe-regions --output table > awsr.txt
real 0.009 s
$ cmp aws.txt awsr.txt && echo identical
identical
```

<p align="center">
  <img src="docs/assets/performance.svg" alt="Median wall time of awsr and aws 2.42.4 for five commands" width="100%">
</p>

## Key Capabilities

- **Byte-identical output**: Existing scripts, `--query` expressions, and `json`, `text`, and `table` outputs match `aws`. Differential tests in `difftest/` compare both CLIs across all services.
- **Full service coverage**: Embeds the pinned AWS CLI botocore models (`models/VERSION`) in an in-place binary layout with no startup JSON parsing, supporting `awsr <service> <operation>` across every service in that release.
- **Clear identity**: `--version`, usage lines, `awsr: [ERROR]:` prefixes, and help command examples name `awsr` while keeping the reference wording.
- **Zero-config drop-in**: Reuses `~/.aws/config`, `~/.aws/credentials`, SSO caches, and `aws_completer` shell completion.

`awsr` is an independent open-source project and is not affiliated with AWS.

## Performance

| Command | `awsr` | `aws` 2.42.4 | Speedup |
|---|---:|---:|---:|
| `sts get-caller-identity` | 2.6 ms | 529 ms | 203x |
| `dynamodb list-tables` | 2.5 ms | 537 ms | 214x |
| `ec2 describe-regions` | 3.0 ms | 679 ms | 224x |
| `--version` | 0.9 ms | 381 ms | 420x |
| `ec2 help` | 1.7 ms | 863 ms | 517x |

Median wall time (`hyperfine -N`, >= 30 runs) against a local stub endpoint on a 4-vCPU Intel Xeon @ 2.30GHz container. Real API calls add the same network round trip to both CLIs. See [docs/reference.md](docs/reference.md) for benchmark reproduction and help-page caching details.

## Install

### Prebuilt binaries

[GitHub Releases](https://github.com/conao3/rust-awscli/releases) provide single-binary archives (with pre-formatted help pages) for `x86_64-unknown-linux-gnu`, `x86_64-unknown-linux-musl`, `aarch64-unknown-linux-gnu`, `x86_64-apple-darwin`, and `aarch64-apple-darwin`:

```console
$ curl -L https://github.com/conao3/rust-awscli/releases/latest/download/awsr-<target>.tar.gz | tar xz
```

### Cargo

```console
$ cargo install awsr
```

Pulls vendored service models from `awsr-models`, `awsr-models-services-a-l`, and `awsr-models-services-m-z`. Help pages are formatted on first use with the installed `groff` (or `mandoc`).

### Nix

```console
$ nix profile install github:conao3/rust-awscli
```

## Documentation

- [Reference](docs/reference.md): shell completion (bash, zsh, fish), benchmark methodology, help-page caching, differential testing (`awsr-difftest`), and release workflow.

## Development

```console
$ nix develop
$ make check
```

Pagination integration tests run against a loopback fixture with signing disabled and make no AWS network calls.

## License

Apache-2.0. Embedded service models come from [aws/aws-cli](https://github.com/aws/aws-cli) (Apache-2.0).
