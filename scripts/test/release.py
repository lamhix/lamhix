#!/usr/bin/env python3
import http.server
import json
import pathlib
import re
import sys

root = pathlib.Path(__file__).resolve().parents[2]
sections = re.split(r"^## ", (root / "CHANGELOG.md").read_text(encoding="utf-8"), flags=re.M)[1:]
newest = next(notes for _, _, notes in (s.partition("\n") for s in sections) if notes.strip())


NEWER = "99.0.0"


class Releases(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        found = re.search(r"/releases/(?:tags/(v[0-9.]+)|latest)$", self.path)
        body = b""
        if found:
            release = {"tag_name": found[1] or f"v{NEWER}", "html_url": "", "body": "## What's new\n" + newest, "assets": []}
            body = json.dumps(release).encode()
        self.send_response(200 if found else 404)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass


http.server.ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1])), Releases).serve_forever()
