#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Create a disposable library through the terminal and sign in to its staff interface."""
import argparse
import http.cookiejar
import os
from pathlib import Path
import re
import secrets
import socket
import subprocess
import tempfile
import tomllib
import urllib.parse
import urllib.request

from capture_backups import wait_for
from capture_dashboard import Terminal, capture


def sign_in(address, login, password):
    browser = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()))
    url = "http://" + address + "/equipe/login"
    with browser.open(url, timeout=5) as response:
        csrf = re.search(r'name="csrf" value="([^"]+)"', response.read().decode())[1]
    form = urllib.parse.urlencode(dict(login=login, password=password, csrf=csrf)).encode()
    with browser.open(urllib.request.Request(url, data=form, headers={"Origin": "http://" + address}), timeout=5) as response:
        assert "/equipe" in response.url and "/login" not in response.url


def exercise_administrator(term, address):
    term.size(150, 42)
    term.wait_for("Settings")
    term.click("Settings")
    term.wait_for("Create administrator")
    password = secrets.token_urlsafe(20)
    for secret, result in ((password, "Administrator created"),
                           (secrets.token_urlsafe(20), "Could not create")):
        term.click("Create administrator")
        term.wait_for("New administrator login")
        term.send(b"additional.admin")
        term.click("Next")
        term.send(secret.encode())
        assert not term.contains(secret)
        term.click("Next")
        term.send(secret.encode())
        term.click("Create administrator", last=True)
        term.wait_for(result)
    sign_in(address, "additional.admin", password)


def exercise_time_zone(term, data, output):
    """The computer's clock is universal, as in a rented server."""
    term.size(80, 24)
    term.click("Home")
    term.click("Next: set the library's time")
    term.wait_for("America/Sao_Paulo")
    capture(term, output, "fuso-80x24")
    term.send(b"nowhere at all\r")
    term.wait_for("Choose a place from the list first")
    term.send(b"\x7f" * 14 + b"rondonia\r")
    term.wait_for("(*)")
    assert not (data / "elzevir.toml").exists()
    term.send(b"\r")
    term.wait_for("Time zone saved")
    assert tomllib.loads((data / "elzevir.toml").read_text()) == {
        "library": {"time_zone": "America/Porto_Velho"}}
    term.wait_for("Next: turn on automatic backup")
    term.click("Settings")
    term.wait_for("America/Porto_Velho")


def check_monochrome_port(binary, root, env):
    """The PTY renderer retains cells across alternate-screen switches."""
    with socket.socket() as busy:
        busy.bind(("127.0.0.1", 0))
        address = "127.0.0.1:" + str(busy.getsockname()[1])
        term = Terminal(binary, ["start", "--lang", "pt-BR", "--listen", address],
                        dict(env, NO_COLOR="1", COLORTERM="truecolor"))
        try:
            term.size(80, 24)
            term.click("Configurar biblioteca")
            term.wait_for("Porta em uso")
            assert not term.contains("Configurar biblioteca")
            x, y = term.point("Usar esta porta")
            assert term.screen.buffer[y - 1][x - 1].reverse
            term.send(b"\r")
            term.wait_for("Idioma / Language")
            assert not term.contains("Porta em uso")
            assert not re.search(rb"(38|48);[25];", term.output)
            term.click("Cancelar")
            term.wait_for("Configurar biblioteca")
            assert not (root / "elzevir").exists()
        finally:
            term.close()


def exercise(binary, root, output, baseline):
    env = dict(os.environ, HOME=str(root), XDG_DATA_HOME=str(root), XDG_CONFIG_HOME=str(root),
               TERM="xterm-256color", LC_ALL="C.UTF-8", TZ="UTC")
    for key in ("DISPLAY", "WAYLAND_DISPLAY", "NO_COLOR", "ELZEVIR_DATA_DIR", "ELZEVIR_CONFIG"):
        env.pop(key, None)
    if not baseline:
        check_monochrome_port(binary, root, env)
    data = root / "elzevir"
    config = data / "server.toml"
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        address = "127.0.0.1:" + str(sock.getsockname()[1])
    term = Terminal(binary, ["start", "--lang", "pt-BR", "--listen", address], env)
    try:
        term.size(80, 24)
        term.wait_for("Configurar biblioteca")
        term.click("Configurar biblioteca")
        if baseline:
            term.wait_for("Nome da biblioteca")
            capture(term, output, "antes-assistente")
            return
        term.wait_for("Idioma / Language")
        term.click("Cancelar")
        term.wait_for("Configurar biblioteca")
        assert not data.exists()
        term.click("Configurar biblioteca")
        term.wait_for("Idioma / Language")
        capture(term, output, "idioma-80x24")
        term.click("English")
        term.wait_for("Choose the language")
        term.click("Next")
        term.send(b"\x1b[200~Horizonte\x1b[201~")
        term.click("Next")
        term.click("Next")
        password = secrets.token_urlsafe(20)
        term.send(password.encode())
        assert not term.contains(password)
        term.click("Next")
        term.send(password.encode())
        term.click("Next")
        term.click("Review")
        term.wait_for(address)
        term.wait_for("Horizonte")
        assert not data.exists() and not term.contains(password)
        term.click("Back")
        term.wait_for("Initial profile")
        term.click("Review")
        term.size(160, 45)
        capture(term, output, "revisao-160x45")
        term.size(80, 24)
        capture(term, output, "revisao-80x24")
        term.click("Create", last=True)
        wait_for(config.is_file, "first-use configuration published")
        saved = tomllib.loads(config.read_text())
        assert saved["server"]["lang"] == "en" and saved["server"]["listen"] == address
        assert saved["institution"]["name"] == "Horizonte"
        term.wait_for("Library created")
        capture(term, output, "biblioteca-criada")
        assert not (data / "elzevir-runtime.json").exists()
        term.click("Start service")
        wait_for(lambda: (data / "elzevir-runtime.json").exists(), "explicit service start")
        sign_in(address, "admin", password)
        exercise_administrator(term, address)
        exercise_time_zone(term, data, output)
        print("PTY OK: language, masked password, editable review, persisted destination, explicit start, staff sign-in and time zone.")
    finally:
        term.close()
        if (data / "elzevir-runtime.json").exists():
            subprocess.run([binary, "stop", "--data-dir", data], env=env, capture_output=True, check=True, timeout=15)

    incomplete = root / "incomplete"
    incomplete.mkdir()
    config = incomplete / "server.toml"
    original = b"[server\n"
    config.write_bytes(original)
    term = Terminal(binary, ["start", "--config", config, "--lang", "pt-BR"], env)
    try:
        term.size(80, 24)
        term.wait_for("Diagnóstico da instalação")
        assert term.contains("Arquivo de configuração")
        assert "as permissões e os valores." in " ".join(" ".join(term.screen.display).split())
        capture(term, output, "configuracao-invalida-80x24")
        term.click("Diagnóstico da instalação")
        term.wait_for("Confira o conteúdo")
        capture(term, output, "diagnostico-instalacao")
    finally:
        term.close()
    assert config.read_bytes() == original and list(incomplete.iterdir()) == [config]
    print("PTY OK: cancelled setup and inspected an invalid TOML without changing the destination.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=Path("target/debug/elzevir"))
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--baseline", action="store_true")
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="elzevir-first-use-") as folder:
        exercise(args.binary.resolve(), Path(folder), args.output, args.baseline)
