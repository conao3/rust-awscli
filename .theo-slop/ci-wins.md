# Workflow execution time

## One measured opportunity

Reference runs difftest/scripts/credcompare.sh at line 116 of reference.yml. Replace the parent script's unconditional 0.500 s wait with bounded readiness checks for all four local listeners. In this VM median readiness was 0.292326 s, saving 0.207674 s per invocation against the nominal wait. This excludes queue time and applies only when the update runs scenarios. Hosted runner savings are unmeasured.

Ten fresh starts used the four stub configurations and ports from lines 21 to 30 of the script. Wall time starts after spawning the fourth process and includes launching a Python interpreter to connect sequentially to loopback ports 18799 through 18802. Retry refused connections every 10 ms up to 200 attempts per port with a 100 ms socket timeout. Check all four processes are alive and fail explicitly on timeout. The probe sends no HTTP request. Observed seconds in order follow.

```text
0.216068 0.372107 0.313400 0.396060 0.306787
0.271796 0.277865 0.310414 0.258774 0.186976
```

## Workflow coverage

- CI cancels superseded PR runs by ref. Both 30-minute jobs run in parallel. Check caches Cargo through rust-cache. Build caches Nix by the dependency derivation. The check and package outputs differ.
- Reference serializes updates with a 360-minute timeout. There is no explicit dependency cache. Cargo release commands share one workspace. The empty model list failure is a correctness issue in audit.md.
- Release serializes dispatches and sets timeouts on all six jobs. The two cross targets each compile the same pinned cross revision. There is no explicit Cargo or Nix dependency cache. Measure a cache keyed by host, toolchain and revision before counting savings. Distinct targets and the shared help artifact serve different outputs.
- No workflow sets --max-jobs 1. All uses references have version tags. No workflow or action lock changes are required for this report.
