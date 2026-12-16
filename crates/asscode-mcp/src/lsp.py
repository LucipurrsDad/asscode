"""One short-lived rust-analyzer or clangd session in the existing bash sandbox."""
import json
from pathlib import Path
import subprocess
import sys

request = json.loads(sys.argv[1])
source = Path(request['path']).resolve(strict=True)
rust = source.suffix == '.rs'
if rust:
    root = next((p for p in source.parents if (p / 'Cargo.toml').is_file()), source.parent)
    command = ['/usr/bin/rust-analyzer']
    language = 'rust'
else:
    # Let clangd resolve per-file flags from compile_commands.json, including build/.
    root = next((p for p in source.parents if any((p / name).is_file() for name in
                 ['compile_commands.json', 'build/compile_commands.json', 'CMakeLists.txt'])), source.parent)
    executable = next(p for p in ['/usr/bin/clangd', '/usr/local/bin/clangd'] if Path(p).is_file())
    command = [executable, '--background-index=false', '--log=error', '-j=2']
    language = 'c' if source.suffix == '.c' else 'cpp'
server = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE)


def send(**message):
    data = json.dumps(dict(jsonrpc='2.0', **message)).encode()
    server.stdin.write(f'Content-Length: {len(data)}\r\n\r\n'.encode() + data)
    server.stdin.flush()


def receive():
    length = 0
    while (line := server.stdout.readline()) != b'\r\n':
        if not line:
            raise RuntimeError('language server closed the connection')
        if line.lower().startswith(b'content-length:'):
            length = int(line.split(b':')[1])
    if not 0 < length <= 16 * 1024 * 1024:
        raise ValueError('invalid LSP frame length')
    return json.loads(server.stdout.read(length))


ready = False
published = None


def wait(wanted):
    global ready, published
    while True:
        msg = receive()
        method = msg.get('method')
        if method and 'id' in msg:
            send(id=msg['id'], error={'code': -32601, 'message': 'unsupported client request'})
        elif method == 'experimental/serverStatus':
            ready = msg['params']['quiescent']
        elif method == 'textDocument/publishDiagnostics' and msg['params']['uri'] == source.as_uri():
            published = msg['params']['diagnostics']
            if not rust:
                ready = True  # clangd publishes even an empty set after the first parse
        elif msg.get('id') == wanted:
            if 'error' in msg:
                raise RuntimeError(msg['error'])
            return msg['result']
        if wanted == 'ready' and ready and (request['operation'] != 'diagnostics' or published is not None):
            return published


try:
    send(id=1, method='initialize', params=dict(processId=None, rootUri=root.as_uri(),
         capabilities={'experimental': {'serverStatusNotification': True}},
         initializationOptions={'cargo': {'offline': True}, 'procMacro': {'enable': False}} if rust else {}))
    wait(1)
    send(method='initialized', params={})
    doc = {'uri': source.as_uri()}
    send(method='textDocument/didOpen', params={'textDocument': dict(doc, languageId=language, version=1, text=source.read_text())})
    result = wait('ready')
    operation = request['operation']
    if operation != 'diagnostics':
        params = dict(textDocument=doc, position=dict(line=request['line'], character=request['character']))
        if operation == 'references':
            params['context'] = {'includeDeclaration': True}
        send(id=2, method='textDocument/' + operation, params=params)
        result = wait(2)
    print(json.dumps(result))
    send(id=3, method='shutdown', params=None)
    wait(3)
    send(method='exit', params=None)
finally:
    server.stdin.close()
    server.wait(timeout=5)
