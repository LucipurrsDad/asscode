#!/usr/bin/env python3
"""CI only: answers Ollama's model list on 127.0.0.1:11434 so the desktop test sees one working provider.

It never generates anything; the desktop test queues jobs but never runs them. Loopback only, disposable runner.
"""
import http.server
import json


class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path == "/api/tags":
            body = json.dumps({"models": [{"name": "ci-fake:1b", "size": 1}]}).encode()
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
        else:
            self.send_error(404)

    def log_message(self, *args):
        pass


http.server.HTTPServer(("127.0.0.1", 11434), Handler).serve_forever()
