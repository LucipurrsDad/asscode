"""AssCode's web helper: one web search or one page fetch per run, printed as JSON, then exit (no server, no port).

Search uses SearXNG (https://github.com/searxng/searxng, AGPL-3.0) as a library from its own virtual environment;
SearXNG is installed separately, never bundled. Fetch refuses anything that is not public: only http and https,
never loopback, private, link-local, multicast or reserved addresses, checked for the name, for every redirect and
for the address actually connected to before the body is read.

Usage: asscode_web.py search QUERY [COUNT]
       asscode_web.py fetch URL
"""

import ipaddress
import json
import os
import re
import socket
import sys
import urllib.parse

MAX_BODY = 3 * 1024 * 1024
MAX_TEXT = 60_000
MAX_REDIRECTS = 5
TIMEOUT = 20.0


def fail(message):
    print(json.dumps({"error": message}))
    sys.exit(2)


def public(address):
    ip = ipaddress.ip_address(address)
    if isinstance(ip, ipaddress.IPv6Address) and ip.ipv4_mapped:
        ip = ip.ipv4_mapped
    return ip.is_global and not (ip.is_loopback or ip.is_private or ip.is_link_local or ip.is_multicast or ip.is_reserved or ip.is_unspecified)


def check_url(url):
    parts = urllib.parse.urlsplit(url)
    if parts.scheme not in ("http", "https"):
        fail("only http and https pages can be fetched")
    host = parts.hostname
    if not host:
        fail("the address has no host name")
    if parts.username or parts.password:
        fail("addresses with a user name or password are not fetched")
    try:
        addresses = {info[4][0] for info in socket.getaddrinfo(host, parts.port or (443 if parts.scheme == "https" else 80), proto=socket.IPPROTO_TCP)}
    except OSError as error:
        fail(f"cannot resolve {host}: {error}")
    for address in addresses:
        if not public(address.split("%")[0]):
            fail(f"{host} points to a local or private address ({address}); only public web pages are fetched")
    return parts, sorted(addresses)


def html_to_text(raw, url):
    import lxml.html  # from SearXNG's environment

    try:
        tree = lxml.html.fromstring(raw)
    except Exception:  # noqa: BLE001 - any parse failure means "not readable HTML"
        return "", ""
    for bad in tree.xpath("//script|//style|//noscript|//svg|//iframe|//template|//nav|//footer|//form"):
        bad.drop_tree()
    title = " ".join((tree.findtext(".//title") or "").split())
    lines = []
    for block in tree.iter("h1", "h2", "h3", "h4", "p", "li", "pre", "td", "th", "blockquote", "dt", "dd"):
        text = re.sub(r"\s+", " ", block.text_content()).strip()
        if text and (not lines or lines[-1] != text):
            prefix = "#" * int(block.tag[1]) + " " if block.tag in ("h1", "h2", "h3", "h4") else ""
            lines.append(prefix + text)
    if not lines:
        lines = [re.sub(r"\s+", " ", tree.text_content()).strip()]
    return title, "\n".join(lines)



def pinned_connection(parts, address):
    """A connection to the vetted address itself (never a second name lookup); TLS still checks the real host name."""
    import http.client
    import ssl

    port = parts.port or (443 if parts.scheme == "https" else 80)

    class Pinned(http.client.HTTPConnection):
        def connect(self):
            self.sock = socket.create_connection((address, port), TIMEOUT)

    class PinnedTls(http.client.HTTPSConnection):
        def connect(self):
            raw = socket.create_connection((address, port), TIMEOUT)
            self.sock = self._context.wrap_socket(raw, server_hostname=parts.hostname)

    if parts.scheme == "https":
        return PinnedTls(parts.hostname, port, timeout=TIMEOUT, context=ssl.create_default_context())
    return Pinned(parts.hostname, port, timeout=TIMEOUT)


