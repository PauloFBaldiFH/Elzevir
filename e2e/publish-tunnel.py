# SPDX-License-Identifier: GPL-3.0-or-later
"""Acceptance of publishing through the library's own tunnel, without Cloudflare.

A program written here stands for `cloudflared` and a server written here for Cloudflare's
edge. Everything runs in a network of its own, with no way out: the name of the library and
port 443 exist only inside it. Linux with user namespaces and `openssl` are needed:

    python3 -B e2e/publish-tunnel.py /path/to/elzevir
"""
import base64
import fcntl
import hashlib
import http.client
import http.server
import importlib.util
import json
import os
from pathlib import Path
import signal
import socket
import ssl
import struct
import subprocess
import sys
import tempfile
import threading

SPEC = importlib.util.spec_from_file_location(
    "publish_pebble", Path(__file__).with_name("publish-pebble.py"))
direct = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(direct)

NAME = direct.NAME
wait_for = direct.wait_for

# It takes the arguments, the metrics address and the messages of the real program.
CONNECTOR = r'''#!/usr/bin/python3 -IB
import base64, http.server, json, os, pathlib, stat, sys, threading, time
VERSION = "2026.12.0"
if sys.argv[1:] == ["--version"]:
    sys.exit(print(f"cloudflared version {VERSION} (built 2026-12-01)"))
words = sys.argv[1:]
value = lambda flag: words[words.index(flag) + 1]
assert words[0] == "tunnel" and words[-3:-1] == ["run", "--token-file"], words
assert "--no-autoupdate" in words
token = pathlib.Path(words[-1])
for private in (token, pathlib.Path(value("--config"))):
    assert not private.stat().st_mode & 0o077, private
assert set(os.environ) <= {"TUNNEL_EDGE_IP_VERSION", "TUNNEL_MANAGEMENT_DIAGNOSTICS", "TMPDIR",
                           "TEMP", "TMP", "LC_CTYPE"}, dict(os.environ)
code = json.loads(base64.b64decode(token.read_text()))
here = pathlib.Path(__file__).parent
state = {"ready": False}
class Metrics(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    def do_GET(self):
        self.send_response(200 if state["ready"] else 503)
        self.send_header("Content-Length", "0")
        self.end_headers()
    def log_message(self, *_):
        pass
host, port = value("--metrics").split(":")
server = http.server.HTTPServer((host, int(port)), Metrics)
threading.Thread(target=server.serve_forever, daemon=True).start()
with open(here / "runs", "a") as runs:
    runs.write(f"{os.getpid()}\n")
while True:
    good = code["s"] == "Z29vZA=="
    if good:
        state["ready"] = True
    else:
        print('ERR Register tunnel error error="Unauthorized: Invalid tunnel secret"',
              file=sys.stderr, flush=True)
    time.sleep(0.5)
'''


def code(secret):
    return base64.b64encode(json.dumps({"a": "account", "t": "tunnel", "s": secret}).encode()).decode()


GOOD, BAD = code("Z29vZA=="), code("YmFk")


class Edge(http.server.BaseHTTPRequestHandler):
    """Cloudflare's side: the certificate of the name and the route the library chose."""
    protocol_version = "HTTP/1.1"
    service = None
    visitor = "203.0.113.7"

    def do_GET(self):
        self.pass_on(b"")

    def do_POST(self):
        self.pass_on(self.rfile.read(int(self.headers.get("Content-Length", 0))))

    def pass_on(self, body):
        if self.service is None:
            return self.answer(404, [], b"no route")
        headers = {name: value for name, value in self.headers.items()
                   if name.lower() not in ("connection", "cf-connecting-ip")}
        headers |= {"Cf-Connecting-Ip": self.visitor, "X-Forwarded-Proto": self.scheme()}
        origin = http.client.HTTPConnection("localhost", self.service, timeout=10)
        try:
            origin.request(self.command, self.path, body, headers)
            answer = origin.getresponse()
            kept = [(name, value) for name, value in answer.getheaders()
                    if name.lower() not in ("connection", "transfer-encoding", "content-length")]
            self.answer(answer.status, kept, answer.read())
        except OSError:
            self.answer(502, [], b"bad gateway")
        finally:
            origin.close()

    def scheme(self):
        return "https" if self.server.server_address[1] == 443 else "http"

    def answer(self, status, headers, body):
        self.send_response(status)
        for name, value in headers:
            self.send_header(name, value)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(body)
        self.close_connection = True

    def log_message(self, *_):
        pass


