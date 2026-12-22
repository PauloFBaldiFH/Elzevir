# SPDX-License-Identifier: GPL-3.0-or-later
"""Acceptance of S3 backups against a real, disposable S3 server on this computer.

Garage checks the signature of every request, which the unit tests' service does not.
Its binary is not in the repository: https://garagehq.deuxfleurs.fr/download/

    python3 e2e/s3-garage.py /path/to/elzevir /path/to/garage [folder for screens]

The folder, outside the repository, receives pictures of the panel's screens. Without it
only the command line runs.
"""
import json
import os
from pathlib import Path
import pty
import re
import select
import socket
import ssl
import subprocess
import sys
import tempfile
import threading
import time

BUCKET = "library-backups"


def free_port():
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        return probe.getsockname()[1]


def wait_for(check, label, seconds=20):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        if check():
            return
        time.sleep(0.1)
    raise TimeoutError(label)


def relay(source, target):
    try:
        while data := source.recv(65536):
            target.sendall(data)
    except OSError:
        pass
    finally:
        for end in (source, target):
            try:
                end.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass


def tls_front(cert, key, port):
    """HTTPS in front of Garage, which only speaks HTTP. Bytes pass unchanged."""
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(cert, key)
    listener = socket.create_server(("127.0.0.1", 0))

    def accept():
        while True:
            try:
                raw, _ = listener.accept()
            except OSError:
                return
            try:
                client = context.wrap_socket(raw, server_side=True)
                server = socket.create_connection(("127.0.0.1", port))
            except OSError:
                raw.close()
                continue
            for pair in ((client, server), (server, client)):
                threading.Thread(target=relay, args=pair, daemon=True).start()

    threading.Thread(target=accept, daemon=True).start()
    return listener


