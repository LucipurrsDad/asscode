"""Real supervisor and queue, synthetic depleted meter, no provider requests."""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time

binary = Path(os.environ.get('ASSCODE_TEST_BINARY', Path(__file__).resolve().parents[1] / 'target/debug/asscode'))
with tempfile.TemporaryDirectory(prefix='gate5-') as temp:
    root = Path(temp)
    store = root / 'store'
    store.mkdir(mode=0o700)
    runtime = root / 'runtime'
    meter = runtime / 'usage-meter'
    meter.mkdir(parents=True)
    config = root / 'config/asscode'
    config.mkdir(parents=True)
    (config / 'providers.toml').write_text('admission="usage-meter"\nmin_remaining_percent=5\n')
    env = dict(HOME=temp, PATH='/usr/bin:/bin', XDG_CONFIG_HOME=str(config.parent), XDG_RUNTIME_DIR=str(runtime))
    tools = [dict(key=key, updated=time.time(), credits_enabled=False, windows=[dict(label='week', remaining=2)]) for key in ('claude', 'codex')]
    (meter / 'state.json').write_text(json.dumps(dict(ai=dict(limits=dict(tools=tools)))))
    prompt = root / 'prompt'
    prompt.write_text('Must never reach a provider')
    for provider in ('claude', 'openai'):
        step = dict(kind='provider', provider=provider, prompt=str(prompt), model=None, timeout_secs=15)
        task = dict(key=provider, title='reserve test', priority='normal', steps=[step])
        subprocess.run([binary, 'queue', 'add', store], input=json.dumps(task), text=True, env=env, check=True, stdout=subprocess.DEVNULL)
    with subprocess.Popen([binary, 'serve', store, '2'], env=env) as supervisor:
        try:
            for _ in range(150):
                exits = list(store.glob('attempts/*/exit.json'))
                if len(exits) == 2:
                    break
                time.sleep(0.1)
            assert len(exits) == 2
            for path in exits:
                result = json.loads(path.read_text())
                assert result['status'] == 'blocked' and '2.0% left' in result['detail'], result
                assert '2.0% left' in path.with_name('usage.txt').read_text()
                assert not path.with_name('result.json').exists()
                print(path.with_name('task').read_text(), 'blocked below reserve before transport')
            listing = json.loads(subprocess.check_output([binary, 'queue', 'list', store], env=env))
            rows = listing if isinstance(listing, list) else listing['tasks']
            assert [row['state'] for row in rows] == ['blocked', 'blocked']
        finally:
            if supervisor.poll() is None:
                supervisor.terminate()
            assert supervisor.wait(timeout=10) == 0
