#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Exercise personal restore through the panel and CLI on a disposable institution."""
import argparse
import json
import os
from pathlib import Path
import secrets
import subprocess
import tempfile

from capture_backups import wait_for
from capture_dashboard import Terminal, capture


def pick(term, path):
    """The list opens by itself, and the chosen file is checked without another question."""
    term.click("Escolher backup")
    term.wait_for("Explorador de pastas")
    term.send(b"\x1b[200~" + os.fsencode(path) + b"\x1b[201~")
    term.wait_for("Pressione Enter")
    term.send(b"\r")
    term.wait_for(Path(path).name[-20:])
    term.click("Usar este arquivo")


def recover_first_use(binary, home, output, env, archive, password):
    from capture_first_use import sign_in

    env = dict(env, HOME=str(home), XDG_DATA_HOME=str(home), XDG_CONFIG_HOME=str(home))
    data = home / "elzevir"
    home.mkdir(parents=True)
    config = data / "server.toml"
    runtime = data / "elzevir-runtime.json"
    damaged = home / "incompleto.elzevir.zst"
    damaged.write_bytes(archive.read_bytes()[:128])
    before = sorted(home.iterdir())

    def choose(path):
        pick(term, path)

    # What the file manager runs. The file waits in the form and nothing is written.
    term = Terminal(binary, ["open", damaged, "--lang", "pt-BR"], env)
    try:
        term.size(80, 24)
        term.wait_for("Conferir backup")
        term.wait_for(damaged.name)
        capture(term, output, "abrir-pelo-gerenciador-80x24")
        assert sorted(home.iterdir()) == before
    finally:
        term.close()

    term = Terminal(binary, ["start", "--listen", "127.0.0.1:0", "--lang", "pt-BR"], env)
    try:
        term.size(80, 24)
        term.wait_for("Já tenho backup")
        term.click("Já tenho backup")
        term.wait_for("1. Escolha o arquivo do backup")
        capture(term, output, "primeira-restauracao-80x24")
        term.send(b"\x1b")
        term.wait_for("Já tenho backup")
        term.send(b"4")
        term.wait_for("1. Escolha o arquivo do backup")
        term.click("Escolher backup")
        term.wait_for(damaged.name)
        assert not term.contains("Na nuvem")
        capture(term, output, "escolher-na-instalacao-nova-80x24")
        term.send(b"\x1b")
        term.wait_for("1. Escolha o arquivo do backup")
        choose(damaged)
        term.wait_for("O backup está danificado ou incompleto.")
        assert sorted(home.iterdir()) == before
        capture(term, output, "copia-incompleta-80x24")
        choose(archive)
        term.wait_for("os ajustes da cópia.")
        term.wait_for("Biblioteca: Biblioteca Horizonte")
        # The buttons are the last part of the frame.
        term.wait_for("Confirmar escolha")
        capture(term, output, "confirmar-biblioteca-nova-80x24")
        assert sorted(home.iterdir()) == before
        term.click("Restaurar", last=True)
        term.wait_for("(*) Restaurar")
        assert sorted(home.iterdir()) == before
        term.click("Confirmar escolha", last=True)
        term.wait_for("Biblioteca restaurada")
        assert b"Biblioteca Horizonte" in config.read_bytes() and not runtime.exists()
        assert not [p for p in home.iterdir() if p.name.startswith(".elzevir-")]
        capture(term, output, "destino-restaurado-80x24")
    finally:
        term.close()
        if runtime.exists():
            subprocess.run([binary, "stop", "--data-dir", data], env=env, check=True, timeout=15)

    server = subprocess.Popen([binary, "serve", "--config", config, "--listen", "127.0.0.1:0"],
                              env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        wait_for(runtime.is_file, "restored first-use library started")
        sign_in(json.loads(runtime.read_bytes())["listen"], "admin", password)
    finally:
        if server.poll() is None:
            subprocess.run([binary, "stop", "--data-dir", data], env=env, check=True, timeout=15)
        server.wait(timeout=15)
    print("First-use recovery OK. The restored administrator signed in to the new destination.")


def exercise(binary, root, output, baseline):
    data = root / "elzevir"
    config = data / "server.toml"
    env = dict(os.environ, XDG_DATA_HOME=str(root), XDG_CONFIG_HOME=str(root / "config"),
               HOME=str(root), TERM="xterm-256color", LC_ALL="C.UTF-8", SSH_CONNECTION="local fixture")
    for key in ("DISPLAY", "WAYLAND_DISPLAY", "NO_COLOR", "ELZEVIR_CONFIG", "ELZEVIR_DATA_DIR"):
        env.pop(key, None)

    def cli(*args, stdin=None):
        return subprocess.run([binary, *map(str, args)], input=stdin, env=env,
                              capture_output=True, check=True, timeout=30).stdout

    def wait_for_review():
        term.wait_for("O servidor para antes.")
        # The summary can arrive before the button. The underlying "Voltar à
        # central" is still visible in a partial frame and shares its prefix.
        def back_visible():
            term.read(0.1)
            return any("Parar o servidor" in line and "Voltar" in line for line in term.screen.display)
        wait_for(back_visible, "review back button")

    def serve():
        server = subprocess.Popen([binary, "serve", "--config", config, "--listen", "127.0.0.1:0"],
                                  env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        return server

    password = secrets.token_urlsafe(24)
    cli("init", "--name", "Biblioteca Horizonte", "--password-stdin",
        stdin=(password + "\n").encode())
    server = serve()
    term = None
    try:
        wait_for(lambda: (data / "elzevir-runtime.json").exists(), "test service started")
        job = json.loads(cli("backup", "now", "--config", config))["id"]
        archive = data / "backups" / (f"elzevir-{job}.age" if baseline else f"elzevir-{job}.elzevir.zst")
        wait_for(lambda: archive.exists(), "backup file published")
        cli("backup", "verify", "--input", archive, *(["--recovery-key", data / "backup.key"] if baseline else []))
        if not baseline:
            recover_first_use(binary, root / "Nova coleção", output, env, archive, password)
            # With a library running, the command also stops at the form.
            term = Terminal(binary, ["open", archive, "--lang", "pt-BR"], env)
            try:
                term.size(120, 36)
                term.wait_for("Conferir backup")
                term.wait_for(archive.name[-30:])
                capture(term, output, "abrir-com-biblioteca-120x36")
                assert not term.contains("Confirmar escolha")
            finally:
                term.close()
        term = Terminal(binary, ["panel", "--config", config, "--lang", "pt-BR"], env)
        term.size(80, 24)
        term.wait_for("No ar")
        term.send(b"4")
        term.wait_for("Restaurar dados")
        if not baseline:
            term.size(160, 45)
            # Wait for the new layout, including the button below the matching heading.
            def details_visible():
                term.read(0.1)
                return "4 Backup" in term.screen.display[1] and any(
                    line.strip() == "Ver detalhes" for line in term.screen.display[24:])
            wait_for(details_visible, "details button after resize")
            term.click("Ver detalhes", last=True)
            term.wait_for("Restaurar esta cópia")
            term.click("Restaurar esta cópia")
            term.wait_for(archive.name)
            term.send(b"\x1b")
            term.click("Voltar à central", last=True)
            term.size(80, 24)
        term.click("Restaurar dados")
        if baseline:
            term.wait_for("Validar cópia")
            term.send(b"\x1bOQ")
            term.wait_for(archive.name)
            capture(term, output, "antes-seletor")
            term.send(b"\x1b")
            for label, path in (("Arquivo cifrado", archive), ("Arquivo da chave", data / "backup.key")):
                term.click(label, last=True)
                term.send(b"\x1b[200~" + os.fsencode(path) + b"\x1b[201~")
            term.read(1)
            term.click("Validar cópia", last=True)
            term.wait_for("Confirmar escolha")
            capture(term, output, "antes-revisao")
            return
        capture(term, output, "restauracao-inicial")
        term.click("Escolher backup")
        term.click("Na nuvem")
        term.wait_for("Cópia fora deste computador")
        term.click("Central de backups", last=True)
        term.click("Restaurar dados")
        term.click("Escolher backup")
        # A narrow list shortens the name and keeps its end, which tells copies apart.
        term.wait_for(archive.name[-30:])
        capture(term, output, "escolher-arquivo-80x24")
        term.size(160, 45)
        term.wait_for("Item selecionado")
        term.wait_for(archive.name[-30:])
        capture(term, output, "escolher-arquivo-160x45")
        term.size(80, 24)
        term.wait_for(archive.name[-30:])
        term.send(b"\x1b[B")
        term.wait_for(archive.name)
        term.send(b"\r")
        wait_for_review()
        capture(term, output, "revisao-pessoal-80x24")
        term.click("Voltar")
        wait_for(lambda: (term.read(0.1) or not term.contains("O servidor para antes.")), "review closed")
        term.wait_for("Conferido ·")
        capture(term, output, "copia-validada-80x24")
        term.click("Revisar backup")
        wait_for_review()
        term.size(160, 45)
        wait_for_review()
        capture(term, output, "revisao-pessoal")
        term.click("Voltar")
        wait_for(lambda: (term.read(0.1) or not term.contains("O servidor para antes.")), "review closed")
        term.wait_for("Escolher backup")
        assert "policy" in json.loads(cli("operations", "--data-dir", data, "list"))
        term.close()
        term = None
        cli("stop", "--data-dir", data)
        server.wait(timeout=15)
        original = config.read_bytes()
        assert b"Biblioteca Horizonte" in original
        config.write_bytes(original.replace(b"Biblioteca Horizonte", b"Nome temporario"))
        cli("backup", "restore", "--input", archive,
            "--config", config, "--data-dir", data, "--confirm-restore")
        assert b"Biblioteca Horizonte" in config.read_bytes()
        config.write_bytes(original.replace(b"Biblioteca Horizonte", b"Nome temporario"))
        server = serve()
        wait_for(lambda: (data / "elzevir-runtime.json").exists(), "service to stop started")
        term = Terminal(binary, ["panel", "--config", config, "--lang", "pt-BR"], env)
        term.size(80, 24)
        term.wait_for("No ar")
        term.send(b"4")
        term.click("Restaurar dados")
        pick(term, archive)
        wait_for_review()
        term.click("Parar o servidor", last=True)
        term.wait_for("saem do ar.")
        assert server.poll() is None
        term.click("Parar", last=True)
        server.wait(timeout=15)
        # The same backup is checked again by itself, and the restore still waits for the choice.
        term.wait_for("O serviço continuará parado.")
        capture(term, output, "confirmacao-pessoal-80x24")
        term.click("Restaurar", last=True)
        assert b"Nome temporario" in config.read_bytes()
        term.click("Confirmar escolha", last=True)
        term.wait_for("Restaurado.")
        term.wait_for("Iniciar o servidor")
        assert b"Biblioteca Horizonte" in config.read_bytes()
        assert not (data / "elzevir-restore.json").exists()
        capture(term, output, "resultado-pessoal-80x24")
        term.send(b"6")
        term.send(b"c")
        term.wait_for("Biblioteca Horizonte")
        term.close()
        term = None
        server = serve()
        wait_for(lambda: (data / "elzevir-runtime.json").exists(), "restored service started")
        assert "policy" in json.loads(cli("operations", "--data-dir", data, "list"))
        print("PTY OK: archive by mouse, verification, personal review, return. "
              "Both the CLI and the panel restored the saved configuration and the restarted service answered IPC.")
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
    with tempfile.TemporaryDirectory(prefix="elzevir-restauracao-") as tmp:
        exercise(args.binary.resolve(), Path(tmp), args.output, args.baseline)
