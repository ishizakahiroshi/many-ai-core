use many_ai_core::{self as core, Request};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{self, Read};
use std::process::ExitCode;

#[cfg(feature = "fixture-provider")]
#[path = "fixture/process.rs"]
mod fixture;

#[derive(Deserialize)]
struct PreflightInput {
    request: Request,
    evidence: core::preflight::HostEvidence,
}

#[derive(Deserialize)]
struct Capture {
    protocol_version: u32,
    run_id: String,
    exit_code: Option<i32>,
    stderr_empty: bool,
    result: Option<Value>,
}

fn from_stdin<T: serde::de::DeserializeOwned>() -> Result<T, &'static str> {
    let mut bytes = Vec::new();
    io::stdin()
        .take((core::INPUT_LIMIT + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| "input_error")?;
    if bytes.len() > core::INPUT_LIMIT {
        return Err("input_too_large");
    }
    serde_json::from_slice(&bytes).map_err(|_| "invalid_request")
}

fn execute(args: &[&str]) -> Result<Value, &'static str> {
    match args {
        #[cfg(all(feature = "fixture-provider", windows))]
        ["run-fixture", "--controlled-stdin", "--events", "ndjson"] => fixture::run_controlled(),
        #[cfg(feature = "fixture-provider")]
        ["run-fixture", "--request-stdin", "--events", "ndjson"] => {
            let request: fixture::FixtureRequest = from_stdin()?;
            serde_json::to_value(fixture::run(&request)?).map_err(|_| "protocol_error")
        }
        ["inspect-receipt", "--run-id", id] => {
            let mut text = String::new();
            io::stdin()
                .take((core::INPUT_LIMIT + 1) as u64)
                .read_to_string(&mut text)
                .map_err(|_| "input_error")?;
            Ok(json!({"outcome": core::core_receipt::outcome(&text, id)?}))
        }
        ["claude-launch-plan", "--request-stdin"] => {
            let req: core::claude_launch::PlanRequest = from_stdin()?;
            serde_json::to_value(core::claude_launch::plan(&req)?).map_err(|_| "protocol_error")
        }
        ["claude-result-status", "--request-stdin"] => {
            let req: core::claude_launch::ResultEvidence = from_stdin()?;
            Ok(
                json!({"protocol_version":core::PROTOCOL, "outcome":core::claude_launch::result_status(&req)?}),
            )
        }
        ["pipe-plan", "--request-stdin"] => {
            let req: Request = from_stdin()?;
            serde_json::to_value(core::process::pipe_plan(&req)?).map_err(|_| "protocol_error")
        }
        ["preflight", "--request-stdin"] => {
            let input: PreflightInput = from_stdin()?;
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|_| "clock_unavailable")?
                .as_millis()
                .try_into()
                .map_err(|_| "clock_unavailable")?;
            serde_json::to_value(core::preflight::preflight(
                &input.request,
                &input.evidence,
                now,
            )?)
            .map_err(|_| "protocol_error")
        }
        ["version", "--json"] => {
            Ok(json!({"protocol_version":core::PROTOCOL,"version":env!("CARGO_PKG_VERSION")}))
        }
        ["providers", "--json"] => {
            Ok(json!({"protocol_version":core::PROTOCOL,"providers":core::registry::providers()?}))
        }
        ["doctor", "--json"] => Ok(
            json!({"protocol_version":core::PROTOCOL,"state":"unknown","source":"no_accepted_host"}),
        ),
        [
            query @ ("models" | "usage"),
            "--provider",
            "antigravity",
            "--json",
        ] => Ok(
            json!({"protocol_version":core::PROTOCOL,"query":query,"state":"unknown","observed_at":null,"source":"no_probe"}),
        ),
        ["run", "--request-stdin", "--events", "ndjson"] => {
            let req: Request = from_stdin()?;
            serde_json::to_value(core::run(&req)?).map_err(|_| "protocol_error")
        }
        ["classify-capture", "--request-stdin"] => {
            let req: Capture = from_stdin()?;
            if req.protocol_version != u32::from(core::PROTOCOL) {
                return Err("protocol_mismatch");
            }
            serde_json::to_value(core::classify_capture(
                &req.run_id,
                req.exit_code,
                req.stderr_empty,
                req.result.as_ref(),
            )?)
            .map_err(|_| "protocol_error")
        }
        _ => Err("unsupported_command"),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    #[cfg(feature = "fixture-provider")]
    if let ["internal-fixture-provider", scenario] = args.as_slice() {
        return fixture::serve(scenario);
    }
    #[cfg(all(feature = "fixture-provider", windows))]
    if args.as_slice() == ["internal-fixture-grandchild"] {
        std::thread::sleep(std::time::Duration::from_secs(10));
        return ExitCode::SUCCESS;
    }
    match execute(&args) {
        Ok(out) => {
            println!("{out}");
            if out
                .get("outcome")
                .and_then(Value::as_str)
                .is_some_and(|outcome| outcome != "success")
            {
                ExitCode::from(1)
            } else {
                ExitCode::SUCCESS
            }
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(2)
        }
    }
}