def edge(folder):
    trust = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    trust.load_cert_chain(folder / "server.pem", folder / "server.key")
    for port in (443, 80):
        server = http.server.ThreadingHTTPServer(("127.0.0.1", port), Edge)
        if port == 443:
            server.socket = trust.wrap_socket(server.socket, server_side=True,
                                              do_handshake_on_connect=False)
        threading.Thread(target=server.serve_forever, daemon=True).start()


def install(library):
    """Leaves the program as `elzevir` does after it checks the official package."""
    tools = library.data / "tools"
    tools.mkdir(mode=0o700)
    program = tools / "cloudflared"
    program.write_text(CONNECTOR)
    program.chmod(0o755)
    (tools / ".cloudflared.lock").touch()
    (tools / ".cloudflared.json").write_text(json.dumps({
        "schema": 1, "tool": "cloudflared", "version": "2026.12.0",
        "sha256": hashlib.sha256(program.read_bytes()).hexdigest()}))


def visit(folder, path="/", method="GET", body=None, headers={}, host=NAME, plain=False):
    if plain:
        connection = http.client.HTTPConnection(NAME, timeout=10)
    else:
        trust = ssl.create_default_context(cafile=folder / "ca.pem")
        connection = http.client.HTTPSConnection(NAME, timeout=10, context=trust)
    connection.request(method, path, body, {"Host": host, **headers})
    answer = connection.getresponse()
    text = answer.read().decode("utf-8", "replace")
    connection.close()
    return answer, text


class Library(direct.Library):
    def tunnel(self, text, *words, refused=False):
        done = subprocess.run([self.elzevir, "publish", "start", "--tunnel", "--name", NAME,
                               "--config", self.config, *map(str, words)],
                              input=text, capture_output=True, text=True, env=self.environment)
        assert "eyJ" not in done.stdout + done.stderr
        if refused:
            assert done.returncode, done.stdout
            return done.stderr
        assert not done.returncode, done.stderr
        return json.loads(done.stdout)

    def connectors(self):
        """The programs of this library that are running now."""
        token = str(self.data / "tunnel/token").encode()
        found = []
        for process in Path("/proc").glob("[0-9]*"):
            try:
                words = (process / "cmdline").read_bytes().split(b"\0")
                alive = (process / "stat").read_text().rsplit(")", 1)[1].split()[0] != "Z"
            except OSError:
                continue
            if token in words and alive:
                assert not any(b"eyJ" in word for word in words), "the code is on the command"
                found.append(int(process.name))
        return found


