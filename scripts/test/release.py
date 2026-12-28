#!/usr/bin/env python3
"""Stands in for GitHub: whatever version is asked for, its notes are the newest ones of CHANGELOG.md.

    python3 scripts/test/release.py PORT

Lamhix asks it with LAMHIX_UPDATE_API=http://127.0.0.1:PORT. It has no files to download, so
nothing is ever installed from it.
"""
import http.server
import json
import pathlib
import re
import sys

root = pathlib.Path(__file__).resolve().parents[2]
sections = re.split(r"^## ", (root / "CHANGELOG.md").read_text(encoding="utf-8"), flags=re.M)[1:]
newest = next(notes for _, _, notes in (s.partition("\n") for s in sections) if notes.strip())


class Releases(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        found = re.search(r"/releases/tags/(v[0-9.]+)$", self.path)
        body = b""
        if found:
            release = {"tag_name": found[1], "html_url": "", "body": "## What's new\n" + newest, "assets": []}
            body = json.dumps(release).encode()
        self.send_response(200 if found else 404)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass


http.server.ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1])), Releases).serve_forever()
