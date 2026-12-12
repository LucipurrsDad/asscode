"""Operator-side session supervision for the offline policy proof."""

import json
import os
from pathlib import Path
import subprocess
import sys

from broker import main as broker


def supervise(manifest, session, model, prompt):
    workspace = json.loads(manifest.read_text())["workspace"]
    request = {"session": session, "operation": "status", "input": {}}
    before = broker(manifest, request)
    if before["state"] != "active":
        return before
    status, timed_out = None, False
    try:
        process = subprocess.run(
            ["/usr/bin/opencode", "run", "--standalone", "--session", session, "--model", model, prompt],
            cwd=workspace, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
            timeout=45, check=False,
        )
        status = process.returncode
    except subprocess.TimeoutExpired:
        timed_out = True
    except OSError:
        pass
    return broker(manifest, {
        "session": session, "operation": "_finish", "input": {"exit_status": status, "timed_out": timed_out},
    })


if __name__ == "__main__":
    # This fixture supervisor never consumes host account state. The reproducible
    # suite sets this in its network-isolated namespace, with a loopback provider.
    if os.environ.get("ASSCODE_POLICY_FIXTURE") != "1":
        raise SystemExit("Use the isolated policy test; production provider admission is not implemented.")
    manifest_arg, session_arg, model_arg, prompt_arg = sys.argv[1:]
    print(json.dumps(supervise(Path(manifest_arg), session_arg, model_arg, prompt_arg)))