class Garage:
    def __init__(self, binary, root):
        self.port, rpc = free_port(), free_port()
        self.config = root / "garage.toml"
        self.config.write_text(f'''metadata_dir = "{root}/meta"
data_dir = "{root}/data"
db_engine = "sqlite"
replication_factor = 1
rpc_bind_addr = "127.0.0.1:{rpc}"
rpc_public_addr = "127.0.0.1:{rpc}"
rpc_secret = "{os.urandom(32).hex()}"
[s3_api]
s3_region = "garage"
api_bind_addr = "127.0.0.1:{self.port}"
''')
        self.binary = binary
        self.server = subprocess.Popen([binary, "-c", self.config, "server"],
                                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        wait_for(lambda: self.run("status", check=False).returncode == 0, "Garage started")
        node = self.run("node", "id", "-q").stdout.split("@")[0]
        self.run("layout", "assign", "-z", "local", "-c", "1G", node)
        self.run("layout", "apply", "--version", "1")
        self.run("bucket", "create", BUCKET)
        text = self.run("key", "create", "library").stdout
        self.key = re.search(r"Key ID: (\S+)", text)[1]
        self.secret = re.search(r"Secret key: (\S+)", text)[1]
        self.run("bucket", "allow", "--read", "--write", BUCKET, "--key", "library")

    def run(self, *args, check=True):
        return subprocess.run([self.binary, "-c", self.config, *args], check=check, text=True,
                              capture_output=True, timeout=20)

    def objects(self):
        info = self.run("bucket", "info", BUCKET).stdout
        return int(re.search(r"Objects: (\d+)", info)[1])


def configure(binary, data, url, key, secret, bucket, env):
    pid, fd = pty.fork()
    if not pid:
        os.execve(binary, [binary, "storage", "--data-dir", str(data), "configure", "--endpoint",
                           url, "--username", key, "--bucket", bucket, "--region", "garage"], env)
    try:
        assert select.select([fd], [], [], 10)[0]
        assert b"secret" in os.read(fd, 1024).lower()
        os.write(fd, secret.encode() + b"\n")
        wait_for(lambda: (data / "object-storage.json").exists(), "bucket authorized")
    finally:
        os.waitpid(pid, 0)
        os.close(fd)


def command_line(binary, root, url, garage, env):
    data = root / "library"
    storage = [binary, "storage", "--data-dir", data]
    subprocess.run([binary, "init", "--data-dir", data, "--name", "Biblioteca Horizonte",
                    "--password-stdin"], input=b"fictional-password\n", env=env, check=True,
                   stdout=subprocess.DEVNULL, cwd=root)

    def call(*args, check=True):
        return subprocess.run([*storage, *args], env=env, check=check, text=True,
                              capture_output=True, timeout=60)

    configure(binary, data, url, garage.key, garage.secret, f"{BUCKET}/elzevir", env)
    small, large = root / "small", root / "large"
    small.write_bytes(os.urandom(100_000))
    large.write_bytes(os.urandom(20 * 1024 * 1024))
    for source, expected in ((small, 1), (large, 5)):
        for _ in range(2):  # The second time finds every object there.
            sent = call("put", source).stdout
            assert "Remote copy verified." in sent
            assert garage.objects() == expected, garage.objects()
        digest = re.search(r"SHA-256: (\w+)", sent)[1]
        output = root / f"{source.name}-recovered"
        call("get", digest, output)
        assert output.read_bytes() == source.read_bytes()

    refused = data / "refused"
    refused.mkdir()
    settings = json.loads((data / "object-storage.json").read_bytes())
    secret = next((data / "webdav-credentials").iterdir())
    secret.write_bytes(b"0" * 64)
    answer = call("put", small, check=False)
    assert answer.returncode and "permissions" in answer.stderr, answer.stderr
    assert garage.secret not in json.dumps(settings)
    print("Command line OK: one object, three parts, repeated send, recovery, wrong key.")


def panel(binary, root, url, garage, env, output):
    sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools" / "panel"))
    from capture_dashboard import Terminal, capture

    env = dict(env, XDG_DATA_HOME=str(root), XDG_CONFIG_HOME=str(root / "config"), HOME=str(root),
               TERM="xterm-256color", LC_ALL="C.UTF-8")
    for key in ("DISPLAY", "WAYLAND_DISPLAY", "NO_COLOR", "ELZEVIR_CONFIG", "ELZEVIR_DATA_DIR"):
        env.pop(key, None)
    data = root / "elzevir"
    config = data / "server.toml"
    subprocess.run([binary, "init", "--name", "Biblioteca Horizonte", "--password-stdin"],
                   input=b"fictional-password\n", env=env, check=True, stdout=subprocess.DEVNULL)
    server = subprocess.Popen([binary, "serve", "--config", config, "--listen", "127.0.0.1:0"],
                              env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    term = None

    def fill(bucket):
        term.click("Cópia remota", last=True)
        term.wait_for("Pasta WebDAV")
        term.click("Bucket S3")
        term.wait_for("ID da chave de acesso")
        for value in (url, bucket, garage.key, garage.secret, "garage"):
            term.send(b"\x1b[200~" + value.encode() + b"\x1b[201~")
            term.send(b"\t")
        term.wait_for("garage")
        assert not term.contains(garage.secret), term.screen.display

    try:
        wait_for(lambda: (data / "elzevir-runtime.json").exists(), "server started")
        before = garage.objects()
        term = Terminal(binary, ["panel", "--config", config, "--lang", "pt-BR"], env)
        term.size(80, 24)
        term.wait_for("No ar")
        term.send(b"4")
        term.wait_for("Agendamentos")
        term.click("Agendamentos", last=True)
        term.wait_for("Cópia remota")
        fill("missing-bucket")
        capture(term, output, "conectar-s3-80x24")
        term.click("Confirmar", last=True)
        term.wait_for("Bucket ou pasta não encontrada")
        assert not (data / "object-storage.json").exists()
        capture(term, output, "bucket-errado-80x24")
        fill(f"{BUCKET}/painel")
        term.click("Confirmar", last=True)
        term.wait_for("Pasta acessível")
        capture(term, output, "bucket-aceito-80x24")
        assert garage.objects() == before

        subprocess.run([binary, "backup", "now", "--config", config], env=env, check=True,
                       stdout=subprocess.DEVNULL)
        wait_for(lambda: list((data / "backups").glob("*.elzevir.zst")), "local backup")
        archive, = (data / "backups").glob("*.elzevir.zst")
        term.size(120, 36)
        term.click("Voltar à central")
        term.wait_for("Backup verificado")
        term.click("Backup verificado", last=True)
        term.wait_for("Cópia remota · Sem recibo")
        term.click("Ver detalhes", last=True)
        term.wait_for("Copiar para pasta remota")
        term.click("Copiar para pasta remota", last=True)
        term.wait_for("Sem criptografia")
        capture(term, output, "revisar-envio-120x36")
        term.click("Confirmar", last=True)
        term.wait_for("Cópia remota · Verificado")
        capture(term, output, "envio-verificado-120x36")
        # The backup, and the label that tells another computer what it is.
        assert garage.objects() == before + 2
        assert list(data.glob("webdav-copy-*.json"))
        other = root / "other"
        subprocess.run([binary, "init", "--data-dir", other, "--name", "Computador novo",
                        "--password-stdin"], input=b"fictional-password\n", env=env, check=True,
                       stdout=subprocess.DEVNULL, cwd=root)
        configure(binary, other, url, garage.key, garage.secret, f"{BUCKET}/painel", env)
        storage = [binary, "storage", "--data-dir", other]
        found = subprocess.run([*storage, "find"], env=env, check=True, text=True,
                               capture_output=True, timeout=30).stdout.split()
        assert len(found) == 4 and found[3] in archive.name, found
        recovered = root / "recovered"
        subprocess.run([*storage, "recover", found[3], recovered], env=env, check=True, timeout=30)
        assert recovered.read_bytes() == archive.read_bytes()
    finally:
        if term:
            term.close()
        subprocess.run([binary, "stop", "--data-dir", data], env=env, check=True, timeout=20)
        server.wait(timeout=20)
    print("Panel OK: wrong bucket refused, right bucket accepted, nothing written by the check, backup sent, verified, and "
          "found and recovered by another computer.")


def main(binary, garage_binary, output):
    with tempfile.TemporaryDirectory(prefix="elzevir-s3-") as temporary:
        root = Path(temporary)
        cert, key = root / "cert.pem", root / "key.pem"
        subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-subj",
                        "/CN=localhost", "-addext", "subjectAltName=IP:127.0.0.1", "-addext",
                        "basicConstraints=critical,CA:FALSE", "-keyout", key, "-out", cert,
                        "-days", "1"], check=True, stderr=subprocess.DEVNULL)
        garage = Garage(garage_binary, root)
        listener = tls_front(cert, key, garage.port)
        url = f"https://127.0.0.1:{listener.getsockname()[1]}"
        env = dict(os.environ, SSL_CERT_FILE=str(cert), NO_PROXY="127.0.0.1", no_proxy="127.0.0.1")
        try:
            command_line(binary, root, url, garage, env)
            if output:
                output.mkdir(parents=True, exist_ok=True)
                panel(binary, root / "panel", url, garage, env, output)
        finally:
            listener.close()
            garage.server.terminate()
            garage.server.wait(timeout=20)


if __name__ == "__main__":
    main(str(Path(sys.argv[1]).resolve()), str(Path(sys.argv[2]).resolve()),
         Path(sys.argv[3]).resolve() if len(sys.argv) > 3 else None)
