#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Exercise local HTTP checks and service loss in a disposable terminal."""
import argparse
import json
import os
from pathlib import Path
import secrets
import subprocess
import tempfile

from capture_backups import wait_for
from capture_dashboard import Terminal, capture


def exercise(binary, root, folder, baseline):
    data = root / "elzevir"
    config = data / "server.toml"
    env = dict(os.environ, XDG_DATA_HOME=str(root), XDG_CONFIG_HOME=str(root / "config"),
               HOME=str(root), TERM="xterm-256color", LC_ALL="C.UTF-8", SSH_CONNECTION="PTY")
    for key in ("DISPLAY", "WAYLAND_DISPLAY", "NO_COLOR", "ELZEVIR_CONFIG",
                "ELZEVIR_BROKER_URL", "ELZEVIR_DATA_DIR"):
        env.pop(key, None)

    def cli(*args, stdin=None):
        return subprocess.run([binary, *map(str, args)], input=stdin, env=env,
                              capture_output=True, check=True, timeout=30).stdout

    cli("init", "--name", "Biblioteca Horizonte", "--password-stdin",
        stdin=(secrets.token_urlsafe(24) + "\n").encode())
    original_config = config.read_bytes()
    server = subprocess.Popen([binary, "serve", "--config", config, "--listen", "127.0.0.1:0"],
                              env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    term = None
    try:
        wait_for(lambda: (data / "elzevir-runtime.json").is_file(), "isolated server started")
        term = Terminal(binary, ["panel", "--config", config, "--lang", "pt-BR"], env)
        term.size(160, 45)
        term.wait_for("Em execução")
        term.send(b"3")
        if baseline:
            term.wait_for("Q compartilhar")
            capture(term, folder, "antes-enderecos")
            term.send(b"m")
            term.wait_for("Recuperar endereço")
            capture(term, folder, "antes-gerenciar")
            return

        addresses = json.loads(cli("addresses", "--config", config))
        listener = json.loads((data / "elzevir-runtime.json").read_bytes())["listen"]
        assert addresses["observed_listen"] == listener
        assert addresses["catalog"] == f"http://{listener}/"
        assert addresses["staff"] == f"http://{listener}/equipe"
        assert addresses["tested_at"] is None
        assert addresses["dns"] == addresses["internet"] == "not_tested"
        term.wait_for("Testar acessos locais")
        term.wait_for("Teste HTTP do catálogo: Não executado")
        term.wait_for("Teste HTTP do formulário de login: Não executado")
        point = term.point("Testar acessos locais")
        term.mouse(0, point)
        term.size(80, 24)
        term.mouse(0, point, release=True)
        assert term.contains("Teste HTTP do catálogo: Não executado")
        for key in [b"t", b"Q", b"m"]:
            term.send(key)
            assert term.contains("Testar acessos locais")
            assert not term.contains("Operação com confirmação")
        term.click("Testar acessos locais")
        catalog_ok = "Teste HTTP do catálogo: OK"
        staff_ok = "Teste HTTP do formulário de login: OK"
        term.wait_for(catalog_ok)
        term.wait_for(staff_ok)
        for width, height in [(80, 24), (100, 30), (120, 30), (160, 45), (180, 50), (200, 60)]:
            term.size(width, height)
            for label in (catalog_ok, staff_ok, addresses["catalog"], addresses["staff"],
                          "DNS, TLS e acesso remoto não foram testados.", "Testar acessos locais"):
                assert term.contains(label), (width, height, label)
            assert not any(term.contains(label) for label in
                           ("Domínio próprio", "Endereço gratuito", "Autorizar Cloudflare"))
            if width in (80, 160):
                capture(term, folder, f"enderecos-{width}x{height}")

        # A fresh panel must wait for explicit keyboard input before testing.
        term.close()
        term = None
        term = Terminal(binary, ["panel", "--config", config, "--lang", "pt-BR", "--ascii"], env)
        term.size(80, 24)
        term.wait_for("Em execução")
        term.send(b"3")
        term.wait_for("Teste HTTP do catálogo: Não executado")
        term.send(b"v")
        term.wait_for(catalog_ok)
        term.wait_for(staff_ok)
        cli("stop", "--data-dir", data)
        server.wait(timeout=15)
        wait_for(lambda: (term.read(0.2) or not term.contains(addresses["catalog"])),
                 "stopped listener removed")
        assert not term.contains(catalog_ok) and not term.contains(staff_ok)
        assert config.read_bytes() == original_config
        assert not any((data / "host-jobs").glob("*.json"))
        assert not any((data / "secrets" / name).exists() for name in
                       ("broker.json", "cf-intent.json", "cf-config.json"))
        print("PTY OK: actual listener, local catalog and login HTTP checks, mouse, keyboard, "
              "six sizes and stale results cleared after shutdown.")
    finally:
        if term:
            term.close()
        if server.poll() is None:
            try:
                cli("stop", "--data-dir", data)
            finally:
                server.wait(timeout=15)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=Path("target/debug/elzevir"))
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--baseline", action="store_true")
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="elzevir-addresses-") as tmp:
        exercise(args.binary.resolve(), Path(tmp), args.output, args.baseline)
