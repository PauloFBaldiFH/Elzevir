# SPDX-License-Identifier: GPL-3.0-or-later
"""Acceptance of backups in a person's Google Drive, without Google.

A server written here stands for Google's accounts and Drive. Everything runs in a network of
its own, with no way out, where Google's names lead to that server. The person's browser is
also played here: it opens the link, allows Elzevir and follows the answer. Linux with user
namespaces, `openssl` and a user other than root are needed:

    python3 -B e2e/google-drive.py /path/to/elzevir [folder for screens]

The folder, outside the repository, receives pictures of the panel's screens. Without it
only the command line runs.
"""
import base64
import ctypes
import fcntl
import hashlib
import http.client
import http.server
import importlib.util
import json
import os
from pathlib import Path
import re
import socket
import ssl
import struct
import subprocess
import sys
import tempfile
import threading
from urllib.parse import parse_qs, urlencode, urlsplit

SPEC = importlib.util.spec_from_file_location(
    "publish_pebble", Path(__file__).with_name("publish-pebble.py"))
direct = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(direct)
wait_for = direct.wait_for

NAMES = ("accounts.google.com", "oauth2.googleapis.com", "www.googleapis.com")
SCOPE = "https://www.googleapis.com/auth/drive.file"
ACCOUNT = "biblioteca@example.org"
# The code that the person generates in their own account.
ID, SECRET = "1234567890-fictional.apps.googleusercontent.com", "GOCSPX-fictional"


class Google(http.server.BaseHTTPRequestHandler):
    """The accounts service and the part of Drive that Elzevir uses."""
    protocol_version = "HTTP/1.1"
    guard = threading.Lock()
    codes, lasting, passes, files = {}, set(), {}, {}
    full = False
    refuse = False
    off = False

    def do_GET(self):
        self.reply_to(b"")

    def do_POST(self):
        self.reply_to(self.rfile.read(int(self.headers.get("Content-Length", 0))))

    def reply_to(self, body):
        host, link = self.headers["Host"], urlsplit(self.path)
        asked = {name: values[0] for name, values in parse_qs(link.query).items()}
        with self.guard:
            if host == "accounts.google.com":
                return self.allow(asked)
            if host == "oauth2.googleapis.com" and link.path == "/token":
                return self.token({k: v[0] for k, v in parse_qs(body.decode()).items()})
            key = self.headers.get("Authorization", "").removeprefix("Bearer ")
            if host != "www.googleapis.com" or self.passes.get(key) not in self.lasting:
                return self.answer(401, {"error": {"code": 401}})
            self.drive(link.path, asked, body)

    def allow(self, asked):
        assert asked["client_id"] == ID, asked
        assert asked["response_type"] == "code" and asked["scope"] == SCOPE, asked
        assert asked["code_challenge_method"] == "S256" and asked["prompt"] == "consent", asked
        back = {"state": asked["state"]}
        if self.refuse:
            back["error"] = "access_denied"
        else:
            back["code"] = f"4/{os.urandom(16).hex()}"
            back["scope"] = SCOPE
            self.codes[back["code"]] = (asked["code_challenge"], asked["redirect_uri"])
        self.answer(302, None, {"Location": f"{asked['redirect_uri']}?{urlencode(back)}"})

    def token(self, asked):
        if (asked["client_id"], asked["client_secret"]) != (ID, SECRET):
            return self.answer(401, {"error": "invalid_client"})
        if asked["grant_type"] == "refresh_token":
            key = asked["refresh_token"]
        else:
            challenge, address = self.codes.pop(asked["code"])
            made = base64.urlsafe_b64encode(
                hashlib.sha256(asked["code_verifier"].encode()).digest()).decode().rstrip("=")
            assert (made, asked["redirect_uri"]) == (challenge, address)
            key = f"lasting-{os.urandom(8).hex()}"
            self.lasting.add(key)
        if key not in self.lasting:
            return self.answer(400, {"error": "invalid_grant"})
        access = f"access-{os.urandom(8).hex()}"
        self.passes[access] = key
        self.answer(200, {"access_token": access, "refresh_token": key, "expires_in": 3599,
                          "scope": SCOPE, "token_type": "Bearer"})

    def drive(self, path, asked, body):
        if self.off:
            return self.answer(403, {"error": {"code": 403, "status": "PERMISSION_DENIED",
                                               "errors": [{"reason": "accessNotConfigured"}]}})
        if path == "/drive/v3/about":
            return self.answer(200, {"user": {"emailAddress": ACCOUNT}})
        if path == "/drive/v3/files" and self.command == "GET":
            parent = re.search(r"'([^']+)' in parents", asked["q"])[1]
            name = re.search(r"name ?= ?'([^']+)'", asked["q"])
            return self.answer(200, {"files": [
                self.about(id) for id, file in self.files.items()
                if file["parent"] == parent and (not name or file["name"] == name[1])]})
        if path == "/drive/v3/files":
            asked = json.loads(body)
            return self.keep(asked, None)
        if path == "/upload/drive/v3/files":
            if self.full:
                return self.answer(403, {"error": {"code": 403, "errors": [
                    {"reason": "storageQuotaExceeded"}]}})
            limit = re.search(r"boundary=(\S+)", self.headers["Content-Type"])[1].encode()
            _, about, content, _ = body.split(b"--" + limit)
            strip = lambda part: part.split(b"\r\n\r\n", 1)[1].removesuffix(b"\r\n")
            return self.keep(json.loads(strip(about)), strip(content))
        file = self.files.get(path.removeprefix("/drive/v3/files/"))
        if not file or self.command != "GET":
            return self.answer(404, {"error": {"code": 404}})
        if asked.get("alt") == "media":
            return self.answer(200, file["content"])
        self.answer(200, self.about(path.rsplit("/", 1)[1]))

    def keep(self, asked, content):
        id = f"id{len(self.files)}"
        self.files[id] = {"name": asked["name"], "content": content,
                          "parent": asked.get("parents", ["root"])[0]}
        self.answer(200, self.about(id))

    def about(self, id):
        file = self.files[id]
        value = {"id": id, "name": file["name"], "parents": [file["parent"]],
                 "modifiedTime": "2026-12-22T12:00:00.000Z",
                 "mimeType": "application/vnd.google-apps.folder"}
        if file["content"] is not None:
            value |= {"mimeType": "application/octet-stream", "size": str(len(file["content"]))}
        return value

    def answer(self, status, value, headers=()):
        body = value if isinstance(value, bytes) else json.dumps(value).encode()
        self.send_response(status)
        for name, text in dict(headers).items():
            self.send_header(name, text)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass

    @classmethod
    def copies(cls):
        return [file for file in cls.files.values() if file["content"] is not None]


