//! One-turn pipe contract for a future host adapter. There is deliberately no
//! spawn function. Until a host can enforce its bounds it cannot run a provider.
use super::{Request, validate};
use serde::Serialize;
use std::io::{self, Write};

#[derive(Serialize)]
pub struct PipePlan {
    pub stdin: &'static str,
    pub stdout: &'static str,
    pub stderr: &'static str,
    pub timeout_ms: u64,
    pub inherit_env: bool,
    pub shell: bool,
    pub require_process_tree: bool,
}

/// A caller may prepare the request but may never pass an effective PATH,
/// credentials, or executable/option overrides taken from the incoming job.
pub fn pipe_plan(req: &Request) -> Result<PipePlan, &'static str> {
    validate(req)?;
    Ok(PipePlan {
        stdin: "one_user_event_then_close",
        stdout: "bounded_ndjson",
        stderr: "owner_only_diagnostics",
        timeout_ms: req.timeout_ms,
        inherit_env: false,
        shell: false,
        require_process_tree: true,
    })
}

pub fn write_turn(req: &Request, destination: &mut impl Write) -> io::Result<()> {
    validate(req).map_err(io::Error::other)?;
    let input = serde_json::json!({"event":"user","message":{"content":req.prompt}});
    serde_json::to_writer(&mut *destination, &input)?;
    destination.write_all(b"\n")?;
    destination.flush()
}

#[derive(Clone, Copy)]
pub enum StopReason {
    Cancel,
    Deadline,
}

/// A signal request, timeout, or exit of the immediate process by itself
/// does not demonstrate that the entire execution tree has stopped.
pub fn confirmed_stop(
    reason: StopReason,
    tree_gone: bool,
    pipes_drained: bool,
) -> (&'static str, Option<&'static str>) {
    if !tree_gone || !pipes_drained {
        return ("unknown", Some("cancel_unconfirmed"));
    }
    match reason {
        StopReason::Cancel => ("canceled", None),
        StopReason::Deadline => ("timed_out", None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stopping_needs_process_tree_and_pipe_evidence() {
        for reason in [StopReason::Cancel, StopReason::Deadline] {
            for (tree, pipes) in [(false, false), (true, false), (false, true)] {
                assert_eq!(
                    confirmed_stop(reason, tree, pipes),
                    ("unknown", Some("cancel_unconfirmed"))
                );
            }
        }
        assert_eq!(
            confirmed_stop(StopReason::Cancel, true, true),
            ("canceled", None)
        );
        assert_eq!(
            confirmed_stop(StopReason::Deadline, true, true),
            ("timed_out", None)
        );
    }
}
