#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Exercise address navigation, cancellation and explicit HTTP probes on a disposable host."""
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

        term.wait_for("Estado do acesso público")
        capture(term, folder, "enderecos-160x45")
        term.size(80, 24)
        capture(term, folder, "enderecos-80x24")
        point = term.point("Domínio próprio")
        term.mouse(0, point)
        term.size(120, 30)
        term.mouse(0, point, release=True)
        assert term.contains("Estado do acesso público")
        term.size(80, 24)
        term.click("Endereço gratuito")
        term.wait_for("Cadastro e conector local")
        capture(term, folder, "gratuito-80x24")
        term.click("Solicitar endereço")
        term.wait_for("Nome da instituição")
        for label, text in [("Nome da instituição", "Biblioteca Horizonte"),
                            ("Email de contato", "cadastro@example.invalid"),
                            ("Slug solicitado", "biblioteca-horizonte")]:
            term.click(label, last=True)
            term.send(text.encode())
        term.wait_for("Nome solicitado")
        capture(term, folder, "solicitar-gratuito-80x24")
        term.click("Serviço de endereços", last=True)
        term.wait_for("Broker HTTPS")
        term.click("Cancelar", last=True)
        term.click("Recuperar endereço")
        term.wait_for("Operação com confirmação")
        term.click("Cancelar", last=True)
        term.click("Domínio próprio")
        term.wait_for("Autorizar Cloudflare")
        term.click("Autorizar Cloudflare")
        term.wait_for("Entrar na Cloudflare")
        capture(term, folder, "autorizar-cloudflare")
        term.click("Cancelar", last=True)
        term.click("Configurar nomes")
        term.wait_for("Publicar endereços")
        term.wait_for("página de login")
        term.wait_for("Informe dois nomes")
        term.click("Nome de host do catálogo")
        term.send(b"catalogo.example.org")
        term.click("Nome de host da equipe")
        term.send(b"equipe.example.org")
        assert not term.contains("Informe dois nomes")
        capture(term, folder, "revisar-dominio-80x24")
        term.send(b"\x1b")
        term.size(160, 45)
        capture(term, folder, "dominio-160x45")
        term.click("Testes", last=True)
        term.wait_for("Testar acessos locais")
        term.click("Testar acessos locais")
        term.wait_for("Teste HTTP do catálogo: OK")
        term.wait_for("Teste HTTP do formulário de login: OK")
        capture(term, folder, "testes-160x45")
        term.click("Eventos", last=True)
        term.wait_for("Eventos recentes do conector")
        capture(term, folder, "eventos-do-conector")
        term.click("Meus endereços")
        term.size(80, 24)
        term.click("Testes", last=True)
        term.click("Próximo", last=True)
        term.wait_for("Anterior")
        term.click("Anterior", last=True)
        term.wait_for("O teste local consulta")
        term.click("Meus endereços")
        # Tab through the visible targets and activate the route using Enter.
        for _ in range(24):
            term.send(b"\t")
            if term.contains("> Domínio próprio"):
                break
        term.wait_for("> Domínio próprio")
        term.send(b"\r")
        term.wait_for("Configurar nomes")
        for width, height in [(100, 30), (120, 30), (180, 50), (200, 60)]:
            term.size(width, height)
            assert term.contains("Autorizar Cloudflare") and term.contains("Configurar nomes")
        assert config.read_bytes() == original_config
        assert not any((data / "host-jobs").glob("*.json"))
        assert not any((data / "secrets" / name).exists() for name in
                       ("broker.json", "cf-intent.json", "cf-config.json"))
        assert json.loads(cli("address", "--config", config, "status"))["phase"] == "not_registered"
        # An explicit lookup on this unregistered institution must finish with a failure receipt.
        term.size(160, 45)
        term.click("Endereço gratuito")
        term.click("Consultar cadastro")
        term.wait_for("Operação com confirmação")
        term.click("Confirmar", last=True)

        def failed_lookup():
            receipts = [json.loads(p.read_bytes()) for p in (data / "host-jobs").glob("*.json")]
            return len(receipts) == 1 and (receipts[0]["action"], receipts[0]["state"]) == ("broker", "failed")

        wait_for(failed_lookup, "single failed lookup recorded by the host helper")
        term.wait_for("Serviço de endereços: Falhou")
        capture(term, folder, "consulta-sem-cadastro")
        assert config.read_bytes() == original_config and not (data / "secrets/broker.json").exists()
        print("PTY OK: both routes, mouse and keyboard, resize, cancelled forms without jobs, "
              "real local catalog and staff HTTP responses, one confirmed lookup with a failed "
              "host receipt on the unregistered institution.")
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