def report(*_):
    """A program that ends drops its connections. Anything else is a defect of this test."""
    if not isinstance(sys.exception(), ConnectionError):
        sys.excepthook(*sys.exc_info())


def browser(folder, link):
    """Opens the link and answers with the address that Google sends the browser to."""
    trust = ssl.create_default_context(cafile=folder / "ca.pem")
    link = urlsplit(link)
    connection = http.client.HTTPSConnection(link.netloc, timeout=10, context=trust)
    connection.request("GET", f"{link.path}?{link.query}")
    answer = connection.getresponse()
    assert answer.status == 302, answer.status
    return answer.getheader("Location")


def follow(address):
    """The last step of the same browser on this computer: the page of Elzevir."""
    link = urlsplit(address)
    connection = http.client.HTTPConnection(link.netloc, timeout=20)
    connection.request("GET", f"/?{link.query}", headers={"Accept-Language": "pt-BR"})
    answer = connection.getresponse()
    return answer.status, answer.read().decode()


class Terminal:
    """`elzevir storage google`, whose link and questions come by its output."""

    def __init__(self, storage, env, *words):
        self.running = subprocess.Popen([*storage, "google", *words], env=env, text=True,
                                        stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                        stderr=subprocess.STDOUT, bufsize=1)
        self.link = next(line.strip() for line in self.running.stdout
                         if line.startswith("https://"))

    def end(self):
        text = self.running.communicate(timeout=30)[0]
        return self.running.returncode, text


