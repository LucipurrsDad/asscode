"""Trusted local policy broker for the isolated OpenCode experiment."""

import fcntl
import hashlib
import json
import os
from pathlib import Path
import stat
import subprocess
import sys
import tempfile

LIMIT = 64 * 1024
MAX_ARTIFACT_BYTES = 8 * 1024 * 1024


class ProposalDenied(Exception):
    pass


def require(condition, reason):
    if not condition:
        raise ProposalDenied(reason)


def encoded(value):
    return json.dumps(value, ensure_ascii=False, sort_keys=True)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def persist(path, value):
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as output:
        temp = Path(output.name)
        try:
            output.write(encoded(value).encode())
            output.flush()
            os.fsync(output.fileno())
            os.replace(temp, path)
            directory = os.open(path.parent, os.O_DIRECTORY)
            try:
                os.fsync(directory)
            finally:
                os.close(directory)
        finally:
            temp.unlink(missing_ok=True)


def safe_path(root, raw):
    require(isinstance(raw, str) and raw, "invalid workspace path")
    relative = Path(raw)
    require(not relative.is_absolute() and ".." not in relative.parts
            and relative.as_posix() == raw and not {".git", ".opencode"}.intersection(relative.parts),
            "path is outside the governed workspace")
    target = root
    for segment in relative.parts:
        target /= segment
        require(not target.is_symlink(), "symlink paths are not permitted")
    require(target.parent.is_dir(), "workspace directory does not exist")
    if target.exists():
        # A link count is never a reason to refuse: the write replaces this name (os.replace), so the file's other
        # hard-linked names keep their contents.
        metadata = target.stat(follow_symlinks=False)
        require(stat.S_ISREG(metadata.st_mode), "only regular workspace files are permitted")
    return target


