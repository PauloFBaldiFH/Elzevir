# SPDX-License-Identifier: GPL-3.0-or-later
"""Unix acceptance test. Run as a regular user: python3 e2e/webdav-upload-restart.py /path/to/elzevir."""
import base64
import hashlib
import json
import os
from pathlib import Path
import pty
import select
import signal
import sqlite3
import socket
import ssl
import subprocess
import sys
import tempfile
import threading
import time
from urllib.request import urlopen
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer


LABEL = "/elzevir-copy-v1."


class Destination(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def authenticated(self):
        expected = base64.b64encode(f"library:{self.server.password}".encode()).decode()
        if self.headers.get("Authorization") == f"Basic {expected}":
            return True
        self.send_response(401)
        self.send_header("WWW-Authenticate", 'Basic realm="backup"')
        self.send_header("Content-Length", "0")
        self.send_header("Connection", "close")
        self.end_headers()
        return False

    def do_PUT(self):
        if not self.authenticated():
            return
        content = self.rfile.read(int(self.headers["Content-Length"]))
        if self.path.startswith(LABEL):
            # What tells another computer which backup this is. It is not part of the data.
            assert self.path not in self.server.labels, "a label was sent twice"
            assert self.headers.get("If-None-Match") == "*"
            self.server.labels[self.path] = content
            self.send_response(201)
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
        if self.server.race:
            self.racing_put(content)
            return
        # Count attempts even if the client later reconciles a failed PUT.
        self.server.puts.append(self.path)
        if self.headers.get("If-None-Match") != "*":
            self.send_error(428)
            return
        assert content == self.server.expected[self.path]
        # Exclusive creation catches a retry that replaces even identical bytes.
        with self.server.objects[self.path].open("xb") as output:
            output.write(content)
        if self.path == self.server.hold:
            self.server.stored.set()
            # Hold the response until the client has been killed.
            self.server.release.wait(15)
            self.close_connection = True
            return
        if self.path == self.server.marker:
            # The marker was committed but the peer lost its acknowledgement.
            # The client must read it back without another PUT.
            self.close_connection = True
            return
        self.send_response(201)
        self.send_header("Content-Length", "0")
        self.end_headers()

    def racing_put(self, content):
        # Synchronize after discovery, before committing either write.
        server = self.server
        server.race.wait(timeout=15)
        with server.lock:
            obj = server.objects[self.path]
            if obj.exists() and self.headers.get("If-None-Match") == "*":
                status = 412
            else:
                status = 204 if obj.exists() else 201
                obj.write_bytes(content)
            server.puts.append(status)
        self.send_response(status)
        self.send_header("Content-Length", "0")
        self.end_headers()

    def do_PROPFIND(self):
        self.rfile.read(int(self.headers.get("Content-Length", 0)))
        if not self.authenticated():
            return
        if self.server.deny_method == self.command:
            self.send_error(403)
            return
        if self.path == "/":
            # The folder itself, which `storage configure` asks for before it saves.
            self.multistatus("<resourcetype><collection/></resourcetype>")
            return
        obj, label = self.server.objects.get(self.path), self.server.labels.get(self.path)
        if not label and (not obj or not obj.exists()):
            self.send_error(404)
            return
        length = len(label) if label else obj.stat().st_size
        self.multistatus(f"<resourcetype/><getcontentlength>{length}</getcontentlength>")

    def multistatus(self, properties):
        body = (f'<multistatus xmlns="DAV:"><response><href>{self.path}</href>'
                f'<propstat><prop><getlastmodified>Sun, 01 May 2022 06:39:47 GMT</getlastmodified>{properties}</prop>'
                '<status>HTTP/1.1 200 OK</status></propstat></response></multistatus>')
        self.send_response(207)
        self.send_header("Content-Length", str(len(body.encode())))
        self.send_header("Content-Type", "application/xml")
        self.end_headers()
        self.wfile.write(body.encode())

    def do_GET(self):
        if not self.authenticated():
            return
        if label := self.server.labels.get(self.path):
            self.send_response(200)
            self.send_header("Content-Length", str(len(label)))
            self.end_headers()
            self.wfile.write(label)
            return
        if self.server.deny_method == self.command:
            self.send_error(403)
            return
        obj = self.server.objects.get(self.path)
        if not obj or not obj.exists():
            self.send_error(404)
            return
        content = obj.read_bytes()
        self.server.reads.append(self.path)
        if self.server.move_destination is not None and self.path == self.server.hold:
            # Lose the selected directory after staging but before publication.
            folder, moved = self.server.move_destination
            self.server.move_destination = None
            folder.rename(moved)
            folder.mkdir()
            (folder / "existing").write_bytes(b"unrelated")
        self.send_response(200)
        self.send_header("Content-Length", str(len(content)))
        self.end_headers()
        if self.server.interrupt_download and self.path == self.server.hold:
            self.wfile.write(content[:len(content) // 2])
            self.close_connection = True
            return
        self.wfile.write(content)


def configure(binary, data, url, env):
    pid, fd = pty.fork()
    if not pid:
        os.execve(binary, [binary, "storage", "--data-dir", str(data), "configure",
                           "--endpoint", url, "--username", "library"], env)
    try:
        assert select.select([fd], [], [], 10)[0]
        asked = os.read(fd, 1024).lower()
        assert b"password" in asked, asked
        os.write(fd, b"fixture-password\n")
        # Keep the controlling terminal open until the password has been read.
        for _ in range(100):
            child, status = os.waitpid(pid, os.WNOHANG)
            if child:
                break
            time.sleep(0.05)
        else:
            raise TimeoutError("storage configuration")
    except BaseException:
        os.kill(pid, signal.SIGKILL)
        os.waitpid(pid, 0)
        raise
    finally:
        os.close(fd)
    assert status == 0


def request(info, command):
    with socket.socket(socket.AF_UNIX) as ipc:
        ipc.settimeout(5)
        ipc.connect(info["admin"]["path"])
        ipc.sendall(json.dumps(dict(schema=1, instance=info["instance"], id=1,
                                    command=command)).encode() + b"\n")
        return json.loads(ipc.makefile("rb").readline())["result"]


def start_job(info, command):
    return request(info, command)["job"]["id"]


def wait_job(info, job, expected):
    for _ in range(300):
        jobs = request(info, {"type": "operations"})["view"]["jobs"]
        entry = next(j for j in jobs if j["id"] == job)
        state = entry["state"]
        if state == expected:
            return entry
        assert state in ("queued", "running"), state
        time.sleep(0.05)
    raise TimeoutError(job)


def ready(app, data, previous=None):
    for _ in range(200):
        assert app.poll() is None
        try:
            info = json.loads((data / "elzevir-runtime.json").read_bytes())
            if info["instance"] != previous:
                request(info, {"type": "operations"})
                return info
        except (OSError, ValueError):
            pass
        time.sleep(0.05)
    raise TimeoutError("service startup")


def expect_objects(root, server, original, multipart):
    key = "/" + hashlib.sha256(original).hexdigest()
    if multipart:
        part = 8 * 1024 * 1024
        assert 2 * part < len(original) < 3 * part
        server.expected = {f"{key}.v1.{i}": original[i * part:(i + 1) * part] for i in range(3)}
        server.marker = key + ".parts-v1"
        server.expected[server.marker] = str(len(original)).encode()
        server.hold = key + ".v1.1"
    else:
        server.marker = None
        server.expected = {key: original}
        server.hold = key
    # Never turn request paths into filesystem paths.
    server.objects = {name: root / f"object-{i}" for i, name in enumerate(server.expected)}
    return server.objects[server.hold], server.expected[server.hold]


def concurrent_writers(binary, data, root, server, env):
    source = root / "concurrent"
    source.write_bytes(b"same archive")
    name = "/" + hashlib.sha256(source.read_bytes()).hexdigest()
    obj = root / "winner"
    server.objects = {name: obj}
    server.race = threading.Barrier(2)
    command = [binary, "storage", "--data-dir", data, "put", source]
    with subprocess.Popen(command, env=env) as first, subprocess.Popen(command, env=env) as second:
        try:
            assert first.wait(timeout=30) == 0
            assert second.wait(timeout=30) == 0
        finally:
            for client in (first, second):
                if client.poll() is None:
                    client.kill()
    assert server.puts == [201, 412], server.puts
    assert server.reads == [name, name]
    assert obj.read_bytes() == source.read_bytes()
    server.race = None
    server.puts.clear()
    server.reads.clear()


def conflicting_writer(info, send, server, held, receipt):
    # Publish unrelated bytes after PROPFIND, while the worker is sending PUT.
    foreign = b"another writer's file"
    server.race = threading.Barrier(2, action=lambda: held.write_bytes(foreign))
    job = start_job(info, send)
    server.race.wait(timeout=15)
    failure = wait_job(info, job, "failed")
    assert server.puts == [412], server.puts
    assert server.reads == [server.hold]
    assert failure["storage_failure"] == "integrity"
    assert held.read_bytes() == foreign and not receipt.exists()
    server.race = None
    server.puts.clear()
    server.reads.clear()
    held.unlink()


def exercise(binary, root, server, env, multipart):
    data = root / "data"
    config = str(root / "server.toml")
    url = f"https://127.0.0.1:{server.server_port}"
    subprocess.run([binary, "init", "--name", "Fixture", "--config", config, "--data-dir",
                    data, "--password-stdin"], input=b"Example-Passphrase-12345!\n", check=True)
    fixture = (Path(__file__).resolve().parents[1] / "crates" / "elzevir-marc" / "tests" /
               "data" / "koha-opac-bib1.mrc")
    subprocess.run([binary, "import", "--data-dir", data, "--create-codes", fixture],
                   check=True, env=env)
    if multipart:
        # Pad only this offline fixture with incompressible bytes. The service
        # still creates, validates and restores a real Zstandard archive.
        db = sqlite3.connect(data / "elzevir.db")
        try:
            with db:
                db.execute("CREATE TABLE disposable_padding(content BLOB)")
                db.execute("INSERT INTO disposable_padding VALUES (randomblob(?))", (18 * 1024 * 1024,))
        finally:
            db.close()
    configure(binary, data, url, env)
    if not multipart:
        concurrent_writers(binary, data, root, server, env)
    previous = None
    for attempt in range(2):
        app = subprocess.Popen([binary, "serve", "--config", config, "--listen", "127.0.0.1:0"], env=env)
        try:
            info = ready(app, data, previous)
            if attempt == 0:
                previous = info["instance"]
                backup = start_job(info, {"type": "backup_now"})
                wait_job(info, backup, "completed")
                binding = hashlib.sha256((url + "\nlibrary").encode()).hexdigest()
                send = {"type": "configure_cloud", "action": {"action": "store_object",
                        "id": backup, "binding": binding}}
                receipt = data / f"webdav-copy-{backup}.json"
                original = (data / "backups" / f"elzevir-{backup}.elzevir.zst").read_bytes()
                held, contents = expect_objects(root, server, original, multipart)
                if not multipart:
                    conflicting_writer(info, send, server, held, receipt)
                start_job(info, send)
                assert server.stored.wait(15)
                app.kill()
                app.wait(timeout=10)
                server.release.set()
                assert server.puts == list(server.expected)[:2 if multipart else 1]
                assert held.read_bytes() == contents
                assert not receipt.exists()
            else:
                assert not receipt.exists()
                corrupt = bytes([contents[0] ^ 1]) + contents[1:]
                held.write_bytes(corrupt)
                reads = len(server.reads)
                failure = wait_job(info, start_job(info, send), "failed")
                assert failure["storage_failure"] == "integrity"
                assert server.hold in server.reads[reads:] and not receipt.exists()
                if multipart:
                    assert not server.objects[server.marker].exists()
                held.write_bytes(contents)
                reads = len(server.reads)
                wait_job(info, start_job(info, send), "completed")
                assert set(server.reads[reads:]) == set(server.expected)
                assert server.puts == list(server.expected)
                kept, digest = json.loads(receipt.read_bytes()), hashlib.sha256(original).hexdigest()
                assert kept.pop("made").startswith("20")
                assert kept == {"format": "zstandard", "binding": binding, "sha256": digest,
                                "labelled": True}
                [label] = server.labels
                assert f".{backup}.zst.{digest}." in label
                recover = {"type": "configure_cloud", "action": {"action": "recover_object",
                           "id": backup, "binding": binding, "folder": str(data / "backups")}}
                failure = wait_job(info, start_job(info, recover), "failed")
                assert failure["storage_failure"] == "occupied"
                assert (data / "backups" / f"elzevir-{backup}.elzevir.zst").read_bytes() == original
                destination = root / "Recuperação WebDAV"
                recover["action"]["folder"] = str(destination)
                failure = wait_job(info, start_job(info, recover), "failed")
                assert failure.get("storage_failure") == "destination_unavailable", failure
                assert not destination.exists()
                destination.mkdir()
                destination.chmod(0o500)
                try:
                    failure = wait_job(info, start_job(info, recover), "failed")
                    assert failure.get("storage_failure") == "destination_unwritable", failure
                    assert not list(destination.iterdir())
                finally:
                    destination.chmod(0o700)
                stored_receipt = receipt.read_bytes()
                server.password = "rotated-fixture-password"
                for command in (send, recover):
                    failure = wait_job(info, start_job(info, command), "failed")
                    assert failure.get("storage_failure") == "remote_denied", failure
                    assert not list(destination.iterdir()) and receipt.read_bytes() == stored_receipt
                server.password = "fixture-password"
                for method, command in (("PROPFIND", send), ("GET", recover)):
                    server.deny_method = method
                    failure = wait_job(info, start_job(info, command), "failed")
                    assert failure.get("storage_failure") == "remote_denied", (method, failure)
                    assert not list(destination.iterdir()) and receipt.read_bytes() == stored_receipt
                server.deny_method = None
                if multipart:
                    marker = server.objects[server.marker]
                    marker.unlink()
                    failure = wait_job(info, start_job(info, recover), "failed")
                    assert failure.get("storage_failure") == "remote_missing", failure
                    assert not list(destination.iterdir()) and receipt.read_bytes() == stored_receipt
                    marker.write_bytes(server.expected[server.marker])
                held.write_bytes(corrupt)
                failure = wait_job(info, start_job(info, recover), "failed")
                assert failure.get("storage_failure") == "integrity", failure
                assert not list(destination.iterdir()) and receipt.read_bytes() == stored_receipt
                held.unlink()
                failure = wait_job(info, start_job(info, recover), "failed")
                assert failure.get("storage_failure") == "remote_missing", failure
                assert not list(destination.iterdir()) and receipt.read_bytes() == stored_receipt
                held.write_bytes(contents)

                server.interrupt_download = True
                failure = wait_job(info, start_job(info, recover), "failed")
                assert failure["storage_failure"] == "read_interrupted"
                assert not list(destination.iterdir())

                server.interrupt_download = False
                if sys.platform == "linux":
                    moved = root / "detached"
                    reads = len(server.reads)
                    server.move_destination = (destination, moved)
                    failure = wait_job(info, start_job(info, recover), "failed")
                    assert failure.get("storage_failure") == "destination_unavailable", failure
                    # The server moves the folder while serving the second part.
                    # The worker must stop before asking for the third.
                    assert server.reads[reads:][-1] == server.hold, server.reads[reads:]
                    assert not list(moved.glob("*.elzevir.zst"))
                    assert list(destination.iterdir()) == [destination / "existing"]
                    assert (destination / "existing").read_bytes() == b"unrelated"
                    assert receipt.read_bytes() == stored_receipt
                    destination.rename(root / "replacement")
                    destination.mkdir()
                wait_job(info, start_job(info, recover), "completed")
                recovered = destination / f"elzevir-{backup}.elzevir.zst"
                assert list(destination.iterdir()) == [recovered]
                assert recovered.read_bytes() == original and server.puts == list(server.expected)
                verify_recovered(binary, data, recovered, backup, env)
                restore_disposable_institution(binary, root, recovered, env)
        finally:
            if app.poll() is None:
                app.terminate()
                app.wait(timeout=10)


def verify_recovered(binary, data, archive, backup, env):
    assert not (data / "backup.key").exists()
    verify = [binary, "backup", "verify", "--input", archive]
    verified = subprocess.run(verify, capture_output=True, check=True, env=env)
    assert json.loads(verified.stdout)["id"] == backup

    fixture = Path(__file__).resolve().parents[1] / "crates/elzevir/tests/data/gzip-v1"
    key = archive.parent / "legacy.key"
    key.write_bytes(b"not a recovery key")
    key.chmod(0o600)
    legacy = [binary, "backup", "verify", "--input", fixture / "library.age", "--recovery-key", key]
    invalid = subprocess.run(legacy, capture_output=True, env=env)
    assert invalid.returncode != 0 and b"invalid backup key" in invalid.stderr
    key.write_bytes((fixture / "fixture.key").read_bytes())
    key.chmod(0o644)
    exposed = subprocess.run(legacy, capture_output=True, env=env)
    assert exposed.returncode != 0 and b"must be private" in exposed.stderr
    key.chmod(0o600)
    subprocess.run(legacy, capture_output=True, check=True, env=env)


def logins(database):
    with sqlite3.connect(database.as_uri() + "?mode=ro", uri=True) as db:
        assert db.execute("PRAGMA integrity_check").fetchall() == [("ok",)]
        return db.execute("SELECT login FROM staff_accounts ORDER BY login").fetchall()


def restore_disposable_institution(binary, root, archive, env):
    target = root / "Biblioteca de teste"
    config = root / "restored.toml"
    subprocess.run([binary, "init", "--data-dir", target, "--config", config, "--name",
                    "Restore target", "--login", "before-restore", "--password-stdin"],
                   input=b"Disposable-Passphrase-12345!\n", check=True, env=env)
    # Model a reinstall with an independently named offline archive without a recovery key.
    offline_archive = archive.with_name("Acervo recuperado.elzevir.zst")
    archive.rename(offline_archive)
    assert not list(target.glob("webdav-copy-*.json"))
    restore = [binary, "backup", "restore", "--input", offline_archive, "--data-dir", target, "--config", config]
    database = target / "elzevir.db"
    original_config = config.read_bytes()
    refused = subprocess.run(restore, capture_output=True, env=env)
    assert refused.returncode != 0 and b"--confirm-restore" in refused.stderr
    assert config.read_bytes() == original_config and logins(database) == [("before-restore",)]

    serve = [binary, "serve", "--config", config, "--listen", "127.0.0.1:0"]
    confirmed = [*restore, "--confirm-restore"]
    app = subprocess.Popen(serve, env=env)
    try:
        before = ready(app, target)
        busy = subprocess.run(confirmed, capture_output=True, env=env)
        assert busy.returncode != 0 and b"stop the institution" in busy.stderr
        assert config.read_bytes() == original_config and logins(database) == [("before-restore",)]
    finally:
        app.terminate()
        app.wait(timeout=10)

    completed = subprocess.run(confirmed, capture_output=True, check=True, env=env)
    assert json.loads(completed.stdout)["state"] == "completed"
    assert logins(database) == [("admin",)]
    safety, = root.glob(".elzevir-restore-*/database.sqlite")
    assert logins(safety) == [("before-restore",)]
    app = subprocess.Popen(serve, env=env)
    try:
        after = ready(app, target, before["instance"])
        with urlopen(f"http://{after['listen']}/search?q=Perfil", timeout=5) as catalog:
            assert catalog.status == 200 and catalog.headers.get_content_type() == "text/html"
            assert b"Perfil - " in catalog.read(), "restored MARC title missing from search"
    finally:
        app.terminate()
        app.wait(timeout=10)


def main(binary, multipart):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        cert, key = root / "cert.pem", root / "key.pem"
        subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes",
                        "-subj", "/CN=localhost", "-addext", "subjectAltName=IP:127.0.0.1",
                        "-addext", "basicConstraints=critical,CA:FALSE",
                        "-keyout", key, "-out", cert, "-days", "1"], check=True,
                       stderr=subprocess.DEVNULL)
        tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        tls.load_cert_chain(cert, key)
        with ThreadingHTTPServer(("127.0.0.1", 0), Destination) as server:
            server.socket = tls.wrap_socket(server.socket, server_side=True)
            server.stored, server.release = threading.Event(), threading.Event()
            server.password = "fixture-password"
            server.deny_method = None
            server.interrupt_download = False
            server.move_destination = None
            server.race = None
            server.lock = threading.Lock()
            server.puts, server.labels = [], {}
            server.reads = []
            threading.Thread(target=server.serve_forever, daemon=True).start()
            try:
                exercise(binary, root, server, dict(os.environ, SSL_CERT_FILE=str(cert),
                                                    NO_PROXY="127.0.0.1", no_proxy="127.0.0.1"), multipart)
            finally:
                server.release.set()
                server.shutdown()
    print("Verified WebDAV recovery, confirmed offline restore, safety database and catalog search after restart.",
          "Multipart" if multipart else "Single object")


if __name__ == "__main__":
    for multipart in (False, True):
        main(str(Path(sys.argv[1]).resolve()), multipart)
