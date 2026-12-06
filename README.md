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
wrong profiles, a grant not bound to this host, OS user and project directory,
unknown or alternate billing, a missing time limit or pinned model, and quota. Even
a consistent observation remains on hold pending host acceptance. Its proposed
arguments use the official unmodified CLI with a one-turn stream on stdin.

Run `python scripts/check-consumer.py --cli <many-ai-cli-checkout>` from the
Core checkout for a static comparison of the maintained files. It checks both
working copies against the seven Git blobs at the import commit, the pinned
shared catalog implementation, and the vendored Core framing bytes used by the CLI.

Core owns the built-in IDs, ordered manifest reader and recursive definition
overlay in `src/provider_contract.rs`. Both products compile that source,
using their own embedded asset paths. The CLI supplies its historical wire
decoder and keeps its runtime, layer ordering, custom definitions, distribution
policy and capability validation. Both its registry and revision history use the
same overlay function. For standalone builds the CLI pins the catalog, seven
manifests, receipt reader and event contract to the Core revision recorded in
`rust/assets/provider/core-contract.rev`.
From a committed Core checkout, `python scripts/check-consumer.py --cli CLI --sync-cli`
refreshes these files and the revision, then checks them. It requires no network
or Cargo path outside the building repository. A published crate could replace
this pinned source once its release and consumer migration are approved.

### Existing provider launch paths

The registry and interactive wrapper use the pinned launch and session modules
for executable candidates, argument order, model and effort options, profile
validation, and supported history and ACP conventions. The consumer resolves
executables, owns the PTY and manages account access. OpenCode permission
documents are constructed in Core. The wrapper owns filesystem locking,
recovery and conflict handling. The permission document never loosens an
existing rule: looser rules, including agent overrides, are raised to the
requested level, and denied bash patterns are repeated wherever a later rule
could override them. A prompt passed as an argument that starts with `-` gets
a leading space, so the provider's CLI cannot read it as an option.

For Claude print workers, `claude-launch-plan --request-stdin` takes a v1
object with `billing: "explicit_api_key"`, `output_format` (`json` or
`stream-json`) and `permission_mode` (`default`, `acceptEdits` or `plan`).
Include `protocol_version: 1`. The result supplies argv and environment
variable names. Keep the actual credential, prompt, cwd, attachments and
tool-denial paths in the host. The `claude-result-status` command accepts
structural evidence about the terminal record and returns its classification.
Use the host's evidence of completed work before marking a task done.

The CLI compiles the pinned Rust source. The picker can opt in to the same
contract by setting `LOCAL_WORKER_CLAUDE_PLANNER=core` with a fixed Core
binary path and SHA-256. Install the binary at an owner-controlled path.
After pending work has stopped, select the previous accepted binary and digest
together or select the picker's legacy planner. A planner or checksum failure
stops that job.

`pipe-plan --request-stdin` describes stdin, stdout, stderr, environment and
process containment requirements without starting a command or echoing the
prompt. `write_turn` uses one official JSON user event. A host adapter must
complete the write, close stdin, read output within the limit and positively
verify teardown of the entire process tree. Signaling the parent or receiving
its exit code is insufficient to confirm cancellation or timeout.

`inspect-receipt --run-id ID` checks v1 NDJSON from stdin, including its
identity, sequence and terminal outcome. A v1 stream that records a permission
request or denial can end with a review or failure outcome. A subsequent
success contradicts that evidence because v1 has no permission-grant event.
The CLI consumer exposes the same
reader as `many-ai-cli provider inspect-core-receipt ID`. The picker only
accepts the terminal-only subset for its trusted fixture. Pass both checkout
paths to `scripts/check-consumer.py --cli CLI --iris IRIS` to check all copies.

## Offline process acceptance

The opt-in Cargo feature `fixture-provider` adds `run-fixture --request-stdin
--events ndjson`. It accepts only a run ID and one of six synthetic cases,
for example `{"run_id":"example-001","case":"success"}`. Core starts another
copy of itself with a cleared environment, writes one fixed user turn over
stdin, closes the pipe, and classifies the child output and exit status.
These six cases have fixed small output and create no descendants. The deadline
case kills and reaps this child. Other cases cover semantic errors, stderr
diagnostics, nonzero exits and empty output. The default build excludes the
fixture commands. Live `run` retains its preflight hold in both builds.

Build one Core binary with `cargo build --locked` and another in a separate
target directory with `cargo build --locked --features fixture-provider`.
Pass the resulting executables and the matching CLI binary to
`python scripts/check-fixture.py --default-core DEFAULT --core FIXTURE --cli CLI`.
The check sends Core's exact NDJSON bytes to the CLI receipt reader and checks
both exit codes. It uses a temporary home and passes no provider credentials.

On Windows the fixture build also supports `run-fixture --controlled-stdin
--events ndjson`. Each input frame is one JSON line. Start with
`{"run_id":"example-001","case":"tree_cancel"}`. Core creates a suspended worker,
assigns it to a kill-on-close Job Object, then resumes it. The worker starts
one fixed sleeping grandchild. A start event identifies both live Job members.
Write `{"run_id":"example-001","control":"cancel"}` to request cancellation or
select `tree_deadline` in the initial frame to test the deadline. Core checks the
Job count reaches zero and drains both pipes before reporting the terminal event.
The Windows acceptance script independently opens both process handles before
the stop, observes both handles signaled afterwards and checks the CLI receipt.
It also tests an incorrect cancel ID and termination of the owning Core process.
These measurements apply only to the compiled-in Windows fixture.