class Broker:
    def __init__(self, config, state, manifest):
        self.config = config
        self.state = state
        self.manifest = manifest.resolve(strict=True)
        self.directory = self.manifest.parent
        self.root = Path(config["workspace"]).resolve(strict=True)
        self.binary = Path(config["binary"]).resolve(strict=True)
        require(not self.manifest.is_relative_to(self.root) and not self.binary.is_relative_to(self.root),
                "operator policy and binary must be outside the governed workspace")

    def native(self, *args, data):
        result = subprocess.run([self.binary, "policy", *args], input=data,
                                capture_output=True, timeout=7, check=False)
        if result.returncode:
            if args[0] == "validate-cases" and result.returncode == 1 and result.stdout:
                return json.loads(result.stdout)
            raise ProposalDenied(json.loads(result.stderr)["error"])
        return json.loads(result.stdout)

    def git(self, *args, check=True):
        return subprocess.run(
            ["/usr/bin/git", "-c", "core.hooksPath=/dev/null", "-c", "commit.gpgsign=false",
             "-c", "user.name=AssCode", "-c", "user.email=asscode@example.invalid", *args],
            cwd=self.root, env={"PATH": "/usr/bin:/bin", "HOME": str(self.directory),
                                "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": "/dev/null",
                                "GIT_LITERAL_PATHSPECS": "1", "LC_ALL": "C.UTF-8"},
            capture_output=True, timeout=4, check=check,
        )

    def changed(self):
        output = self.git("status", "--porcelain=v1", "-z", "--no-renames", "-uall").stdout
        return sorted(entry[3:].decode() for entry in output.split(b"\0") if entry)

    @property
    def phase(self):
        return self.config["phases"][self.state["phase"]]

    def status(self):
        current = {"state": self.state["state"], "phase_index": self.state["phase"],
                   "idle_continuations": self.state["idle"], "blocker": self.state.get("blocker")}
        if self.state["state"] == "active":
            current.update(phase=self.phase["name"], writable=self.phase["write"],
                           required_evidence=[*self.phase["required"], *self.phase.get("artifacts", {})])
        current["receipts"] = self.state["receipts"][-8:]
        return current

    def receipt(self, operation, ok, reason, **fields):
        record = {"id": len(self.state["receipts"]) + 1, "phase": self.state["phase"],
                  "operation": operation, "ok": ok, "reason": reason, **fields}
        self.state["receipts"].append(record)
        return record

    def initialize(self):
        require(self.config["phases"] and all(
            phase["required"] or phase.get("artifacts") for phase in self.config["phases"]
        ), "each phase must declare content-checked evidence")
        for phase in self.config["phases"]:
            if phase.get("kind") == "gameplay":
                receipts = [item for item in phase.get("artifacts", {}).values()
                            if item.get("kind") == "gameplay_gates"]
                require(len(receipts) == 1, "gameplay phase requires one six-gate evidence bundle")
        require(self.git("rev-parse", "--show-toplevel").stdout.decode().strip() == str(self.root),
                "governed workspace must be a Git root")
        require(not self.changed(), "baseline workspace must be clean")
        self.state["baseline"] = self.git("rev-parse", "HEAD").stdout.decode().strip()
        self.state["protected"] = {
            path: hashlib.sha256(safe_path(self.root, path).read_bytes()).hexdigest()
            for path in self.config["protected"]
        }
        self.receipt("baseline", True, "clean pre-change Git checkpoint", commit=self.state["baseline"])

    def audit(self):
        require(self.git("rev-parse", "HEAD").stdout.decode().strip() == self.state["baseline"],
                "phase baseline changed outside the broker")
        require(set(self.changed()) <= set(self.phase["write"]),
                "workspace contains edits outside this phase")
        for name, expected in self.state["protected"].items():
            path = safe_path(self.root, name)
            require(path.is_file() and hashlib.sha256(path.read_bytes()).hexdigest() == expected,
                    "protected file failed its baseline digest check")
        require(self.git("diff", "--check", "HEAD", check=False).returncode == 0,
                "Git rejected the workspace diff")
        for name in self.changed():
            content = safe_path(self.root, name).read_text()
            require(not any(label in content for label in self.phase.get("forbidden_literals", [])),
                    "configured forbidden label or validation suppression pattern found")

    def validate(self):
        self.audit()
        evidence = {}
        for name, contract in self.phase["required"].items():
            path = safe_path(self.root, name)
            require(path.is_file() and 0 < path.stat().st_size <= LIMIT, f"missing or invalid evidence: {name}")
            data = path.read_bytes()
            require(data == contract.encode(), f"trusted validator rejected: {name}")
            evidence[name] = {"sha256": digest(data)}
        if self.phase.get("artifacts"):
            require("artifact_binding" in self.state, "required evidence has no trusted producer binding")
            binding = self.state["artifact_binding"]
            require(binding["workspace"] == self.snapshot(), "trusted evidence is stale for this workspace")
            bundle = self.directory / "evidence" / str(self.state["phase"])
            for name, contract in self.phase["artifacts"].items():
                data = self.artifact(bundle, name)
                require(binding["hashes"][name] == digest(data), "trusted evidence changed after binding")
                if contract["kind"] == "gameplay_gates":
                    contract = {**contract, "workspace_revision": binding["workspace"]}
                try:
                    metrics = self.native("verify-evidence", encoded(contract), str(bundle), data=data)
                except ProposalDenied as error:
                    raise ProposalDenied(f"{name}: {error}") from error
                evidence[name] = {"sha256": digest(data), "metrics": metrics}
        return evidence

    def produce_evidence(self):
        self.audit()
        contract = self.phase["cases"]
        require(set(self.phase["artifacts"]) == {"tests.json"},
                "native case runner produces exactly tests.json")
        evidence = self.directory / "evidence"
        evidence.mkdir(mode=0o700, exist_ok=True)
        bundle = evidence / str(self.state["phase"])
        bundle.mkdir(mode=0o700, exist_ok=True)
        signature = self.snapshot()
        result = self.native("validate-cases", str(self.root), data=encoded(contract).encode())
        require(signature == self.snapshot(), "workspace changed while producing evidence")
        path = bundle / "tests.json"
        persist(path, result)
        hashes = {"tests.json": digest(self.artifact(bundle, "tests.json"))}
        self.state["artifact_binding"] = {"workspace": signature, "hashes": hashes}
        self.receipt("produce_evidence", True, "trusted controller recorded independent sandbox case results", hashes=hashes)

    def snapshot(self):
        files = [(name, digest(safe_path(self.root, name).read_bytes())) for name in self.changed()]
        return digest(encoded([self.state["baseline"], self.state["phase"], files]).encode())

    def artifact(self, bundle, name):
        path = safe_path(self.directory, str((bundle / name).relative_to(self.directory)))
        require(path.is_file() and 0 < path.stat().st_size <= MAX_ARTIFACT_BYTES,
                f"evidence file is missing, empty, or too large: {name}")
        return path.read_bytes()

    def approval(self, number):
        require(type(number) is int and 0 < number <= len(self.state["receipts"]),
                "unknown command approval request")
        receipt = self.state["receipts"][number - 1]
        require(receipt["operation"] == "approval_requested" and receipt["phase"] == self.state["phase"],
                "approval request is not for the current phase")
        return receipt

    def lifecycle(self, event):
        decision = self.native("lifecycle", data=encoded({
            "state": self.state["state"], "idle_count": self.state["idle"],
            "max_idle": self.config["max_idle"], "event": event,
        }).encode())
        action = decision["action"]
        if action != "stop":
            self.state["idle"] = decision["idle_count"]
        if action == "block":
            facts = {key: decision[key] for key in ("exit_status", "timed_out") if key in decision}
            record = self.receipt(decision["operation"], False, decision["reason"], **facts)
            self.state.update(state="blocked", blocker={
                "attempted": [decision["attempted"]], "evidence": [record["id"]],
                "blocker": decision["blocker"], "decision_needed": decision["decision_needed"],
            })
        return {"continue": action == "continue", **self.status()}

    def apply(self, operation, arguments):
        if operation == "status":
            return self.status()
        if operation == "_finish":
            return self.lifecycle({"kind": "execution_ended", **arguments})
        if operation == "idle":
            return self.lifecycle({"kind": "idle"})

        require(self.state["state"] == "active", "run does not accept further proposals")
        if operation == "_bind_evidence":
            self.audit()
            bundle = self.directory / "evidence" / str(self.state["phase"])
            require(bool(self.phase.get("artifacts")), "current phase has no external artifacts")
            hashes = {name: digest(self.artifact(bundle, name)) for name in self.phase["artifacts"]}
            self.state["artifact_binding"] = {"workspace": self.snapshot(), "hashes": hashes}
            return self.receipt("bind_evidence", True, "operator evidence bound to workspace snapshot", hashes=hashes)
        if operation == "_approve":
            receipt = self.approval(arguments["request"])
            require("decision" not in receipt, "approval request has already been decided")
            receipt["decision"] = arguments["decision"]
            return self.receipt("approval_decision", True, "operator command decision recorded", request=receipt["id"])
        if operation == "write":
            result = self.native("write", str(self.manifest), str(self.state["phase"]),
                                 data=encoded(arguments).encode())
            self.state.pop("validation", None)
            return self.receipt("write", True, "allowed workspace write", **result)
        if operation == "command":
            command = arguments.get("command")
            if command == "git status":
                return self.receipt("command", True, "registered Git inspection ran", changed=self.changed())
            require(command == "git diff --stat",
                    "unregistered command requires operator approval outside this prototype; nothing ran")
            if "approval" not in arguments:
                return self.receipt("approval_requested", False, "operator approval required; nothing ran",
                                    command=command)
            receipt = self.approval(arguments["approval"])
            require(receipt["command"] == command and receipt.get("decision") == "allow"
                    and not receipt.get("consumed"), "no unused operator approval for this command")
            receipt["consumed"] = True
            self.git("diff", "--stat", "HEAD")
            return self.receipt("command", True, "approved Git inspection ran", approval=receipt["id"])
        if operation == "validate":
            if self.phase.get("cases"):
                self.produce_evidence()
            evidence = self.validate()
            record = self.receipt("validate", True, "trusted validation and scope audit passed", evidence=evidence)
            self.state["validation"] = record["id"]
            return record
        if operation == "complete":
            require("validation" in self.state, "completion requires a passing validator receipt")
            receipt = self.state["receipts"][self.state["validation"] - 1]
            require(receipt["phase"] == self.state["phase"] and receipt["evidence"] == self.validate(),
                    "validation receipt does not match current phase evidence")
            require(bool(self.changed()), "no workspace changes to checkpoint")
            self.git("add", "--", *self.changed())
            self.git("commit", "-m", f"Checkpoint: {self.phase['name']}")
            commit = self.git("rev-parse", "HEAD").stdout.decode().strip()
            record = self.receipt("complete", True, "phase audited and checkpointed",
                                  validator=receipt["id"], commit=commit)
            self.state.update(baseline=commit, phase=self.state["phase"] + 1, idle=0)
            self.state.pop("validation")
            self.state.pop("artifact_binding", None)
            if self.state["phase"] == len(self.config["phases"]):
                self.state["state"] = "waiting_review"
            return {**record, "next": self.status()}
        if operation == "blocker":
            attempts, refs = arguments.get("attempted"), arguments.get("evidence")
            require(isinstance(attempts, list) and 0 < len(attempts) <= 8
                    and all(isinstance(item, str) and 0 < len(item.strip()) <= 512 for item in attempts),
                    "blocker requires attempted actions")
            require(isinstance(refs, list) and 0 < len(refs) <= 8
                    and all(type(number) is int and 0 < number <= len(self.state["receipts"]) for number in refs)
                    and any(not self.state["receipts"][number - 1]["ok"]
                            and self.state["receipts"][number - 1]["phase"] == self.state["phase"] for number in refs),
                    "blocker must cite a failed broker receipt from this phase")
            for field in ("blocker", "decision_needed"):
                require(isinstance(arguments.get(field), str) and 0 < len(arguments[field].strip()) <= 1024,
                        f"blocker requires {field}")
            self.state.update(state="blocked", blocker={key: arguments[key]
                for key in ("attempted", "evidence", "blocker", "decision_needed")})
            return self.receipt("blocker", True, "structured blocker recorded")
        raise ProposalDenied("unknown proposal")