def exercise(library, folder):
    port = direct.free_ports(1)[0]
    assert "not the code" in library.tunnel("cloudflared service install nothing", refused=True)
    # There is no way out of this network, so the official program cannot come.
    library.tunnel(GOOD, refused=True)
    assert library.publish("status")["state"] == "off", "a refusal published something"
    assert not (library.data / "tunnel/token").exists()
    install(library)
    library.tunnel("", refused=True)
    print("Nothing is published without the code and the program.")

    library.tunnel(f"sudo cloudflared service install {BAD}\n", "--port", port)
    library.state("waiting", problem="token_refused")
    library.tunnel(GOOD, "--port", port)
    library.state("waiting", problem="wrong_route")
    Edge.service = direct.free_ports(1)[0]
    library.publish("retry")
    library.state("waiting", problem="wrong_route")
    Edge.service = port
    library.publish("retry")
    view = library.state("published")
    assert (view["via"], view["port"], view["tunnel_program"]) == ("tunnel", port, "2026.12.0")
    assert view["certificate_until"] is None and not view["staff"]
    print("Wrong code, missing route and wrong port: each explained, and then published.")

    answer, page = visit(folder)
    assert answer.status == 200 and "<html" in page
    for path in ("/equipe", "/equipe/login"):
        assert visit(folder, path)[0].status == 404, path
    assert visit(folder, host="outra.example.org")[0].status == 421
    answer, _ = visit(folder, "/?q=a", plain=True)
    assert (answer.status, answer.getheader("Location")) == (308, f"https://{NAME}/?q=a")
    mine = [line for line in Path("/proc/net/tcp").read_text().splitlines()
            if line.split()[1].endswith(f":{port:04X}") and line.split()[3] == "0A"]
    assert len(mine) == 1 and mine[0].split()[1].startswith("0100007F"), mine
    print("The catalog answers; the staff area, other names and the local network do not.")

    library.tunnel("", "--port", port, "--staff")
    library.state("published", staff=True)
    answer, _ = visit(folder, "/equipe/login")
    cookies = answer.headers.get_all("Set-Cookie")
    assert answer.status == 200 and all("; Secure" in cookie for cookie in cookies), cookies
    print("The code goes on without being asked again; the staff area only when asked.")

    [first] = library.connectors()
    os.kill(first, signal.SIGKILL)
    wait_for(lambda: library.connectors() not in ([], [first]), "another connector")
    library.state("published")
    failed = subprocess.run([library.elzevir, "publish", "update-tunnel", "--config",
                             library.config], capture_output=True, text=True)
    assert failed.returncode, "there is no network for an update"
    library.state("published")
    assert len(library.connectors()) == 1
    print("The program comes back after it fails, and after an update that does not arrive.")

    library.server.kill()
    library.server.wait()
    [orphan] = library.connectors()
    library.start()
    library.state("published")
    assert len(library.connectors()) == 1 and orphan not in library.connectors()
    library.stop()
    assert not library.connectors(), "the program outlived the server"
    library.start()
    library.state("published")
    print("Restart: published again by itself, with one program, also after a forced end.")

    for name in ("publication.toml", "tunnel/token", "tunnel/config.yml"):
        assert not (library.data / name).stat().st_mode & 0o077, name
    logs = (folder / "server.log").read_text()
    assert "eyJ" not in logs and "Unauthorized" not in logs
    assert library.publish("stop")["state"] == "off"
    wait_for(lambda: not library.connectors() and not direct.listening(port), "end of the tunnel")
    assert not (library.data / "tunnel/token").exists() and direct.listening(library.port)
    assert visit(folder)[0].status == 502
    print("Stop: the program ends, the code is erased and the desk goes on.")


def loopback_up():
    """A new network starts with everything down, this computer's own address included."""
    request, up = 0x8914, 0x1 | 0x40  # SIOCSIFFLAGS; IFF_UP and IFF_RUNNING
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as control:
        fcntl.ioctl(control, request, struct.pack("16sh", b"lo", up).ljust(40, b"\0"))


def inside(elzevir, exercise=exercise):
    loopback_up()
    with tempfile.TemporaryDirectory(prefix="elzevir-tunnel-") as temporary:
        folder = Path(temporary)
        (folder / "hosts").write_text(f"127.0.0.1 localhost {NAME}\n")
        subprocess.run(["mount", "--bind", folder / "hosts", "/etc/hosts"], check=True)
        direct.certificate(folder, NAME)
        # The authority of this test is the only one the library trusts here.
        os.environ["SSL_CERT_FILE"] = str(folder / "ca.pem")
        os.environ.pop("SSL_CERT_DIR", None)
        for name in ("HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"):
            os.environ.pop(name, None)
        edge(folder)
        library = Library(elzevir, folder)
        library.start()
        try:
            exercise(library, folder)
            library.stop()
        except BaseException:
            print((folder / "server.log").read_text()[-3000:], file=sys.stderr)
            raise
        finally:
            if library.server.poll() is None:
                library.server.kill()
            for process in library.connectors():
                os.kill(process, signal.SIGKILL)


def isolate(script, *words):
    """Runs the script again in a network and with names of its own."""
    os.execvp("unshare", ["unshare", "--user", "--map-root-user", "--mount", "--net", "--",
                          sys.executable, "-B", script, "--inside", *map(str, words)])


if __name__ == "__main__":
    if sys.argv[1] == "--inside":
        inside(Path(sys.argv[2]))
    else:
        isolate(__file__, Path(sys.argv[1]).resolve())