def fetch(url):
    headers = {
        "User-Agent": "Mozilla/5.0 (X11; Linux x86_64) AssCode-fetch",
        "Accept": "text/html,text/plain,application/json;q=0.9,*/*;q=0.5",
        "Accept-Encoding": "identity",
    }
    for _ in range(MAX_REDIRECTS + 1):
        parts, addresses = check_url(url)
        connection = pinned_connection(parts, addresses[0])
        target = parts.path or "/"
        if parts.query:
            target += "?" + parts.query
        try:
            connection.request("GET", target, headers=headers)
            response = connection.getresponse()
            if response.status in (301, 302, 303, 307, 308):
                location = response.getheader("location", "")
                if not location:
                    fail("a redirect without a target")
                url = urllib.parse.urljoin(url, location)
                continue
            body = response.read(MAX_BODY + 1)
        finally:
            connection.close()
        kind = (response.getheader("content-type") or "").split(";")[0].strip().lower()
        charset = (re.search(r"charset=([\w.-]+)", response.getheader("content-type") or "") or [None, "utf-8"])[1]
        result = {"url": url, "status": response.status, "content_type": kind, "truncated": len(body) > MAX_BODY}
        body = body[:MAX_BODY]
        if kind in ("text/html", "application/xhtml+xml"):
            title, text = html_to_text(body, url)
            result["title"] = title
        elif kind.startswith("text/") or kind in ("application/json", "application/xml"):
            text = body.decode(charset, errors="replace")
        else:
            fail(f"the page is {kind or 'of an unknown type'}, not text")
        result["truncated"] = result["truncated"] or len(text) > MAX_TEXT
        result["text"] = text[:MAX_TEXT]
        print(json.dumps(result))
        return
    fail(f"more than {MAX_REDIRECTS} redirects")


def search(query, count):
    here = os.path.dirname(os.path.abspath(__file__))
    os.environ.setdefault("SEARXNG_SETTINGS_PATH", os.path.join(here, "settings.yml"))
    import flask  # from SearXNG's environment
    import searx.search  # noqa: E402 - SearXNG reads its settings on import
    from searx.engines import categories
    from searx.search.models import EngineRef, SearchQuery

    searx.search.initialize(enable_metrics=False)
    # The general web engines SearXNG itself turns on by default (its settings keep slow or niche ones off).
    engines = [EngineRef(engine.name, "general") for engine in categories.get("general", []) if not getattr(engine, "disabled", False)]
    if not engines:
        fail("SearXNG has no general web search engines enabled")
    query_obj = SearchQuery(query, engines, lang="all", safesearch=0, pageno=1, timeout_limit=5.0)
    # SearXNG's search runs inside a web request; a stand-in request context (no server) provides it.
    app = flask.Flask("asscode-web")
    with app.test_request_context("/"):
        flask.g.start_time = 0
        container = searx.search.Search(query_obj).search()
    results = []
    for result in container.get_ordered_results():
        url = getattr(result, "url", None) or (result.get("url") if hasattr(result, "get") else None)
        if not url:
            continue
        title = getattr(result, "title", None) or (result.get("title") if hasattr(result, "get") else "") or ""
        content = getattr(result, "content", None) or (result.get("content") if hasattr(result, "get") else "") or ""
        engines_used = sorted(getattr(result, "engines", None) or (result.get("engines") if hasattr(result, "get") else []) or [])
        results.append({"title": str(title)[:300], "url": str(url)[:2000], "snippet": re.sub(r"\s+", " ", str(content))[:600], "engines": engines_used})
        if len(results) >= count:
            break
    failed = sorted({getattr(item, "engine", str(item)) for item in getattr(container, "unresponsive_engines", set())})
    print(json.dumps({"query": query, "results": results, "unresponsive_engines": failed}))


def main():
    if len(sys.argv) < 3:
        fail(__doc__.strip().splitlines()[-2].strip())
    command, value = sys.argv[1], sys.argv[2]
    if not value.strip() or len(value) > 2000 or "\0" in value:
        fail("give a non-empty value of at most 2000 characters")
    try:
        if command == "search":
            count = max(1, min(int(sys.argv[3]) if len(sys.argv) > 3 else 8, 20))
            search(value, count)
        elif command == "fetch":
            fetch(value)
        else:
            fail("unknown command")
    except SystemExit:
        raise
    except Exception as error:  # noqa: BLE001 - reported to the model as a plain failure
        fail(f"{type(error).__name__}: {error}"[:500])


if __name__ == "__main__":
    main()
