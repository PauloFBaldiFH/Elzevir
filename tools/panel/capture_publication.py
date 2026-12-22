#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Publish, correct and unpublish a library through the panel, against the local authority
of e2e/publish-pebble.py. Nothing reaches the internet."""
import argparse
import importlib.util
import os
from pathlib import Path
import tempfile

from capture_dashboard import Terminal, capture

SOURCE = Path(__file__).resolve().parents[2] / "e2e/publish-pebble.py"
SPEC = importlib.util.spec_from_file_location("publish_pebble", SOURCE)
acceptance = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(acceptance)


def clear(term, letters):
    for _ in range(letters):
        term.send(b"\x7f")


def exercise(library, folder, authority, port, wrong, output):
    env = dict(os.environ, TERM="xterm-256color", LC_ALL="C.UTF-8", SSH_CONNECTION="PTY")
    for key in ("DISPLAY", "WAYLAND_DISPLAY", "NO_COLOR"):
        env.pop(key, None)
    term = Terminal(library.elzevir, ["panel", "--config", library.config, "--lang", "pt-BR"], env)
    try:
        term.size(80, 24)
        term.wait_for("No ar")
        term.send(b"3")
        # Before publishing, the card comes after the daily tests, below the fold here.
        while not term.contains("Não publicada"):
            assert "- Descer" not in term.screen.display[-1], term.screen.display
            term.click("Descer")
        capture(term, output, "publicacao-fora-80x24")

        # The server looks this name up first; its zone never exists, so no authority is asked.
        term.click("Publicar [i]")
        term.wait_for("Nome na internet")
        term.send(b"library.invalid")
        term.click("Revisar")
        term.wait_for("(*) Voltar")
        capture(term, output, "publicacao-revisao-80x24")
        assert library.publish("status")["state"] == "off", "nothing before the confirmation"
        term.click("( ) Publicar")
        term.wait_for("(*) Publicar")
        term.click("Confirmar escolha", last=True)
        term.wait_for("Há um problema com a biblioteca na internet")
        term.size(160, 50)
        term.wait_for("O nome ainda não leva a nenhum endereço")
        term.wait_for("Próxima tentativa")
        capture(term, output, "publicacao-sem-nome-160x50")
        print("Panel: form, review on Back, a name that does not exist explained.")

        library.publish("start", "--name", acceptance.NAME, "--port", wrong, "--accept-terms",
                        "--authority", authority.directory, "--authority-root", folder / "ca.pem")
        term.wait_for("Outro programa respondeu no lugar da biblioteca")
        term.size(80, 24)
        term.send(b"t")
        term.wait_for("Tentando de novo agora.")
        library.state("waiting", problem="another_answer")

        term.send(b"i")
        term.wait_for(acceptance.NAME)
        term.send(b"\t")
        clear(term, 5)
        term.send(str(port).encode())
        term.send(b"\r")
        term.send(b"\r")
        term.wait_for("O certificado vem de localhost")
        term.send(b"\x1b[C")
        term.send(b"\r")
        term.wait_for("A biblioteca está na internet")
        for size in [(80, 24), (100, 30), (160, 50), (240, 70)]:
            term.size(*size)
            for label in (f"https://{acceptance.NAME}", "Despublicar [p]", "Alterar [i]"):
                assert term.contains(label), (size, label, term.screen.display)
            capture(term, output, "publicacao-no-ar-{}x{}".format(*size))
        answer, page, _ = acceptance.visit(port, authority.root)
        assert answer.status == 200 and "<html" in page
        print("Panel: port corrected by keyboard, published, and a visit checked the certificate.")

        term.size(80, 24)
        term.send(b"p")
        term.wait_for("nada muda")
        button = next((line.index("Despublicar") + 2, y + 1)
                      for y, line in enumerate(term.screen.display)
                      if "Despublicar" in line and "Cancelar" in line)
        term.mouse(0, button)
        term.mouse(0, button, release=True)
        term.wait_for("A biblioteca não está mais na internet.")
        acceptance.wait_for(lambda: not acceptance.listening(port), "closed port")
        assert acceptance.listening(library.port)
        print("Panel: unpublished, and the desk goes on.")
    finally:
        term.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=Path("target/debug/elzevir"))
    parser.add_argument("--pebble", type=Path, required=True, help="folder with Pebble")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="elzevir-publication-") as temporary:
        folder = Path(temporary)
        acceptance.certificate(folder)
        port, wrong = acceptance.free_ports(2)
        authority = acceptance.Authority(args.pebble.resolve(), folder, port, 90 * 86400)
        library = acceptance.Library(args.binary.resolve(), folder)
        try:
            authority.name_exists()
            library.start()
            exercise(library, folder, authority, port, wrong, args.output)
            library.stop()
        finally:
            authority.close()
            if hasattr(library, "server") and library.server.poll() is None:
                library.server.kill()


if __name__ == "__main__":
    main()
