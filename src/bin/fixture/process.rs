//! Offline acceptance only. Both ends of the pipe run this exact binary.
use many_ai_core::{Request, Terminal, classify_capture, process, validate};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{self, Read};
use std::process::{Child, Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

const PROMPT: &str = "one synthetic turn";
const CASES: &[&str] = &[
    "success",
    "status_error",
    "diagnostic",
    "nonzero",
    "empty",
    "deadline",
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FixtureRequest {
    run_id: String,
    case: String,
}

// The only child reads one fixed, small event and emits at most one fixed line
// per pipe. It never invokes another program, reads credentials or accesses the network.
pub fn serve(scenario: &str) -> ExitCode {
    let mut input = Vec::new();
    let expected = json!({"event":"user","message":{"content":PROMPT}});
    if io::stdin().take(1024).read_to_end(&mut input).is_err()
        || serde_json::from_slice::<Value>(&input).ok().as_ref() != Some(&expected)
        || std::env::var_os("CORE_FIXTURE_PARENT_CANARY").is_some()
    {
        return ExitCode::from(2);
    }
    match scenario {
        "deadline" => std::thread::sleep(Duration::from_secs(5)),
        "nonzero" => return ExitCode::from(7),
        "empty" => {}
        "success" | "diagnostic" | "status_error" => {
            if scenario == "diagnostic" {
                eprintln!("fixture diagnostic");
            }
            let status = if scenario == "status_error" {
                "ERROR"
            } else {
                "SUCCESS"
            };
            println!("{}", json!({"status":status,"response":"synthetic reply"}));
        }
        _ => return ExitCode::from(2),
    }
    ExitCode::SUCCESS
}

fn reap(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

pub fn run(input: &FixtureRequest) -> Result<Terminal<'_>, &'static str> {
    if !CASES.contains(&input.case.as_str()) {
        return Err("invalid_fixture_case");
    }
    let timeout_ms = if input.case == "deadline" { 30 } else { 5000 };
    let cwd = std::env::current_dir().map_err(|_| "fixture_cwd_unavailable")?;
    let req = Request {
        protocol_version: 1,
        run_id: input.run_id.clone(),
        provider: "antigravity".into(),
        mode: "headless".into(),
        billing: "subscription_required".into(),
        permission_preset: "bounded".into(),
        profile: "offline-fixture".into(),
        cwd: cwd.to_string_lossy().into_owned(),
        prompt: PROMPT.into(),
        timeout_ms,
        log_policy: "minimal".into(),
        model: None,
        effort: None,
        resume: None,
    };
    validate(&req)?;
    let program = std::env::current_exe().map_err(|_| "fixture_executable_unavailable")?;
    let mut child = Command::new(program)
        .args(["internal-fixture-provider", &input.case])
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| "fixture_spawn_failed")?;
    // Dropping the pipe after write_turn is part of the protocol: the receiver waits for EOF.
    let write = child
        .stdin
        .take()
        .ok_or("fixture_stdin_missing")
        .and_then(|mut stdin| {
            process::write_turn(&req, &mut stdin).map_err(|_| "fixture_input_failed")
        });
    if let Err(error) = write {
        reap(&mut child);
        return Err(error);
    }
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    let expired = loop {
        match child.try_wait() {
            Ok(Some(_)) => break false,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
            Ok(None) => {
                if child.kill().is_err() {
                    reap(&mut child);
                    return Err("fixture_stop_unconfirmed");
                }
                break true;
            }
            Err(_) => {
                reap(&mut child);
                return Err("fixture_wait_failed");
            }
        }
    };
    let output = child
        .wait_with_output()
        .map_err(|_| "fixture_drain_failed")?;
    if expired {
        // The compiled-in child has no descendants; wait_with_output reaps it and drains both pipes.
        let (outcome, error) = process::confirmed_stop(process::StopReason::Deadline, true, true);
        return Ok(Terminal {
            v: 1,
            run_id: &input.run_id,
            seq: 1,
            event: "run_finished",
            outcome,
            error,
        });
    }
    let envelope = serde_json::from_slice(&output.stdout).ok();
    classify_capture(
        &input.run_id,
        output.status.code(),
        output.stderr.is_empty(),
        envelope.as_ref(),
    )
}