def command_line(binary, folder, env):
    data = folder / "library"
    storage = [binary, "storage", "--data-dir", data]
    subprocess.run([binary, "init", "--data-dir", data, "--name", "Biblioteca Horizonte",
                    "--password-stdin"], input=b"fictional-password\n", env=env, check=True,
                   stdout=subprocess.DEVNULL, cwd=folder)
    settings = data / "object-storage.json"
    key = folder / "client_secret.json"
    key.write_text(json.dumps({"installed": {"client_id": ID, "client_secret": SECRET}}))
    given = ("--key-file", key)

    def call(*args, check=True):
        return subprocess.run([*storage, *args], env=env, check=check, text=True,
                              capture_output=True, timeout=60)

    refused = call("google", check=False)
    assert refused.returncode and "overview/personal" in refused.stderr, refused.stderr
    Google.refuse = True
    asked = Terminal(storage, env, *given)
    status, page = follow(browser(folder, asked.link))
    assert status == 200 and "não foi autorizado" in page, page
    assert asked.end()[0] and not settings.exists(), "a refusal kept something"
    Google.refuse = False

    Google.off = True
    asked = Terminal(storage, env, *given)
    status, page = follow(browser(folder, asked.link))
    assert status == 200 and "Autorização recebida" in page, page
    page = next(line.strip() for line in asked.running.stdout if line.startswith("https://"))
    assert page.endswith("/drive.googleapis.com?project=1234567890"), page
    Google.off = False
    code, text = asked.end()
    assert code == 0 and ACCOUNT in text, text
    assert not Google.copies(), "the authorization sent something"

    small, large = folder / "small", folder / "large"
    small.write_bytes(os.urandom(100_000))
    large.write_bytes(os.urandom(20 * 1024 * 1024))
    for source, expected in ((small, 1), (large, 5)):
        for _ in range(2):  # The second time finds every object there.
            sent = call("put", source).stdout
            assert "Remote copy verified." in sent
            assert len(Google.copies()) == expected, len(Google.copies())
        digest = re.search(r"SHA-256: (\w+)", sent)[1]
        output = folder / f"{source.name}-recovered"
        call("get", digest, output)
        assert output.read_bytes() == source.read_bytes()
    folders = [file for file in Google.files.values() if file["content"] is None]
    assert [(file["name"], file["parent"]) for file in folders] == [("Elzevir", "root")], folders

    secret, = (data / "webdav-credentials").iterdir()
    assert not secret.stat().st_mode & 0o077
    [lasting] = Google.lasting
    for private in (lasting, SECRET):
        assert private not in settings.read_text() and private in secret.read_text()

    other = folder / "other"
    other.write_bytes(os.urandom(1000))
    Google.full = True
    refused = call("put", other, check=False)
    assert refused.returncode and "no free space" in refused.stderr, refused.stderr
    Google.full = False
    # The person withdraws the permission in their Google account and gives it again, now
    # from a browser on another computer: the address of the last page is pasted.
    Google.lasting.clear()
    refused = call("put", other, check=False)
    assert refused.returncode and "permissions" in refused.stderr, refused.stderr
    asked = Terminal(storage, env)
    address = browser(folder, asked.link)
    asked.running.stdin.write("http://127.0.0.1/?code=other\n" + address + "\n")
    asked.running.stdin.flush()
    code, text = asked.end()
    assert code == 0 and "not the address" in text, text
    call("put", other)
    assert len(Google.copies()) == 6
    print("Command line OK: refusal, Drive turned on during the wait, authorization, one object, three parts, repeated send, "
          "recovery, full account, permission withdrawn and given again from another computer.")


