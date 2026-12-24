#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Exercise local policy editing against a live service and capture its terminal UI."""
import argparse
import hashlib
import json
import os
from datetime import datetime, timedelta, timezone
from pathlib import Path
from zoneinfo import ZoneInfo
import secrets
import subprocess
import tempfile

from capture_backups import wait_for
from capture_dashboard import Terminal, capture


def exercise_late_start(binary, output, root):
    """Block a real due backup, then recover without replaying the same day."""
    data = root / "library"
    config = root / "server.toml"
    env = dict(os.environ, HOME=str(root), TERM="xterm-256color", LC_ALL="C.UTF-8",
               XDG_DATA_HOME=str(root), XDG_CONFIG_HOME=str(root / "config"))

    def cli(*args, stdin=None):
        return subprocess.run([binary, *map(str, args)], input=stdin, capture_output=True,
                              check=True, timeout=20, env=env).stdout

    def operations(*args):
        return json.loads(cli("operations", "--data-dir", data, *args))

    def jobs():
        return operations("list")["jobs"]

    cli("init", "--config", config, "--data-dir", data, "--name", "Late startup",
        "--password-stdin", stdin=(secrets.token_urlsafe(24) + "\n").encode())
    # Keep the fixture away from midnight without adjusting the machine's clock.
    zone = "UTC" if datetime.now(timezone.utc).hour != 23 else "Pacific/Honolulu"
    tomorrow = datetime.now(ZoneInfo(zone)).date() + timedelta(days=1)
    (data / "operations.toml").write_text(
        f'keep = 7\n[daily]\nhour = 0\nminute = 0\ntime_zone = "{zone}"\n')
    folder = data / "backups"
    if folder.is_dir():
        folder.rename(root / "initial-backups")
    folder.write_bytes(b"unrelated operator file")
    for attempt in range(2):
        term = None
        server = subprocess.Popen([binary, "serve", "--config", config, "--listen", "127.0.0.1:0"],
                                  env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        try:
            wait_for(lambda: (data / "elzevir-runtime.json").exists(), "server started")
            wait_for(lambda: jobs() and jobs()[0]["state"] == "failed", "real backup failure")
            failure, = jobs()
            assert failure["task"]["type"] == "backup"
            term = Terminal(binary, ["panel", "--config", config, "--lang", "pt-BR"], env)
            term.size(80, 24)
            term.wait_for("No ar")
            term.send(b"4")
            term.click("Agendamentos", last=True)
            term.wait_for("Último pedido local · Falhou")
            # The next attempt takes the place of tomorrow's run until one succeeds.
            term.wait_for("Repete · ")
            assert not term.contains("Próxima ·")
            if attempt == 0:
                assert folder.read_bytes() == b"unrelated operator file"
                failed_id = failure["id"]
                capture(term, output, "agenda-falha-80x24")
            else:
                assert failure["id"] == failed_id
                manual = json.loads(cli("backup", "now", "--config", config))["id"]
                wait_for(lambda: jobs()[-1]["state"] == "completed", "manual recovery")
                assert [job["id"] for job in jobs()] == [failed_id, manual]
                cli("backup", "verify", "--input", folder / f"elzevir-{manual}.elzevir.zst")
                term.wait_for("Último pedido local · Concluído")
                term.wait_for(f"Próxima · {tomorrow:%d/%m/%Y} 00:00")
                capture(term, output, "agenda-recuperada-80x24")
                operations("policy", "--disable-daily", "--keep", "1")
                term.wait_for("Sem backup automático")
                assert not term.contains("Próxima ·")
                term.wait_for("Último pedido local · Concluído")
                term.wait_for("Cópias mantidas: 1")
                previous = folder / f"elzevir-{manual}.elzevir.zst"
                assert previous.is_file()
                unowned = folder / f"elzevir-{secrets.token_hex(16)}.elzevir.zst"
                unowned.write_bytes(b"not in the ownership catalog")
                newest = json.loads(cli("backup", "now", "--config", config))["id"]
                wait_for(lambda: jobs()[-1]["state"] == "completed", "retention after a new backup")
                assert [job["id"] for job in jobs()] == [failed_id, manual, newest]
                assert not previous.exists()
                assert unowned.read_bytes() == b"not in the ownership catalog"
                cli("backup", "verify", "--input", folder / f"elzevir-{newest}.elzevir.zst")
        finally:
            if term:
                term.close()
            if server.poll() is None:
                cli("stop", "--data-dir", data)
            server.wait(timeout=15)
        if attempt == 0:
            folder.rename(root / "preserved-file")
    assert (root / "preserved-file").read_bytes() == b"unrelated operator file"
    print("Late start, failure, restart, no duplicate, manual recovery, pause and retention OK.")


def exercise_existing_connection(program, root, data, config, cli, term, output):
    # A functioning disk alias represents an existing installation. Only its public
    # connection record is seeded. Every plan change below goes through the live daemon.
    remote = root / "arquivo-externo"
    remote.mkdir()
    (remote / "preservar.txt").write_bytes(b"existing file")
    identity = secrets.token_hex(16)
    conf = data / "secrets" / f"rclone-{identity}.conf"
    name = f"elzevir_{identity}"
    subprocess.run([program, "--config", conf, "config", "create", name, "alias", "remote", remote],
                   check=True, capture_output=True, timeout=15)
    listing = subprocess.run([program, "--config", conf, "lsf", name + ":"],
                             check=True, capture_output=True, timeout=15).stdout
    assert b"preservar.txt" in listing
    record = {"id": identity, "config_id": identity, "name": "Disco de arquivo",
              "provider": "alias", "ready": True, "parent": None}
    with (data / "cloud.json").open("x") as handle:
        json.dump({"connections": [record]}, handle)

    def plans():
        return json.loads(cli("cloud", "--config", config, "status"))["plans"]

    def jobs():
        return json.loads(cli("operations", "--data-dir", data, "list"))["jobs"]

    term.click("Nuvem", last=True)
    term.click("Usar o rclone")
    term.click("Planos")
    term.wait_for("Novo plano")
    wait_for(lambda: (term.read(0.2) or not term.contains("- Novo plano")), "ready connection observed")
    previous = [j["id"] for j in jobs()]
    term.size(80, 24)
    term.click("Novo plano")
    term.wait_for("Escolher conexão para o novo plano")
    capture(term, output, "plano-escolher-conexao-80x24")
    term.send(b"\x1b")
    term.wait_for("Novo plano")
    term.send(b"g")
    term.wait_for("Conexões prontas")
    term.mouse(35, (1, 1))
    for _ in range(8):
        term.send(b"\t")
        if term.contains("> Disco de arquivo"):
            break
    term.wait_for("> Disco de arquivo")
    term.send(b"\r")
    term.wait_for("Nome do plano")
    term.send(b"\x1b")
    assert not plans() and [j["id"] for j in jobs()] == previous
    term.click("Novo plano")
    term.click("Disco de arquivo")
    term.click("Nome do plano")
    term.send(b"Arquivo externo")
    term.click("Subpasta remota")
    term.send(b"\x7f" * len("Elzevir/backups") + b"Horizonte")
    term.click("Horário, ex.: 22:30")
    term.send(b"23:58")
    term.click("Fuso horário")
    term.send(b"\x7f" * 40 + b"Pacific/Honolulu")
    term.wait_for("Pacific/Honolulu")
    capture(term, output, "plano-novo-80x24")
    term.click("Salvar", last=True)
    wait_for(lambda: bool(plans()), "first plan saved by the service")
    plan = plans()[0]
    plan_id = plan["id"]
    assert (plan["name"], plan["connection"], plan["folder"], plan["keep"], plan["daily"]) == (
        "Arquivo externo", identity, "Horizonte", 7, "23:58 Pacific/Honolulu")
    term.size(160, 45)
    term.click("Agendamentos", last=True)
    term.wait_for("Arquivo externo")
    term.click("Arquivo externo")
    term.wait_for("Disco de arquivo / Horizonte")
    capture(term, output, "plano-selecionado")
    term.size(80, 24)
    term.wait_for("Editar plano")
    capture(term, output, "plano-selecionado-80x24")
    # Reproduce an installation upgraded from the old archive format.
    catalog = data / "cloud-plans.json"
    legacy = json.loads(catalog.read_bytes())
    legacy["plans"][0].pop("format")
    staged = data / "legacy-plans-fixture.json"
    staged.write_text(json.dumps(legacy))
    staged.replace(catalog)
    term.wait_for("Revisar agenda")
    term.click("Revisar agenda")
    term.wait_for("23:58")
    term.click("Cancelar", last=True)
    assert plans()[0]["daily"] is None
    assert plans()[0]["previous_daily"] == "23:58 Pacific/Honolulu"
    term.click("Revisar agenda")
    term.click("Salvar", last=True)
    wait_for(lambda: plans()[0]["daily"] == "23:58 Pacific/Honolulu", "original schedule explicitly approved")
    term.wait_for("Editar plano")
    term.click("Pausar")
    term.wait_for("só haverá execução manual")
    term.wait_for("Nome do plano")
    term.click("Cancelar", last=True)
    assert plans()[0]["daily"] == "23:58 Pacific/Honolulu"
    term.click("Pausar")
    term.click("Salvar", last=True)
    wait_for(lambda: plans()[0]["daily"] is None, "daily schedule paused")
    term.wait_for("Agendar")
    term.click("Agendar", last=True)
    term.click("Horário, ex.: 22:30")
    term.send(b"23:59")
    term.click("Fuso horário")
    term.send(b"\x7f" * 40 + b"Pacific/Honolulu")
    term.wait_for("Pacific/Honolulu")
    capture(term, output, "plano-edicao-80x24")
    term.size(160, 45)
    capture(term, output, "plano-edicao")
    term.click("Salvar", last=True)
    wait_for(lambda: plans()[0]["daily"] == "23:59 Pacific/Honolulu", "daily schedule resumed")
    assert [(p["id"], p["connection"], p["folder"]) for p in plans()] == [(plan_id, identity, "Horizonte")]
    term.wait_for("Editar plano")
    term.click("Editar plano")
    term.wait_for("Nome do plano")
    cli("cloud", "--config", config, "plan", "--id", plan_id, "--name", "Arquivo externo",
        "--connection", identity, "--folder", "Horizonte", "--keep", "12",
        "--time", "23:59", "--zone", "Pacific/Honolulu")
    wait_for(lambda: plans()[0]["keep"] == 12, "concurrent policy change committed")
    term.read(2)
    term.click("Confirmar", last=True)
    term.wait_for("O plano mudou")
    assert plans()[0]["keep"] == 12
    def reviewed_runs():
        return [j for j in jobs() if j["task"]["type"] == "cloud_backup"
                and j["task"].get("target", {}).get("plan") == plan_id]

    previous_runs = [j["id"] for j in reviewed_runs()]
    term.click("Revisar execução")
    term.wait_for("Executar agora o plano")
    term.click("Cancelar", last=True)
    assert [j["id"] for j in reviewed_runs()] == previous_runs
    term.click("Revisar execução")
    term.click("Confirmar", last=True)

    def finished_attempt():
        return next((j for j in reversed(reviewed_runs()) if j["id"] not in previous_runs
                     and j["state"] in ("completed", "failed")), None)

    wait_for(finished_attempt, "worker finished cloud backup")
    attempt = finished_attempt()
    assert attempt["task"]["target"] == {"plan": plan_id, "connection": identity, "folder": "Horizonte"}
    label = {"failed": "Falhou", "completed": "Concluído"}[attempt["state"]]
    term.wait_for("Última tentativa · " + label)
    term.wait_for("Solicitada em")
    assert not term.contains("O plano mudou")
    capture(term, output, "plano-ultima-tentativa")
    term.size(80, 24)
    term.wait_for("Solicitada em")
    if attempt["state"] == "failed":
        term.wait_for("cópia local disponível")
    term.wait_for("Revisar execução")
    capture(term, output, "plano-ultima-tentativa-80x24")
    term.size(80, 18)
    term.wait_for("Última tentativa · " + label)
    term.wait_for("Solicitada em")
    term.click("Revisar")
    term.wait_for("Executar agora o plano")
    term.send(b"\x1b")
    term.size(80, 24)
    archive = data / "backups" / f"elzevir-{attempt['id']}.elzevir.zst"
    cli("backup", "verify", "--input", archive)
    ledger = json.loads((data / "cloud-artifacts.json").read_bytes())
    entry, = [e for e in ledger["artifacts"] if e["id"] == attempt["id"] and e["plan"] == plan_id]
    assert entry["digest"] == hashlib.sha256(archive.read_bytes()).hexdigest()
    if attempt["state"] == "completed":
        assert entry["state"] == "verified"
        assert (remote / "Horizonte" / archive.name).read_bytes() == archive.read_bytes()
    else:
        assert entry["state"] == "unprobed", entry["state"]
        assert not (remote / "Horizonte" / archive.name).exists()
    print("Worker:", attempt["state"], "— remote:", entry["state"], "— local archive verified")
    assert (remote / "preservar.txt").read_bytes() == b"existing file"
    print("Cloud plan OK: cancel, pause, resume, destination preserved and stale edit refused.")


def exercise(binary, output, root, baseline, catalogue_program):
    env = dict(os.environ, XDG_DATA_HOME=str(root), XDG_CONFIG_HOME=str(root / "config"),
               TERM="xterm-256color", SSH_CONNECTION="localhost fixture", LC_ALL="C.UTF-8")
    for key in ("DISPLAY", "WAYLAND_DISPLAY", "NO_COLOR", "ELZEVIR_CONFIG", "ELZEVIR_DATA_DIR"):
        env.pop(key, None)
    data = root / "elzevir"
    config = data / "server.toml"

    def cli(*args, stdin=None):
        return subprocess.run([binary, *map(str, args)], input=stdin, capture_output=True,
                              check=True, timeout=15, env=env).stdout

    def state():
        return json.loads(cli("operations", "--data-dir", data, "list"))

    cli("init", "--name", "Biblioteca Horizonte", "--password-stdin",
        stdin=(secrets.token_urlsafe(24) + "\n").encode())
    server = subprocess.Popen([binary, "serve", "--config", config, "--listen", "127.0.0.1:0"],
                              env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    term = None
    try:
        wait_for(lambda: (data / "elzevir-runtime.json").exists(), "server started")
        initial = state()["policy"]
        term = Terminal(binary, ["panel", "--config", config, "--lang", "pt-BR"], env)
        term.size(160, 45)
        term.wait_for("No ar")
        term.send(b"4")
        term.click("Agendamentos", last=True)
        if baseline:
            term.wait_for("Cópias guardadas")
            capture(term, output, "antes-agendamentos")
            term.click("Cancelar", last=True)
            term.click("Nuvem")
            term.wait_for("Conexões")
            capture(term, output, "antes-nuvem")
            return
        term.wait_for("Nenhum plano do rclone")
        assert state()["policy"] == initial
        term.click("Editar agenda local")
        term.click("Cancelar", last=True)
        assert state()["policy"] == initial
        term.size(80, 24)
        term.click("Editar agenda local")
        term.click("Horário, ex.: 22:30")
        term.send(b"23:59")
        term.click("Fuso horário")
        term.send(b"\x7f" * 40 + b"America/Sao_Paulo")
        term.click("Salvar", last=True)
        wait_for(lambda: state()["policy"].get("daily") == {
            "hour": 23, "minute": 59, "time_zone": "America/Sao_Paulo"}, "policy committed")
        term.wait_for("23:59 America/Sao_Paulo")
        term.wait_for("Todos os dias")
        term.wait_for("Agenda de backup salva.")
        # The library closes on weekends. One day goes by mouse and the other by its key.
        term.click("Editar agenda local")
        term.click("[x] Dom")
        term.wait_for("[ ] Dom")
        term.send(b"6")
        term.wait_for("[ ] Sáb")
        capture(term, output, "agenda-dias-80x24")
        term.click("Salvar", last=True)
        weekdays = ["monday", "tuesday", "wednesday", "thursday", "friday"]
        wait_for(lambda: state()["policy"]["daily"].get("days") == weekdays, "days committed")
        term.wait_for("Seg a Sex")
        for width, height in ((80, 24), (100, 30), (120, 30), (160, 45), (180, 50), (200, 60)):
            term.size(width, height)
            assert term.contains("Editar agenda local") and term.contains("23:59 America/Sao_Paulo")
            if width in (80, 160):
                capture(term, output, f"agendamentos-{width}x{height}")
        term.send(b"\x1b")
        term.wait_for("Cópias locais recentes")
        term.click("Agendamentos", last=True)
        term.click("Nuvem", last=True)
        term.click("Usar o rclone")
        term.wait_for("Consultar provedores")
        term.size(160, 45)
        capture(term, output, "nuvem-160x45")
        term.click("Planos")
        term.wait_for("Novo plano")
        term.click("Na nuvem")
        term.wait_for("Revisar download")
        term.click("Conexões")
        term.size(80, 24)
        capture(term, output, "nuvem-80x24")
        jobs_before = len(state()["jobs"])
        term.click("Consultar provedores")
        term.wait_for("Atualizar provedores")
        term.click("Cancelar", last=True)
        assert len(state()["jobs"]) == jobs_before
        term.click("Consultar provedores")
        term.click("Confirmar", last=True)

        def discovery():
            return next((j for j in reversed(state()["jobs"])
                         if j["task"]["type"] == "configure_cloud"
                         and j["state"] in ("failed", "completed")), None)

        wait_for(discovery, "real provider discovery receipt")
        discovery_state = discovery()["state"]
        if discovery_state == "failed":
            term.click("Histórico", last=True)
            term.wait_for("Falhou")
            capture(term, output, "nuvem-falha-consulta")
        if catalogue_program and discovery_state == "failed":
            # Exercise reopening a previously cached public catalogue in this disposable institution.
            # The separate native-runner test covers actual discovery, configuration and file transfer.
            catalog = subprocess.run([catalogue_program, "--config", os.devnull, "config", "providers"],
                                     check=True, capture_output=True, timeout=15).stdout
            assert len(catalog) <= 4 * 1024 * 1024
            assert any(p["Name"] == "drive" for p in json.loads(catalog))
            (data / "cloud-providers.json").write_bytes(catalog)
            term.click("Conexões")
            wait_for(lambda: (term.read(0.2) or not term.contains("- Nova conexão")), "catalogue observed")
        if discovery_state == "completed" or catalogue_program:
            jobs_before = len(state()["jobs"])
            term.size(160, 45)
            term.click("Nova conexão")
            term.wait_for("Escolher provedor")
            term.send(b"Google Drive")
            term.wait_for("drive  ·  Google Drive")
            capture(term, output, "provedor-filtro")
            term.size(80, 24)
            capture(term, output, "provedor-filtro-80x24")
            term.click("drive  ·  Google Drive")
            term.wait_for("Configurar uma conexão")
            term.wait_for("drive")
            term.size(160, 45)
            capture(term, output, "provedor-revisao")
            term.click("Cancelar", last=True)
            assert len(state()["jobs"]) == jobs_before
        term.click("Agendamentos", last=True)
        if catalogue_program:
            exercise_existing_connection(catalogue_program, root, data, config, cli, term, output)
        cli("stop", "--data-dir", data)
        server.wait(timeout=10)
        term.wait_for("Agenda local indisponível")
        term.click("Editar agenda local")
        term.send(b"s")
        assert not term.contains("Cancelar")
        print("Cloud discovery:", discovery_state)
        print("PTY OK: policy read, cancelled, written by mouse, read back by IPC, six sizes and offline guard.")
    finally:
        if term is not None:
            term.close()
        if server.poll() is None:
            try:
                cli("stop", "--data-dir", data)
            finally:
                server.wait(timeout=10)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=Path("target/debug/elzevir"))
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--baseline", action="store_true")
    parser.add_argument("--catalogue-program", type=Path,
                        help="Use rclone's real public provider catalogue to exercise an existing cache.")
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    if not args.baseline:
        with tempfile.TemporaryDirectory(prefix="elzevir-late-") as tmp:
            exercise_late_start(args.binary.resolve(), args.output, Path(tmp))
    with tempfile.TemporaryDirectory(prefix="elzevir-agenda-") as tmp:
        exercise(args.binary.resolve(), args.output, Path(tmp), args.baseline, args.catalogue_program)
