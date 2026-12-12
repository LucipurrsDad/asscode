"""Offline checks of AssCode's web helper (crates/asscode-mcp/web/asscode_web.py): every redirect is checked again,
the connection goes to the address that was checked, and non-public targets are refused. A throwaway HTTP server
on 127.0.0.1 runs for the duration of the test only; the test marks exactly that address as "public"."""

import http.server
import importlib.util
import io
import json
import os
import socket
import sys
import threading
from contextlib import redirect_stdout

HERE = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("asscode_web", os.path.join(HERE, "..", "crates", "asscode-mcp", "web", "asscode_web.py"))
web = importlib.util.module_from_spec(spec)
spec.loader.exec_module(web)


class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):  # noqa: N802 - http.server naming
        if self.path.startswith("/to-private"):
            self.send_response(302)
            self.send_header("Location", f"http://127.0.0.2:{self.server.server_port}/secret")
            self.end_headers()
        elif self.path.startswith("/to-name"):
            self.send_response(302)
            self.send_header("Location", "http://internal.test/secret")
            self.end_headers()
        else:
            body = b"public page"
            self.send_response(200)
            self.send_header("Content-Type", "text/plain; charset=utf-8")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

    def log_message(self, *args):
        pass


def run(url):
    out = io.StringIO()
    try:
        with redirect_stdout(out):
            web.fetch(url)
    except SystemExit:
        pass
    return json.loads(out.getvalue())


def main():
    server = http.server.HTTPServer(("127.0.0.1", 0), Handler)
    port = server.server_port
    threading.Thread(target=server.serve_forever, daemon=True).start()
    real_public, real_lookup = web.public, socket.getaddrinfo
    web.public = lambda address: address == "127.0.0.1"
    # "public.test" is our page on 127.0.0.1; "internal.test" resolves to a private address.
    def lookup(host, *args, **kwargs):
        if host == "public.test":
            return [(socket.AF_INET, socket.SOCK_STREAM, 6, "", ("127.0.0.1", port))]
        if host == "internal.test":
            return [(socket.AF_INET, socket.SOCK_STREAM, 6, "", ("10.1.2.3", 80))]
        return real_lookup(host, *args, **kwargs)
    socket.getaddrinfo = lookup
    failures = []
    try:
        ok = run(f"http://public.test:{port}/")
        if ok.get("text") != "public page" or ok.get("status") != 200:
            failures.append(f"a public page is fetched: {ok}")
        refused = run(f"http://public.test:{port}/to-private")
        if "error" not in refused or "127.0.0.2" not in refused["error"]:
            failures.append(f"a redirect to a private address is refused: {refused}")
        refused = run(f"http://public.test:{port}/to-name")
        if "error" not in refused or "10.1.2.3" not in refused["error"]:
            failures.append(f"a redirect to a name that resolves privately is refused: {refused}")
        web.public = real_public
        for url in ("http://127.0.0.1/", "http://[::1]/", "http://192.168.0.1/", "http://169.254.169.254/", "file:///etc/passwd", "http://u:p@example.com/"):
            refused = run(url)
            if "error" not in refused:
                failures.append(f"{url} is refused: {refused}")
    finally:
        web.public, socket.getaddrinfo = real_public, real_lookup
        server.shutdown()
    if failures:
        print("FAILED:\n" + "\n".join(failures))
        sys.exit(1)
    print("web helper: 9 checks passed")


if __name__ == "__main__":
    main()
