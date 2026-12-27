# Reference

## Shell completion

### bash (`~/.bashrc`)

```bash
if command -v aws_completer > /dev/null; then
    complete -C aws_completer awsr
fi
```

### zsh (`~/.zshrc`)

```zsh
autoload -Uz bashcompinit && bashcompinit
if command -v aws_completer > /dev/null; then
    complete -C aws_completer awsr
fi
```

### fish (`~/.config/fish/completions/awsr.fish` or `~/.config/fish/config.fish`)

```fish
if type -q aws_completer
    function __awsr_completer
        set -lx COMP_LINE (commandline -pc)
        set -lx COMP_POINT (string length $COMP_LINE)
        aws_completer | tr -d ' '
    end

    complete -c awsr -f -a "(__awsr_completer)"
end
```

## Benchmark methodology and help page cache

The README benchmark table shows the median wall time of the `x86_64-unknown-linux-musl` binary of the 0.2.28 release and the official AWS CLI 2.42.4 Linux installer on a cloud container with 4 vCPUs of an Intel Xeon @ 2.30GHz and groff 1.23.0. `hyperfine -N` ran each command at least 30 times against a local stub endpoint with static credentials, after checking that both CLIs print the same bytes for the API calls. A real API call adds the same network round trip to both. A second pass gave `awsr` 2.6 to 2.7 ms for the API calls and `aws` 563 to 775 ms.

To measure on your machine, pass both executables to `bench/run.sh` (requires `python3` and [hyperfine](https://github.com/sharkdp/hyperfine)), then render the chart with `bench/chart.py`:

```console
$ bench/run.sh ./awsr "$(command -v aws)" result.json
$ python3 bench/chart.py result.json 2.42.4 "<CPU>" performance.svg
```

`awsr` embeds the service models and help inputs uncompressed in a format it reads in place. A command touches only the parts it uses and parses no JSON at startup. With the formatted help pages (36 MB compressed), the flake package binary weighs 150 MiB.

The release binaries and flake package carry every help page pre-formatted by groff at build time (`make help-pages`): groff 1.23.0 on Ubuntu for release binaries and nixpkgs groff for the flake package. `awsr` prints these pages when the `groff` on `PATH` reports the same version and no `GROFF*` variable is set. Otherwise it formats the page with the installed `groff` (or `mandoc`), matching the reference CLI, and caches the result in `$XDG_CACHE_HOME/awsr/help` (or `~/.cache/awsr/help`), keyed by the page, `awsr` and `groff` binaries, and groff and locale environment variables.

## Differential testing

`awsr-difftest` (`difftest/`) runs `awsr` and the reference CLI on the same command line against a stub endpoint that responds with output generated from the operation's shape. It compares stdout, stderr, exit code, streaming output file, and recorded requests.

```console
$ make difftest        # cases in difftest/smoke.txt
$ make difftest-full   # every operation of every service, 4 seeds, json / text / table
```

`awsr-difftest` caches reference runs in `target/difftest/refcache`, keyed by the reference build and prepared case, and replays them on later runs. For a cache miss, it forks one reference process that has already loaded the CLI.

- `--refresh-ref-cache`: replaces stored runs.
- `--no-ref-cache`: runs the reference CLI for each case.
- `--no-refserver`: starts a new reference process for each run.

`difftest/exclusions.txt` lists operations that cannot be compared against a stub, with the reason for each.

## Release

The `Release` workflow bumps the version, pushes the version commit and tag, publishes the crates to crates.io, and attaches prebuilt binaries to the GitHub Release:

```console
$ gh workflow run release.yml --ref master -f version_bump=patch
```
