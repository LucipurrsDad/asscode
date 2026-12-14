"""Opt-in installed desktop test. Uses two plan jobs and two advisory reviews.

Adapted from scripts/e2e-job.sh. Keep the scratch store and branches for owner inspection.
No approval or merge is performed. No account material is read by this test.
"""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time
import tomllib


def require(condition, message):
    if not condition:
        raise SystemExit(message)


def run():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--use-included-plan', action='store_true', required=True)
    parser.add_argument('--bin', type=Path, default=Path.home() / '.local/bin')
    args = parser.parse_args()
    cli = args.bin.resolve() / 'asscode'
    desktop = cli.with_name('asscode-desktop')
    data = Path(os.environ.get('XDG_DATA_HOME', Path.home() / '.local/share')) / 'asscode'
    config = Path(os.environ.get('XDG_CONFIG_HOME', Path.home() / '.config')) / 'asscode/providers.toml'
    require(cli.is_file() and desktop.is_file(), 'Installed CLI and desktop required')
    require(Path('/usr/bin/rust-analyzer').is_file(), 'Missing /usr/bin/rust-analyzer')
    require(config.exists() and tomllib.loads(config.read_text()).get('admission') == 'usage-meter',
            'This test requires strict Usage Meter admission')
    qualification = data / 'qualification.json'
    require(qualification.is_file(), 'Run asscode qualify on the installed build first')
    reports = json.loads(qualification.read_text())['clis']
    providers = {'claude': 'openai', 'openai': 'claude'}
    for provider in providers:
        report = reports.get(provider, {})
        require(report.get('passed') and all(report['tools'].get(t) for t in ('job_status', 'lsp', 'edit_file', 'bash')),
                f'{provider} needs qualified tools')
    cache = Path.home() / '.cache/asscode-e2e'
    cache.mkdir(parents=True, exist_ok=True)
    root = Path(tempfile.mkdtemp(prefix='gate5-', dir=cache))
    print('Retained scratch evidence', root, flush=True)
    store = root / 'data/asscode'
    store.mkdir(parents=True, mode=0o700)
    shutil.copyfile(qualification, store / qualification.name)
    (store / 'codex').symlink_to(data / 'codex', target_is_directory=True)
    env = dict(os.environ, XDG_DATA_HOME=str(root / 'data'))
    repo = root / 'app'
    (repo / 'src').mkdir(parents=True)
    policy = root / 'policy.toml'
    policy.write_text(f'version=1\nworkspace={json.dumps(str(repo))}\n')
    (repo / '.gitignore').write_text('/target\n/Cargo.lock\n')
    (repo / 'Cargo.toml').write_text('[package]\nname="gate"\nversion="0.1.0"\nedition="2021"\n')
    (repo / 'src/lib.rs').write_text('pub fn add(a:i32,b:i32)->i32 { a-b }\n#[test] fn sum(){assert_eq!(add(2,3),5);}\n')

    def git(*args):
        return subprocess.check_output(['/usr/bin/git', '-c', 'core.hooksPath=/dev/null', '-c', 'user.name=Gate',
                                        '-c', 'user.email=gate@localhost', *args], cwd=repo, text=True,
                                       env={'PATH': '/usr/bin', 'GIT_CONFIG_NOSYSTEM': '1'}).strip()

    git('init', '-q')
    git('add', '.')
    git('commit', '-qm', 'fixture')
    base = git('rev-parse', 'HEAD')
    prompt = root / 'prompt'
    prompt.write_text('Use job_status to save an active plan, read the allowance, and mark steps done after testing. '
                      'Use lsp diagnostics, definition and references on src/lib.rs at line 0 character 8. '
                      'Fix the add bug with edit_file and run exactly cargo test with bash. '
                      'Include Linux, GPU and network settings and allowance left in your evidence. Follow the final JSON contract.')
    for provider, reviewer in providers.items():
        step = dict(kind='provider', provider=provider, reviewer=reviewer, repository=str(repo),
                    prompt=str(prompt), policy=str(policy), timeout_secs=900)
        task = dict(key=provider, title='Gate 5 ' + provider, priority='normal', steps=[step])
        subprocess.run([cli, 'queue', 'add', store], input=json.dumps(task), text=True, check=True, env=env)
    with subprocess.Popen([desktop, '--supervise', store], env=env) as supervisor:
        try:
            deadline = time.monotonic() + 1800
            parallel = False
            while time.monotonic() < deadline:
                require(supervisor.poll() is None, 'Desktop supervisor exited early')
                rows = json.loads(subprocess.check_output([cli, 'queue', 'list', store], env=env))
                states = [r['state'] for r in (rows if isinstance(rows, list) else rows['tasks'])]
                parallel |= states == ['running', 'running']
                if all(s not in ('queued', 'starting', 'running') for s in states):
                    break
                time.sleep(1)
            require(states == ['waiting_review', 'waiting_review'] and parallel, f'Check supervisor states {states}, parallel={parallel}')
            require(git('rev-parse', 'HEAD') == base and not git('status', '--porcelain'), 'Source changed')
            attempts = {p.read_text(): p.parent for p in store.glob('attempts/*/task')}
            for provider, reviewer in providers.items():
                job = attempts[provider]
                def read(name):
                    return json.loads((job / name).read_text())
                require(read('exit.json')['status'] == 'done' and read('contract.json')['passing_check'], 'Missing verified check')
                require(read('isolation.json')['base'] == base and 'a+b' in (job / 'branch.diff').read_text().replace(' ', ''), 'Missing isolated fix')
                require(read('review/result.json')['provider'] == reviewer and (job / 'review.txt').stat().st_size, 'Missing second provider')
                require(not (job / 'review/mcp-job.json').exists(), 'Reviewer received tools')
                require(read('plan.json') and all(s['status'] == 'done' for s in read('plan.json')), 'Incomplete plan')
                require('% left' in (job / 'usage.txt').read_text(), 'Missing reading')
                calls = [json.loads(line) for line in (job / 'tools.jsonl').read_text().splitlines()]
                operations = {c['args']['operation'] for c in calls if c['tool'] == 'lsp' and c['verdict'] == 'ok'}
                require(operations == {'diagnostics', 'definition', 'references'}, 'Missing language server calls')
                require(all(word in read('result.json')['answer'].lower() for word in ('linux', 'gpu', 'network', '%')), 'Check environment answer')
                subprocess.run([cli, 'evidence', store, provider], check=True, env=env)
                print(provider, 'waiting for owner review')
        finally:
            if supervisor.poll() is None:
                supervisor.terminate()
            require(supervisor.wait(timeout=35) == 0, 'Supervisor shutdown failed')


if __name__ == '__main__':
    run()