def main(manifest, request):
    config = json.loads(manifest.read_text())
    directory = manifest.parent
    state_path = directory / "status.json"
    with (directory / "run.lock").open("a+b") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        fresh = not state_path.exists()
        state = ({"session": request["session"], "phase": 0, "idle": 0, "state": "active",
                  "receipts": [], "manifest": hashlib.sha256(manifest.read_bytes()).hexdigest()}
                 if fresh else json.loads(state_path.read_text()))
        require(state["session"] == request["session"], "broker belongs to another OpenCode session")
        require(state["manifest"] == hashlib.sha256(manifest.read_bytes()).hexdigest(),
                "operator manifest changed during the run")
        broker = Broker(config, state, manifest)
        if fresh:
            broker.initialize()
        try:
            response = broker.apply(request["operation"], request["input"])
        except (ProposalDenied, OSError, UnicodeError, subprocess.SubprocessError) as error:
            reason = str(error) if isinstance(error, ProposalDenied) else "workspace or validator operation failed"
            response = broker.receipt(request["operation"], False, reason)
        persist(state_path, state)
        return response


if __name__ == "__main__":
    try:
        if len(sys.argv) == 6 and sys.argv[2] == "--decide":
            require(sys.argv[5] in ("allow", "reject"), "invalid approval decision")
            request = {"session": sys.argv[3], "operation": "_approve",
                       "input": {"request": int(sys.argv[4]), "decision": sys.argv[5]}}
        elif len(sys.argv) == 4 and sys.argv[2] == "--bind-evidence":
            request = {"session": sys.argv[3], "operation": "_bind_evidence", "input": {}}
        else:
            request = json.loads(sys.stdin.buffer.read(256 * 1024))
            require(len(sys.argv) == 2 and not request["operation"].startswith("_"),
                    "operator decisions cannot be submitted through the proposal channel")
        print(encoded(main(Path(sys.argv[1]), request)))
    except ProposalDenied as error:
        print(encoded({"ok": False, "reason": str(error), "continue": False}))