def panel(binary, folder, env, output):
    sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools" / "panel"))
    from capture_dashboard import Terminal as Screen, capture

    root = folder / "panel"
    env = dict(env, XDG_DATA_HOME=str(root), XDG_CONFIG_HOME=str(root / "config"), HOME=str(root),
               TERM="xterm-256color", LC_ALL="C.UTF-8", SSH_CONNECTION="PTY")
    for key in ("DISPLAY", "WAYLAND_DISPLAY", "NO_COLOR", "ELZEVIR_CONFIG", "ELZEVIR_DATA_DIR"):
        env.pop(key, None)
    data = root / "elzevir"
    config = data / "server.toml"
    subprocess.run([binary, "init", "--name", "Biblioteca Horizonte", "--password-stdin"],
                   input=b"fictional-password\n", env=env, check=True, stdout=subprocess.DEVNULL)
    server = subprocess.Popen([binary, "serve", "--config", config, "--listen", "127.0.0.1:0"],
                              env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    term = None
    settings = data / "object-storage.json"
    sent = lambda: [file["name"] for file in Google.copies()]

    def link():
        """The link as the person selects it on the screen."""
        lines = [re.sub(r"^.*?│ ?| *│.*$", "", line) for line in term.screen.display]
        first = next(i for i, line in enumerate(lines) if line.startswith("https://"))
        text = ""
        for line in lines[first:]:
            text += line.strip()
            if text.endswith("prompt=consent"):
                return text
        raise AssertionError(term.screen.display)

    def paste(text):
        term.send(b"\x1b[200~" + text.encode() + b"\x1b[201~")

    def ask(id=ID, secret=SECRET):
        """The code that the person generated, and the link that comes after it."""
        term.wait_for("Enviar também ao Drive")
        term.click("Confirmar", last=True)
        term.wait_for("Código da sua conta Google")
        term.wait_for("console.cloud.google.com/auth/overview/personal")
        if id:
            paste(id)
            term.send(b"\t")
            paste(secret)
            term.wait_for("*" * len(secret))
            assert not term.contains(secret), term.screen.display
        else:
            term.wait_for("já está guardado")
        capture(term, output, "drive-codigo-{}x{}".format(term.screen.columns, term.screen.lines))
        term.click("Continuar", last=True)
        term.wait_for("Autorizar o Google Drive")
        term.wait_for("prompt=consent")

    try:
        wait_for(lambda: (data / "elzevir-runtime.json").exists(), "server started")
        before = len(sent())
        term = Screen(binary, ["panel", "--config", config, "--lang", "pt-BR"], env)
        term.size(80, 24)
        term.wait_for("No ar")
        term.send(b"4")
        term.wait_for("Nuvem")
        term.click("Nuvem")
        term.wait_for("Nextcloud ou WebDAV")
        capture(term, output, "nuvem-80x24")
        term.click("Google Drive")
        term.wait_for("Enviar também ao Drive")
        capture(term, output, "drive-escolha-80x24")
        ask()
        for size in ((80, 18), (160, 50), (240, 70), (80, 24)):
            term.size(*size)
            term.wait_for("Enviar endereço")
            capture(term, output, "drive-link-{}x{}".format(*size))
        first = link()
        term.send(b"\x1b")
        term.wait_for("não foi autorizado")
        assert not settings.exists()
        capture(term, output, "drive-cancelado-80x24")
        print("Panel: the link at every size, and a closed window that ends the wait.")

        term.click("Google Drive")
        ask(secret="other")
        follow(browser(folder, link()))
        term.wait_for("O Google não reconheceu o código")
        assert not settings.exists()
        capture(term, output, "drive-codigo-errado-80x24")

        term.click("Google Drive")
        ask()
        second = link()
        assert first != second
        Google.off = True
        address = browser(folder, second)
        term.send(b"\x1b[200~" + address.replace("state=", "state=x").encode() + b"\x1b[201~\r")
        term.wait_for("Este não é o endereço")
        capture(term, output, "drive-endereco-errado-80x24")
        term.send(b"\x1b[200~" + address.encode() + b"\x1b[201~\r")
        term.wait_for("Ativar o Google Drive")
        capture(term, output, "drive-ativar-80x24")
        assert not settings.exists()
        Google.off = False
        term.wait_for("Google Drive autorizado. Agora defina a agenda")
        term.wait_for("Definir a agenda do backup")
        capture(term, output, "drive-autorizado-80x24")
        assert json.loads(settings.read_text())["copy_daily_backups"]
        assert len(sent()) == before, "the authorization sent something"
        print("Panel: wrong code explained; authorized from a browser on another computer, Drive "
              "turned on during the wait, daily copies included.")

        subprocess.run([binary, "backup", "now", "--config", config], env=env, check=True,
                       stdout=subprocess.DEVNULL)
        wait_for(lambda: list((data / "backups").glob("*.elzevir.zst")), "local backup")
        archive, = (data / "backups").glob("*.elzevir.zst")
        term.size(120, 36)
        term.click("Central de backups")
        term.wait_for("Backup verificado")
        term.click("Backup verificado", last=True)
        term.wait_for("Cópia remota · Sem recibo")
        term.click("Ver detalhes", last=True)
        term.wait_for("Copiar para pasta remota")
        Google.full = True
        term.click("Copiar para pasta remota", last=True)
        term.wait_for(ACCOUNT)
        capture(term, output, "drive-revisar-envio-120x36")
        term.click("Confirmar", last=True)
        term.wait_for("Cópia remota · Conta cheia")
        capture(term, output, "drive-cheio-120x36")
        Google.full = False
        term.click("Revisar e enviar de novo", last=True)
        term.wait_for(ACCOUNT)
        term.click("Confirmar", last=True)
        term.wait_for("Cópia remota · Verificado")
        capture(term, output, "drive-verificado-120x36")
        data_file, label = Google.copies()[-2:]
        assert data_file["content"] == archive.read_bytes()
        assert label["name"].startswith("elzevir-copy-v1.20"), label["name"]
        assert data_file["name"] in label["name"] and data_file["name"].encode() in label["content"]
        print("Panel: a full account explained, and the backup sent and verified.")

        term.click("Nuvem")
        term.wait_for("Cópias conferidas")
        term.wait_for("Verificado")
        capture(term, output, "drive-conexoes-120x36")
        for command, answer, kept in (("Parar de enviar", "O envio automático parou", False),
                                      ("Enviar sempre", "Todo backup automático agora", True)):
            term.click(command)
            term.click("Confirmar", last=True)
            term.wait_for(answer)
            assert json.loads(settings.read_text()).get("copy_daily_backups", False) == kept
        term.click("Trocar pasta", last=True)
        ask(id=None)
        status, page = follow(browser(folder, link()))
        assert status == 200 and "Autorização recebida" in page, page
        term.wait_for("Google Drive autorizado")
        assert not term.contains("prompt=consent")
        print("Panel: authorized again with the saved code, from a browser on this computer.")
    except BaseException:
        if term:
            print("\n".join(term.screen.display), file=sys.stderr)
        raise
    finally:
        if term:
            term.close()
        subprocess.run([binary, "stop", "--data-dir", data], env=env, check=True, timeout=20)
        server.wait(timeout=20)


def new_computer(binary, folder, env, output):
    """The computer of the library was lost. Another one starts empty, with the same account."""
    from capture_dashboard import Terminal as Screen, capture

    lost = folder / "panel" / "elzevir"
    archive, = (lost / "backups").glob("*.elzevir.zst")
    root = folder / "new"
    env = dict(env, XDG_DATA_HOME=str(root), XDG_CONFIG_HOME=str(root / "config"), HOME=str(root),
               TERM="xterm-256color", LC_ALL="C.UTF-8", SSH_CONNECTION="PTY")
    for key in ("DISPLAY", "WAYLAND_DISPLAY", "NO_COLOR", "ELZEVIR_CONFIG", "ELZEVIR_DATA_DIR"):
        env.pop(key, None)
    data = root / "elzevir"
    config = data / "server.toml"
    subprocess.run([binary, "init", "--name", "Biblioteca provisória", "--password-stdin"],
                   input=b"fictional-password\n", env=env, check=True, stdout=subprocess.DEVNULL)
    key = folder / "client_secret.json"
    asked = Terminal([binary, "storage", "--data-dir", data], env, "--key-file", key)
    kept, Google.files = Google.files, {}
    follow(browser(folder, asked.link))
    code, text = asked.end()
    assert code == 0, text
    server = subprocess.Popen([binary, "serve", "--config", config, "--listen", "127.0.0.1:0"],
                              env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    downloads = root / "Documentos"
    downloads.mkdir()
    term = None
    try:
        wait_for(lambda: (data / "elzevir-runtime.json").exists(), "server started")
        term = Screen(binary, ["panel", "--config", config, "--lang", "pt-BR"], env)
        term.size(80, 24)
        term.wait_for("No ar")
        term.send(b"4")
        term.wait_for("Restaurar dados")
        term.click("Restaurar dados")
        term.wait_for("Mostra os backups que estão lá")
        capture(term, output, "novo-antes-80x24")
        term.click("Procurar na pasta remota")
        term.wait_for("Nenhum backup aqui. Use o ID do computador antigo")
        capture(term, output, "novo-pasta-vazia-80x24")
        Google.files = kept
        term.click("Procurar na pasta remota")
        term.wait_for("Estes são os backups mais novos")
        term.wait_for("Recuperar cópia remota")
        capture(term, output, "novo-encontrado-80x24")
        term.size(120, 36)
        term.wait_for("Recuperar cópia remota")
        capture(term, output, "novo-encontrado-120x36")
        term.click("Recuperar cópia remota")
        term.wait_for("Escolha uma pasta existente")
        term.send(b"\x1b[200~" + os.fsencode(downloads) + b"\x1b[201~")
        term.wait_for(str(downloads))
        term.click("Confirmar", last=True)
        found = downloads / archive.name
        wait_for(lambda: term.read(0.1) or found.exists(), "backup recovered")
        assert found.read_bytes() == archive.read_bytes()
        term.wait_for("Validar arquivo recuperado")
        capture(term, output, "novo-recuperado-120x36")
        subprocess.run([binary, "stop", "--data-dir", data], env=env, check=True, timeout=20)
        server.wait(timeout=20)
        term.wait_for("Fora do ar")
        term.click("Escolher cópia")
        term.send(b"\x1b[200~" + os.fsencode(found) + b"\x1b[201~")
        term.wait_for("Arquivo regular legível")
        term.click("Validar cópia", last=True)
        term.wait_for("O serviço continuará parado.")
        term.click("Restaurar", last=True)
        term.click("Confirmar escolha", last=True)
        term.wait_for("Revise os ajustes, inicie em Serviço e confira o catálogo.")
        assert "Biblioteca Horizonte" in config.read_text()
        capture(term, output, "novo-restaurado-120x36")
        print("New computer: an empty folder explained, the backup of the lost computer found, "
              "recovered and restored.")
    except BaseException:
        if term:
            print("\n".join(term.screen.display), file=sys.stderr)
        raise
    finally:
        if term:
            term.close()
        if server.poll() is None:
            subprocess.run([binary, "stop", "--data-dir", data], env=env, check=True, timeout=20)
            server.wait(timeout=20)


def inside(binary, output):
    # A new network starts with everything down, this computer's own address included.
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as control:
        fcntl.ioctl(control, 0x8914, struct.pack("16sh", b"lo", 0x41).ljust(40, b"\0"))
    with tempfile.TemporaryDirectory(prefix="elzevir-google-") as temporary:
        folder = Path(temporary)
        (folder / "hosts").write_text(f"127.0.0.1 localhost {' '.join(NAMES)}\n")
        libc = ctypes.CDLL(None, use_errno=True)
        if libc.mount(os.fsencode(folder / "hosts"), b"/etc/hosts", None, 4096, None):
            raise OSError(ctypes.get_errno(), "Google's names were not redirected")
        direct.certificate(folder, *NAMES)
        trust = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        trust.load_cert_chain(folder / "server.pem", folder / "server.key")
        google = http.server.ThreadingHTTPServer(("127.0.0.1", 443), Google)
        google.handle_error = report
        google.socket = trust.wrap_socket(google.socket, server_side=True,
                                          do_handshake_on_connect=False)
        threading.Thread(target=google.serve_forever, daemon=True).start()
        # The authority of this test is the only one that Elzevir trusts here.
        env = dict(os.environ, SSL_CERT_FILE=str(folder / "ca.pem"))
        for name in ("SSL_CERT_DIR", "HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"):
            env.pop(name, None)
        command_line(binary, folder, env)
        if output:
            output.mkdir(parents=True, exist_ok=True)
            panel(binary, folder, env, output)
            new_computer(binary, folder, env, output)


if __name__ == "__main__":
    if sys.argv[1] == "--inside":
        inside(Path(sys.argv[2]), Path(sys.argv[3]) if len(sys.argv) > 3 else None)
    else:
        assert os.geteuid(), "run it as a user other than root, as the service does"
        os.execvp("unshare", ["unshare", "--user", "--map-current-user", "--keep-caps", "--mount",
                              "--net", "--", sys.executable, "-B", __file__, "--inside",
                              *(str(Path(word).resolve()) for word in sys.argv[1:3])])
