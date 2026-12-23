#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Open the library on this computer's network from the panel, and close it again.

Every answer is checked at the network address of the computer, as another computer would see it.
"""
import argparse
import os
from pathlib import Path
import secrets
import socket
import subprocess
import tempfile
import tomllib
import urllib.error
import urllib.request

from capture_dashboard import Terminal, capture

DIRECT = urllib.request.build_opener(urllib.request.ProxyHandler({}))


def network_address():
    """The address of this computer on its network; nothing is sent."""
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as probe:
        probe.connect(("192.0.2.1", 9))
        return probe.getsockname()[0]


def opens(url):
    try:
        with DIRECT.open(url, timeout=5) as answer:
            return answer.status == 200
    except urllib.error.HTTPError as refusal:
        refusal.close()
        return False
    except urllib.error.URLError:
        return False


def choose(term, answer):
    term.click("Acesso")
    term.click("Rede local")
    term.wait_for("Na rede da biblioteca, abrir")
    term.click(answer, last=True)
    if answer == "Catálogo e equipe":
        term.wait_for("a senha viaja sem proteção")
    term.click("Salvar", last=True)
    term.wait_for("Salvo. Reinicie")


def restart(term):
    term.click("Reiniciar agora")
    term.wait_for("Encerra as sessões")
    term.send(b"y")
    term.wait_for("Pronto")


def exercise(binary, root, output):
    env = dict(os.environ, HOME=str(root), XDG_DATA_HOME=str(root), XDG_CONFIG_HOME=str(root / "c"),
               TERM="xterm-256color", LC_ALL="C.UTF-8")
    for key in ("DISPLAY", "WAYLAND_DISPLAY", "NO_COLOR", "ELZEVIR_DATA_DIR", "ELZEVIR_CONFIG"):
        env.pop(key, None)
    with socket.socket() as free:
        free.bind(("127.0.0.1", 0))
        port = free.getsockname()[1]
    data = root / "elzevir"
    subprocess.run([binary, "init", "--name", "Biblioteca Horizonte", "--password-stdin",
                    "--listen", f"127.0.0.1:{port}"], input=(secrets.token_urlsafe(24) + "\n").encode(),
                   env=env, capture_output=True, check=True, timeout=30)
    config = data / "server.toml"
    outside = f"http://{network_address()}:{port}"
    term = Terminal(binary, ["start", "--lang", "pt-BR"], env)
    try:
        term.size(80, 24)
        term.wait_for("No ar")
        assert not opens(outside + "/")
        choose(term, "Só o catálogo")
        assert not opens(outside + "/"), "nothing opens before the restart"
        restart(term)
        assert opens(outside + "/") and not opens(outside + "/equipe/login")
        staff = tomllib.loads(config.read_text())["staff"]["listen"]
        assert opens(f"http://{staff}/equipe/login"), "staff still work on this computer"
        term.click("Acesso")
        term.wait_for("a equipe, só neste")
        term.wait_for(outside + "/")
        capture(term, output, "rede-catalogo-80x24")
        choose(term, "Catálogo e equipe")
        restart(term)
        assert opens(outside + "/") and opens(outside + "/equipe/login")
        term.click("Acesso")
        term.wait_for(outside + "/equipe")
        choose(term, "Nada")
        restart(term)
        assert not opens(outside + "/") and opens(f"http://127.0.0.1:{port}/equipe/login")
        print("PTY OK: catalog alone, catalog and staff, and nothing, each checked at the network address.")
    finally:
        term.close()
        subprocess.run([binary, "stop", "--data-dir", data], env=env, capture_output=True, check=False, timeout=15)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=Path("target/debug/elzevir"))
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="elzevir-network-") as folder:
        exercise(args.binary.resolve(), Path(folder), args.output)
