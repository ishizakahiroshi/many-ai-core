//! Offline acceptance only. Both ends of the pipe run this exact binary.
use many_ai_core::{Request, Terminal, classify_capture, process, validate};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{self, Read};
#[cfg(windows)]
use std::io::{BufRead, Write};
use std::process::{Child, Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

#[cfg(windows)]
mod windows_job;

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

// The worker reads one fixed event and emits at most one small line per pipe.
// The two Windows tree cases can start only our compiled-in sleeping grandchild.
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
        #[cfg(windows)]
        "tree_cancel" | "tree_deadline" => {
            let result = std::env::current_exe().and_then(|path| {
                Command::new(path)
                    .arg("internal-fixture-grandchild")
                    .env_clear()
                    .stdin(Stdio::null())
                    .spawn()?
                    .wait()
            });
            if result.is_err() {
                return ExitCode::from(2);
            }
        }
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
    let req = request(input, timeout_ms)?;
    let mut cmd = command(input)?;
    #[cfg(windows)]
    let (mut child, job) = windows_job::spawn(&mut cmd).map_err(|_| "fixture_spawn_failed")?;
    #[cfg(not(windows))]
    let mut child = cmd.spawn().map_err(|_| "fixture_spawn_failed")?;
    drop(cmd);
    write(&mut child, &req)?;
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    let expired = loop {
        match child.try_wait() {
            Ok(Some(_)) => break false,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
            Ok(None) => {
                #[cfg(windows)]
                let stop = job.terminate_checked();
                #[cfg(not(windows))]
                let stop = child.kill();
                if stop.is_err() {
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
        #[cfg(windows)]
        let gone = wait_empty(&job)?;
        // Non-Windows builds accept only the fixed child cases in CASES.
        #[cfg(not(windows))]
        let gone = true;
        let (outcome, error) = process::confirmed_stop(process::StopReason::Deadline, gone, true);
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

fn request(input: &FixtureRequest, timeout_ms: u64) -> Result<Request, &'static str> {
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
    Ok(req)
}

fn command(input: &FixtureRequest) -> Result<Command, &'static str> {
    let program = std::env::current_exe().map_err(|_| "fixture_executable_unavailable")?;
    let mut cmd = Command::new(program);
    cmd.args(["internal-fixture-provider", &input.case])
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    Ok(cmd)
}

fn write(child: &mut Child, req: &Request) -> Result<(), &'static str> {
    // Dropping the pipe after write_turn is part of the protocol: the receiver waits for EOF.
    let write = child
        .stdin
        .take()
        .ok_or("fixture_stdin_missing")
        .and_then(|mut stdin| {
            process::write_turn(req, &mut stdin).map_err(|_| "fixture_input_failed")
        });
    if let Err(error) = write {
        reap(child);
        return Err(error);
    }
    Ok(())
}

#[cfg(windows)]
fn active(job: &windows_job::OwnedJob) -> Result<u32, &'static str> {
    job.active_processes()
        .map_err(|_| "fixture_accounting_failed")
}

#[cfg(windows)]
fn wait_empty(job: &windows_job::OwnedJob) -> Result<bool, &'static str> {
    let until = Instant::now() + Duration::from_secs(2);
    while active(job)? != 0 {
        if Instant::now() >= until {
            return Ok(false);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    Ok(true)
}

#[cfg(windows)]
fn frame<T: serde::de::DeserializeOwned>() -> Result<T, &'static str> {
    let mut line = Vec::new();
    io::stdin()
        .lock()
        .take(1025)
        .read_until(b'\n', &mut line)
        .map_err(|_| "fixture_control_read")?;
    if line.len() > 1024 || !line.ends_with(b"\n") {
        return Err("invalid_fixture_control");
    }
    serde_json::from_slice(&line).map_err(|_| "invalid_fixture_control")
}

#[cfg(windows)]
pub fn run_controlled() -> Result<Value, &'static str> {
    use std::sync::mpsc;
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Control {
        run_id: String,
        control: String,
    }

    let input: FixtureRequest = frame()?;
    if !matches!(input.case.as_str(), "tree_cancel" | "tree_deadline") {
        return Err("invalid_fixture_case");
    }
    let req = request(&input, 2000)?;
    let (mut child, job) =
        windows_job::spawn(&mut command(&input)?).map_err(|_| "fixture_spawn_failed")?;
    write(&mut child, &req)?;
    let until = Instant::now() + Duration::from_millis(req.timeout_ms);
    let members = loop {
        let count = active(&job)?;
        if count >= 2 {
            break count;
        }
        if Instant::now() >= until {
            return Err("fixture_descendant_unobserved");
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let ids = job
        .fixture_member_ids()
        .map_err(|_| "fixture_member_ids_unobserved")?;
    let started = json!({"v":1,"seq":1,"event":"run_started","run_id":req.run_id,
        "fixture_active_members":members,"fixture_member_ids":ids});
    writeln!(io::stdout(), "{started}")
        .and_then(|()| io::stdout().flush())
        .map_err(|_| "fixture_receipt_failed")?;
    let reason = if input.case == "tree_cancel" {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(frame::<Control>());
        });
        match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok(Ok(control)) if control.run_id == req.run_id && control.control == "cancel" => {
                Ok(process::StopReason::Cancel)
            }
            Err(mpsc::RecvTimeoutError::Timeout) => Ok(process::StopReason::Deadline),
            _ => Err("invalid_fixture_control"),
        }
    } else {
        std::thread::sleep(until.saturating_duration_since(Instant::now()));
        Ok(process::StopReason::Deadline)
    };
    job.terminate_checked()
        .map_err(|_| "fixture_stop_unconfirmed")?;
    let gone = wait_empty(&job)?;
    if !gone {
        return Err("fixture_stop_unconfirmed");
    }
    child
        .wait_with_output()
        .map_err(|_| "fixture_drain_failed")?;
    let (outcome, error) = match reason {
        Ok(reason) => process::confirmed_stop(reason, gone, true),
        Err(error) => ("unknown", Some(error)),
    };
    Ok(
        json!({"v":1,"seq":2,"event":"run_finished","run_id":req.run_id,"outcome":outcome,"error":error,
               "fixture_active_members":0,"fixture_pipes_drained":true}),
    )
}
