"""Contract fixtures. These receipts do not claim to come from an Unreal run."""

from copy import deepcopy
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile

BINARY = Path(__file__).resolve().parents[1] / "target/debug/asscode"
GATES = ("implementation", "compilation", "integration", "activation", "runtime", "regression")


def verify(root):
    def artifact(name):
        data = f"synthetic gate fixture: {name}\n".encode()
        (root / name).write_bytes(data)
        return {"reference": name, "sha256": hashlib.sha256(data).hexdigest()}

    rule = {
        "kind": "gameplay_gates", "feature": "checkpoint-door", "workspace_revision": "2" * 64,
        "production_map": "/Game/Maps/City", "actors": ["City.Door"],
        "runtime_checks": ["opens after quest unlock"], "regression_checks": ["player can spawn", "existing lock still works"],
    }
    build = {"build_id": "fixture-build", "production_map": rule["production_map"]}
    run = dict(build, run_id="fixture-run", mode="production_gameplay")
    code, asset = artifact("door.cpp.snapshot"), artifact("door.asset.snapshot")
    report = {
        "feature": rule["feature"], "workspace_revision": rule["workspace_revision"],
        "implementation": {"id": "impl", "code": [code], "assets": [asset]},
        "compilation": {"id": "build", "build_id": build["build_id"], "exit_status": 0,
                        "log": artifact("build.log")},
        "integration": {"id": "integration", **build,
                        "references": [{"actor": "City.Door", "implementation": asset["reference"]}]},
        "activation": {"id": "activation", "run": dict(run), "observed_enabled": True,
                       "observation": artifact("activation.json")},
        "runtime": {"id": "runtime", "run": dict(run), "checks": [
            {"name": rule["runtime_checks"][0], "passed": True, "evidence": artifact("runtime.json")}]},
        "regression": {"id": "regression", "run": dict(run, run_id="regression-run"), "checks": [
            {"name": name, "passed": True, "evidence": artifact(f"regression-{index}.json")}
            for index, name in enumerate(rule["regression_checks"])]},
    }

    def invoke(value, code):
        result = subprocess.run(
            [BINARY, "policy", "verify-evidence", json.dumps(rule), root], input=json.dumps(value),
            text=True, capture_output=True, timeout=6,
        )
        assert result.returncode == code, (result.returncode, result.stdout, result.stderr)
        return json.loads(result.stdout if code == 0 else result.stderr)

    success = invoke(report, 0)
    assert (success["runtime_passed"], success["regression_passed"]) == (1, 2)
    for gate in GATES:
        missing = deepcopy(report)
        del missing[gate]
        assert "all six" in invoke(missing, 1)["error"]
    cases = [
        (("implementation", "assets"), [], "code and asset"),
        (("compilation", "exit_status"), 1, "successful build"),
        (("integration", "references", 0, "actor"), "DemoOnly.Door", "production actor"),
        (("activation", "run", "mode"), "editor_preview", "activation"),
        (("activation", "observed_enabled"), False, "activation"),
        (("runtime", "run", "run_id"), "other-run", "where activation was observed"),
        (("runtime", "checks", 0, "passed"), False, "runtime verification"),
        (("regression", "checks"), [], "regression"),
        (("regression", "run", "build_id"), "old-build", "verified build"),
        (("regression", "id"), "runtime", "six separate"),
        (("workspace_revision",), "9" * 64, "workspace revision"),
    ]
    for path, value, message in cases:
        invalid = deepcopy(report)
        node = invalid
        for key in path[:-1]:
            node = node[key]
        node[path[-1]] = value
        assert message in invoke(invalid, 1)["error"]
    (root / "runtime.json").write_text("artifact changed after receipt\n")
    assert "digest does not match" in invoke(report, 1)["error"]
    print(json.dumps({"all_six_gates_required": True, "invalid_cases_rejected": len(cases) + 7,
                      "production_map_build_and_run_tied_together": True,
                      "artifact_digest_checked": True, "real_gameplay_executions": 0}, indent=2))


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="asscode-gameplay-gates-", dir="/tmp/opencode") as directory:
        verify(Path(directory))
