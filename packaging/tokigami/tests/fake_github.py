#!/usr/bin/env python3
"""A local stand-in for GitHub's release pages, so install.sh can be tested offline.

    fake_github.py RELEASES_DIR PORT_FILE TAG [TAG...]

Listens on a free port of 127.0.0.1, writes its number to PORT_FILE once it is ready, and
answers, for any OWNER/REPO:

    /OWNER/REPO/releases/latest                  302 to /OWNER/REPO/releases/tag/<last TAG>
    /OWNER/REPO/releases/tag/<TAG>               200
    /OWNER/REPO/releases/download/<TAG>/<file>   RELEASES_DIR/<TAG>/<file>, or 404

Only the TAGs named are published; anything else is a 404.
"""

import http.server
import os
import sys

RELEASES, PORT_FILE, TAGS = sys.argv[1], sys.argv[2], sys.argv[3:]


class Releases(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        parts = self.path.split("?")[0].strip("/").split("/")
        if len(parts) >= 4 and parts[2] == "releases":
            owner_repo = f"/{parts[0]}/{parts[1]}"
            if parts[3] == "latest" and len(parts) == 4 and TAGS:
                self.send_response(302)
                self.send_header("Location", f"{owner_repo}/releases/tag/{TAGS[-1]}")
                self.end_headers()
                return
            if parts[3] == "tag" and len(parts) == 5 and parts[4] in TAGS:
                self.send_response(200)
                self.end_headers()
                self.wfile.write(b"release page")
                return
            if parts[3] == "download" and len(parts) == 6 and parts[4] in TAGS:
                path = os.path.join(RELEASES, parts[4], os.path.basename(parts[5]))
                if os.path.isfile(path):
                    with open(path, "rb") as f:
                        data = f.read()
                    self.send_response(200)
                    self.send_header("Content-Length", str(len(data)))
                    self.end_headers()
                    self.wfile.write(data)
                    return
        self.send_response(404)
        self.end_headers()

    def log_message(self, *args):
        pass


server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Releases)
with open(PORT_FILE + ".tmp", "w") as f:
    f.write(str(server.server_address[1]))
os.replace(PORT_FILE + ".tmp", PORT_FILE)
server.serve_forever()
