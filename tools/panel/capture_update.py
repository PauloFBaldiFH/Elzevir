#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Update a personal library from the panel, with a server that stands for GitHub.

It runs in a network with no way out. The next version is the same program with another
number, so the panel that reopens is a real one; a version that does not run is a script."""
import argparse
import hashlib
import http.server
import importlib.util
import io
import json
import os
from pathlib import Path
import platform
import ssl
import subprocess
import sys
import tarfile
import tempfile
import threading
import time

from capture_dashboard import Terminal, capture

SOURCE = Path(__file__).resolve().parents[2] / "e2e/publish-tunnel.py"
SPEC = importlib.util.spec_from_file_location("publish_tunnel", SOURCE)
stand_in = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(stand_in)

HOSTS = ("github.com", "api.github.com")
REPOSITORY = "/PauloFBaldiFH/Elzevir"
SIZES = [(80, 24), (100, 30), (160, 50), (240, 70)]
# A test build reads and checks a large program slowly.
PATIENCE = 180


class GitHub(http.server.BaseHTTPRequestHandler):
    """The list of releases and the files of one of them."""
    version, notes, files, down = "", "", {}, False

    def do_GET(self):
        if self.path.startswith("/repos/"):
            answer = json.dumps([{
                "tag_name": GitHub.version, "body": GitHub.notes, "draft": False,
                "prerelease": "-" in GitHub.version,
            }]).encode()
        else:
            base = f"{REPOSITORY}/releases/download/{GitHub.version}/"
            answer = GitHub.files.get(self.path.removeprefix(base))
        if GitHub.down or answer is None:
            self.send_error(503 if GitHub.down else 404)
            return
        self.send_response(200)
        self.send_header("Content-Length", str(len(answer)))
        self.end_headers()
        self.wfile.write(answer)

    def log_message(self, *_):
        pass


def publish(version, program):
    packed = io.BytesIO()
    with tarfile.open(fileobj=packed, mode="w:gz", compresslevel=1) as package:
        entry = tarfile.TarInfo("elzevir")
        entry.size, entry.mode = len(program), 0o755
        package.addfile(entry, io.BytesIO(program))
    name = f"elzevir-{version}-{platform.machine()}-unknown-linux-musl.tar.gz"
    digest = hashlib.sha256(packed.getvalue()).hexdigest()
    GitHub.version = version
    GitHub.files = {name: packed.getvalue(), "SHA256SUMS": f"{digest}  {name}\n".encode()}


def wait(term, label, seconds=PATIENCE):
    deadline = time.monotonic() + seconds
    while not term.contains(label):
        assert time.monotonic() < deadline, (label, term.screen.display)
        term.read(0.1)


def steps(term, labels, last):
    """Which of these texts were seen before the last one."""
    seen, deadline = [], time.monotonic() + PATIENCE
    while not term.contains(last):
        assert time.monotonic() < deadline, (last, seen, term.screen.display)
        seen += [label for label in labels if label not in seen and term.contains(label)]
        term.read(0.05)
    return seen


def exercise(folder, output):
    program = folder / "bin/elzevir"
    data = folder / "data"
    current = subprocess.run([program, "--version"], capture_output=True, text=True,
                             check=True).stdout.split()[1]
    following = "9" + current[1:]
    port = stand_in.direct.free_ports(1)[0]
    config = data / "server.toml"
    config.write_text(f'[server]\ndata_dir = "."\nlisten = "127.0.0.1:{port}"\n')
    subprocess.run([program, "background", "--config", config], check=True)
    original = program.read_bytes()
    broken = f"#!/bin/sh\n[ \"$1\" = --version ] && echo 'elzevir {following}' && exit 0\nexit 1\n"
    GitHub.notes = "## O que mudou\n* Empréstimos mais rápidos by @alguem\n"
    publish(f"v{following}", broken.encode())

    env = dict(os.environ, TERM="xterm-256color", LC_ALL="C.UTF-8", SSH_CONNECTION="PTY")
    for key in ("DISPLAY", "WAYLAND_DISPLAY", "NO_COLOR"):
        env.pop(key, None)
    term = Terminal(program, ["panel", "--config", config, "--lang", "pt-BR"], env)
    try:
        term.size(80, 24)
        term.wait_for("No ar")
        term.send(b"5")
        wait(term, "Há uma versão nova do Elzevir")
        for size in SIZES:
            term.size(*size)
            term.wait_for("Instalar [i]")
            capture(term, output, "versao-nova-{}x{}".format(*size))
        term.wait_for("Empréstimos mais rápidos")
        assert not term.contains("alguem")
        term.size(80, 24)
        print("Panel: the newer version of the release page is shown, with its notes.")

        GitHub.down = True
        term.click("Instalar [i]")
        term.wait_for(following)
        capture(term, output, "versao-confirmacao-80x24")
        assert stand_in.direct.listening(port), "nothing before the confirmation"
        term.send(b"y")
        wait(term, "Última instalação: Não foi possível baixar do GitHub")
        assert stand_in.direct.listening(port), "the library stopped without a version to install"
        GitHub.down = False
        print("Panel: without GitHub, the reason is said and the library goes on.")

        term.send(b"i")
        term.wait_for(following)
        term.send(b"y")
        seen = steps(term, ["Baixando do GitHub", "fazendo o backup", "Iniciando a versão nova",
                            "Voltando à anterior"], "Última instalação: Não funcionou")
        # The panel looks from time to time, so a short step may go by unseen.
        assert "Baixando do GitHub" in seen, seen
        capture(term, output, "versao-desfeita-80x24")
        assert program.read_bytes() == original
        stand_in.wait_for(lambda: stand_in.direct.listening(port), "library back", 60)
        term.wait_for("Instalar [i]")
        print("Panel: a version that does not run gives the place back:", "; ".join(seen))

        publish(f"v{following}", original.replace(current.encode(), following.encode()))
        term.send(b"i")
        term.wait_for(following)
        term.send(b"y")
        seen = steps(term, ["Baixando do GitHub", "fazendo o backup", "Trocando de versão",
                            "Iniciando a versão nova"], "A versão nova está instalada")
        assert "Baixando do GitHub" in seen and len(seen) > 1, seen
        for size in SIZES:
            term.size(*size)
            term.wait_for("Reabrir [a]")
            capture(term, output, "versao-instalada-{}x{}".format(*size))
        term.size(80, 24)
        term.click("Reabrir [a]")
        term.wait_for("No ar")
        term.send(b"5")
        wait(term, "Você está com a versão mais nova")
        assert term.contains(following) and not term.contains(current)
        capture(term, output, "versao-em-dia-80x24")
        left = [entry.name for entry in program.parent.iterdir() if ".lock" not in entry.name]
        print("Panel: installed, reopened in the new version:", "; ".join(seen))
        print("Next to the program:", left)
    finally:
        term.close()
        shown = subprocess.run([program, "status", "--json", "--config", config],
                               capture_output=True, text=True).stdout
        if process := (json.loads(shown or "{}").get("health") or {}).get("pid"):
            os.kill(process, 15)


def inside(binary, output):
    stand_in.loopback_up()
    with tempfile.TemporaryDirectory(prefix="elzevir-update-") as temporary:
        folder = Path(temporary)
        for name in ("bin", "data"):
            (folder / name).mkdir()
        # Without symbols a test build is half the size.
        subprocess.run(["strip", "-o", folder / "bin/elzevir", binary], check=True)
        (folder / "hosts").write_text(f"127.0.0.1 localhost {' '.join(HOSTS)}\n")
        subprocess.run(["mount", "--bind", folder / "hosts", "/etc/hosts"], check=True)
        stand_in.direct.certificate(folder, *HOSTS)
        os.environ["SSL_CERT_FILE"] = str(folder / "ca.pem")
        for name in ("SSL_CERT_DIR", "HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"):
            os.environ.pop(name, None)
        server = http.server.ThreadingHTTPServer(("127.0.0.1", 443), GitHub)
        secure = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        secure.load_cert_chain(folder / "server.pem", folder / "server.key")
        server.socket = secure.wrap_socket(server.socket, server_side=True)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        exercise(folder, output)


def main():
    if sys.argv[1:2] == ["--inside"]:
        inside(*map(Path, sys.argv[2:4]))
        return
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=Path("target/debug/elzevir"))
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    stand_in.isolate(__file__, args.binary.resolve(), args.output.resolve())


if __name__ == "__main__":
    main()
