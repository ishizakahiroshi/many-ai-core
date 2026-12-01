# many-ai-core

This local candidate exposes protocol v1 for provider availability and outcome
classification. The CLI and library share the implementation. The host still
owns the process, credential isolation, billing limits, and authorization.

- `version --json`, `providers --json`, `doctor --json` inspect capabilities without starting any provider.
- `models --provider antigravity --json` and `usage --provider antigravity --json` return the explicitly unknown state until a supported probe is accepted.
- `run --request-stdin --events ndjson` validates a v1 request and returns a terminal review result for a host awaiting billing/permission acceptance. No live provider adapter is enabled.
- `classify-capture --request-stdin` accepts one captured result like `fixtures/capture.json` and emits only the terminal status. A successful provider response requires independent artifact verification. Consumers must check version, run ID, outcome, and exit code.

`src/framing.rs` originates from many-ai-cli at commit
`9ffaa297ba9cf5dd8176280de19ceeb6d8ffc14c`, under the included MIT license.
Its former public API is retained by the CLI consumer. The capture adapter
follows [the official JSON envelope](https://antigravity.google/docs/cli/headless/).

The `providers` result also lists the seven existing CLI manifests from the same
commit. Their declarative data identifies migration work and cannot authorize
Core execution. `preflight --request-stdin` accepts a request and non-secret
observations (`src/preflight.rs`) from a trusted caller. It reports stale or
wrong profiles, unknown or alternate billing, missing bounds, and quota. Even
a consistent observation remains on hold pending host acceptance. Its proposed
arguments use the official unmodified CLI with a one-turn stream on stdin.

Run `python scripts/check-consumer.py --cli <many-ai-cli-checkout>` from the
Core checkout for a static comparison of the maintained files. It checks both
working copies against the seven Git blobs at the import commit, both registry
inclusion lists, and the vendored Core framing bytes used by the CLI.
