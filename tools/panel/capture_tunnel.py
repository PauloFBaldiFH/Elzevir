#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Publish, correct and unpublish a library through its own tunnel, from the panel, with the
stand-ins of e2e/publish-tunnel.py. It runs in a network with no way out."""
import argparse
import importlib.util
import os
from pathlib import Path
import sys

from capture_dashboard import Terminal, capture

SOURCE = Path(__file__).resolve().parents[2] / "e2e/publish-tunnel.py"
SPEC = importlib.util.spec_from_file_location("publish_tunnel", SOURCE)
acceptance = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(acceptance)

NAME = acceptance.NAME
SIZES = [(80, 24), (100, 30), (160, 50), (240, 70)]


def paste(term, text):
    """What a terminal sends when the person pastes."""
    term.send(b"\x1b[200~" + text.encode() + b"\x1b[201~")


def exercise(library, folder, output):
    env = dict(os.environ, TERM="xterm-256color", LC_ALL="C.UTF-8", SSH_CONNECTION="PTY")
    for key in ("DISPLAY", "WAYLAND_DISPLAY", "NO_COLOR"):
        env.pop(key, None)
    acceptance.install(library)
    term = Terminal(library.elzevir, ["panel", "--config", library.config, "--lang", "pt-BR"], env)
    try:
        term.size(80, 24)
        term.wait_for("No ar")
        term.send(b"3")
        term.click("Publicar [i]")
        term.wait_for("Nome na internet")
        capture(term, output, "tunel-escolha-80x24")
        term.click("( ) Túnel na Cloudflare")
        term.wait_for("Comando ou código")
        term.send(NAME.encode())
        term.send(b"\t")
        paste(term, f"sudo cloudflared service install {acceptance.BAD}\n")
        term.wait_for("****")
        assert not term.contains("eyJ")
        capture(term, output, "tunel-formulario-80x24")
        term.click("Revisar")
        term.wait_for("(*) Voltar")
        for label in ("http://localhost:7480", "pode ver o que passa"):
            assert term.contains(label), (label, term.screen.display)
        capture(term, output, "tunel-revisao-80x24")
        assert library.publish("status")["state"] == "off", "nothing before the confirmation"
        term.click("( ) Publicar")
        term.wait_for("(*) Publicar")
        term.click("Confirmar escolha", last=True)
        term.wait_for("não reconhece o código")
        capture(term, output, "tunel-codigo-recusado-80x24")
        print("Panel: way chosen, code hidden, review on Back, a wrong code explained.")

        # By keyboard: the name stays, the code is pasted again.
        term.send(b"i")
        term.wait_for("já está guardado")
        term.send(b"\t")
        paste(term, acceptance.GOOD)
        term.wait_for("****")
        for _ in range(4):  # the port, each choice of what to publish and Review
            term.send(b"\t")
        term.send(b"\r")
        term.wait_for("(*) Voltar")
        term.send(b"\x1b[C")
        term.send(b"\r")
        term.wait_for("O nome ainda não leva a esta biblioteca")
        term.size(160, 50)
        term.wait_for("http://localhost:7480")
        capture(term, output, "tunel-sem-rota-160x50")
        acceptance.Edge.service = 7480
        term.send(b"t")
        term.wait_for("A biblioteca está na internet")
        for size in SIZES:
            term.size(*size)
            for label in (f"https://{NAME}", "Despublicar [p]", "Alterar [i]"):
                term.wait_for(label)
            capture(term, output, "tunel-no-ar-{}x{}".format(*size))
        assert acceptance.visit(folder)[0].status == 200
        print("Panel: missing route explained and, once made at Cloudflare, published.")

        term.size(80, 24)
        term.send(b"5")
        term.wait_for("Túnel [t]")
        capture(term, output, "tunel-versoes-80x24")
        term.send(b"t")
        term.wait_for("alguns instantes")
        term.send(b"y")
        term.wait_for("Não foi possível obter o programa")
        library.state("published")
        print("Panel: an update that does not arrive is explained and the library goes on.")

        term.send(b"3")
        term.wait_for("Despublicar [p]")
        term.send(b"p")
        term.wait_for("código do túnel é apagado")
        term.send(b"y")
        term.wait_for("A biblioteca não está mais na internet.")
        acceptance.wait_for(lambda: not library.connectors(), "end of the program")
        assert acceptance.direct.listening(library.port)
        print("Panel: unpublished, the code erased, and the desk goes on.")
    finally:
        term.close()


def main():
    if sys.argv[1:2] == ["--inside"]:
        binary, output = map(Path, sys.argv[2:4])
        acceptance.inside(binary, lambda library, folder: exercise(library, folder, output))
        return
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=Path("target/debug/elzevir"))
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    acceptance.isolate(__file__, args.binary.resolve(), args.output.resolve())


if __name__ == "__main__":
    main()
