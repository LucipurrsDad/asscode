use anyhow::{Result, ensure};
use asscode_sandbox::{Request, run};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    io::Read,
    path::{Path, PathBuf},
    time::Duration,
};

const ADAPTER: &str = "
import json
import runpy
import sys
module = runpy.run_path(sys.argv[1])
result = module[sys.argv[2]](*json.loads(sys.argv[3]))
print(json.dumps(result, allow_nan=False))
";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Contract {
    source: PathBuf,
    function: String,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    args: Vec<Value>,
    expected: Value,
}

#[derive(Serialize)]
pub struct TestReport {
    total: usize,
    passed: usize,
    failed: usize,
    skipped: usize,
    pub exit_status: u8,
    outcomes: Vec<Outcome>,
}

#[derive(Serialize)]
struct Outcome {
    case: usize,
    passed: bool,
    code: Option<i32>,
    signal: Option<i32>,
    timed_out: bool,
    reason: &'static str,
}

pub fn python_cases(workspace: &Path, input: impl Read) -> Result<TestReport> {
    const MAX_CONTRACT: u64 = 128 * 1024;
    let mut bytes = Vec::new();
    input.take(MAX_CONTRACT + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= MAX_CONTRACT,
        "case contract exceeds byte limit"
    );
    let contract: Contract = serde_json::from_slice(&bytes)?;
    ensure!(
        (1..=32).contains(&contract.cases.len()),
        "test contract must contain 1–32 cases"
    );
    ensure!(
        contract.function.len() <= 128
            && !contract.function.is_empty()
            && contract
                .function
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_'),
        "invalid candidate function"
    );
    let mut outcomes = Vec::new();
    for (index, case) in contract.cases.iter().enumerate() {
        let input = serde_json::to_string(&case.args)?;
        ensure!(input.len() <= 8192, "case arguments exceed byte limit");
        let source = Path::new("/workspace")
            .join(&contract.source)
            .display()
            .to_string();
        let args = [
            "-I".to_owned(),
            "-B".to_owned(),
            "-c".to_owned(),
            ADAPTER.to_owned(),
            source,
            contract.function.clone(),
            input,
        ];
        let result = run(&Request {
            workspace,
            inputs: std::slice::from_ref(&contract.source),
            program: Path::new("/usr/bin/python3"),
            args: &args,
            timeout: Duration::from_secs(3),
        })?;
        let (passed, reason) = if !result.success() {
            (false, "candidate process did not complete successfully")
        } else if result.output_truncated {
            (false, "candidate response exceeded the bound")
        } else {
            match serde_json::from_str::<Value>(&result.stdout) {
                Ok(value) if value == case.expected => (true, "independent comparison passed"),
                Ok(_) => (false, "candidate response did not match"),
                Err(_) => (false, "candidate did not provide one valid JSON result"),
            }
        };
        outcomes.push(Outcome {
            case: index + 1,
            passed,
            code: result.code,
            signal: result.signal,
            timed_out: result.timed_out,
            reason,
        });
    }
    let passed = outcomes.iter().filter(|item| item.passed).count();
    let failed = outcomes.len() - passed;
    Ok(TestReport {
        total: outcomes.len(),
        passed,
        failed,
        skipped: 0,
        exit_status: u8::from(failed != 0),
        outcomes,
    })
}
