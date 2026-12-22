# SPDX-License-Identifier: GPL-3.0-or-later
"""Acceptance of direct publishing against Pebble, the test authority of Let's Encrypt.

Everything runs on this computer: Pebble finds the names through its own test DNS server,
and nothing reaches the internet. The programs are not in the repository:

    go install github.com/letsencrypt/pebble/v2/cmd/pebble@latest
    go install github.com/letsencrypt/pebble/v2/cmd/pebble-challtestsrv@latest
    python3 e2e/publish-pebble.py /path/to/elzevir /folder/with/pebble
"""
import http.client
import json
import os
from pathlib import Path
import socket
import ssl
import subprocess
import sys
import tempfile
import time
import urllib.request

NAME = "biblioteca.example.org"


def free_ports(count):
    probes = [socket.socket() for _ in range(count)]
    for probe in probes:
        probe.bind(("127.0.0.1", 0))
    ports = [probe.getsockname()[1] for probe in probes]
    for probe in probes:
        probe.close()
    return ports


def wait_for(check, label, seconds=30):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        found = check()
        if found:
            return found
        time.sleep(0.2)
    raise TimeoutError(label)


def listening(port):
    with socket.socket() as probe:
        return probe.connect_ex(("127.0.0.1", port)) == 0


def certificate(folder, *names):
    """An authority for these addresses, which the library must trust explicitly."""
    names = names or ("localhost",)
    run = lambda *words: subprocess.run(
        ["openssl", *words], cwd=folder, check=True, capture_output=True
    )
    run("req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1", "-nodes",
        "-days", "2", "-subj", "/CN=Test authority",
        "-addext", "keyUsage=critical,keyCertSign,cRLSign", "-keyout", "ca.key", "-out", "ca.pem")
    run("req", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1", "-nodes",
        "-subj", f"/CN={names[0]}", "-keyout", "server.key", "-out", "server.csr")
    (folder / "server.ext").write_text(
        f"subjectAltName={','.join('DNS:' + name for name in names)}\n"
        "basicConstraints=CA:FALSE\n"
        "keyUsage=critical,digitalSignature\nextendedKeyUsage=serverAuth\n"
        "authorityKeyIdentifier=keyid\nsubjectKeyIdentifier=hash\n"
    )
    run("x509", "-req", "-in", "server.csr", "-CA", "ca.pem", "-CAkey", "ca.key",
        "-CAcreateserial", "-days", "2", "-extfile", "server.ext", "-out", "server.pem")


class Authority:
    """Pebble and its DNS server, for one length of validity."""

    def __init__(self, programs, folder, visits, validity):
        self.listen, self.manage, self.dns, self.dns_manage = free_ports(4)
        config = {"pebble": {
            "listenAddress": f"127.0.0.1:{self.listen}",
            "managementListenAddress": f"127.0.0.1:{self.manage}",
            "certificate": str(folder / "server.pem"),
            "privateKey": str(folder / "server.key"),
            "httpPort": 1, "tlsPort": visits, "ocspResponderURL": "",
            "externalAccountBindingRequired": False,
            "profiles": {"default": {"description": "test", "validityPeriod": validity}},
        }}
        path = folder / f"pebble-{self.listen}.json"
        path.write_text(json.dumps(config))
        log = open(folder / f"pebble-{self.listen}.log", "w")
        environment = {**os.environ, "PEBBLE_VA_NOSLEEP": "1", "PEBBLE_WFE_NONCEREJECT": "5"}
        self.running = [
            subprocess.Popen([programs / "pebble-challtestsrv", "-defaultIPv4", "",
                              "-defaultIPv6", "", "-dnsserver", f"127.0.0.1:{self.dns}",
                              "-http01", "", "-https01", "", "-tlsalpn01", "", "-doh", "",
                              "-management", f"127.0.0.1:{self.dns_manage}"],
                             stdout=log, stderr=log),
            subprocess.Popen([programs / "pebble", "-config", path, "-dnsserver",
                              f"127.0.0.1:{self.dns}"], stdout=log, stderr=log,
                             env=environment),
        ]
        self.directory = f"https://localhost:{self.listen}/dir"
        try:
            wait_for(lambda: listening(self.listen) and listening(self.dns_manage), "authority")
            trust = ssl.create_default_context(cafile=folder / "ca.pem")
            self.root = urllib.request.urlopen(
                f"https://localhost:{self.manage}/roots/0", context=trust).read().decode()
        except BaseException:
            self.close()
            raise

    def name_exists(self):
        body = json.dumps({"host": NAME, "addresses": ["127.0.0.1"]}).encode()
        urllib.request.urlopen(f"http://127.0.0.1:{self.dns_manage}/add-a", body).read()

    def close(self):
        for program in self.running:
            program.terminate()
            program.wait(10)


class Library:
    def __init__(self, elzevir, folder):
        self.elzevir, self.folder = elzevir, folder
        self.port = free_ports(1)[0]
        self.config = folder / "elzevir.toml"
        environment = {**os.environ, "ELZEVIR_ADMIN_PASSWORD": "fictional-password-1"}
        self.data = folder / "data"
        self.data.mkdir()
        self.config.write_text(
            f'[server]\ndata_dir = "data"\nlisten = "127.0.0.1:{self.port}"\n'
            "insecure_cookies = true\n"
        )
        self.environment = environment

    def start(self):
        self.log = open(self.folder / "server.log", "a")
        self.server = subprocess.Popen([self.elzevir, "serve", "--config", self.config],
                                       stdout=self.log, stderr=self.log, env=self.environment)
        wait_for(lambda: listening(self.port), "local server", 60)

    def stop(self):
        self.server.terminate()
        assert self.server.wait(40) == 0, "the server did not end in order"

    def publish(self, *words, refused=False):
        done = subprocess.run([self.elzevir, "publish", words[0], "--config", self.config,
                               *map(str, words[1:])], capture_output=True, text=True)
        if refused:
            assert done.returncode, done.stdout
            return done.stderr
        assert not done.returncode, done.stderr
        return json.loads(done.stdout)

    def state(self, *expected, seconds=30, **values):
        def reached():
            view = self.publish("status")
            matches = all(view[key] == value for key, value in values.items())
            return view if view["state"] in expected and matches else None
        try:
            return wait_for(reached, f"state {expected} {values}", seconds)
        except TimeoutError as error:
            raise TimeoutError(f"{error}; now {self.publish('status')}") from None


def visit(port, root, path="/", name=NAME, host=None, method="GET"):
    """One visit as a browser of the internet makes it: the certificate is checked."""
    trust = ssl.create_default_context(cadata=root)
    trust.set_alpn_protocols(["http/1.1"])
    with socket.create_connection(("127.0.0.1", port), 10) as plain:
        with trust.wrap_socket(plain, server_hostname=name) as tls:
            serial = tls.getpeercert()["serialNumber"]
            tls.sendall(f"{method} {path} HTTP/1.1\r\nHost: {host or name}\r\n"
                        "Connection: close\r\n\r\n".encode())
            answer = http.client.HTTPResponse(tls, method=method)
            answer.begin()
            return answer, answer.read().decode("utf-8", "replace"), serial


def main():
    elzevir, programs = Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve()
    with tempfile.TemporaryDirectory(prefix="elzevir-publish-") as temporary:
        folder = Path(temporary)
        certificate(folder)
        visits, wrong, short = free_ports(3)
        authority = Authority(programs, folder, visits, 90 * 86400)
        library = Library(elzevir, folder)
        library.start()
        servers = [authority]
        try:
            exercise(library, folder, authority, visits, wrong)
            brief = Authority(programs, folder, short, 72)
            servers.append(brief)
            renew(library, folder, brief, short)
            library.stop()
        except BaseException:
            for log in folder.glob("*.log"):
                print(f"--- {log.name}\n{log.read_text()[-3000:]}", file=sys.stderr)
            raise
        finally:
            for server in servers:
                server.close()
            if library.server.poll() is None:
                library.server.kill()


def exercise(library, folder, authority, visits, wrong):
    root = folder / "ca.pem"
    known = ("--authority", authority.directory, "--authority-root", root)
    assert library.publish("status")["state"] == "off", "a new library is not published"

    refusal = library.publish("start", "--name", NAME, refused=True)
    assert "--accept-terms" in refusal
    assert not (library.data / "publication.toml").exists()
    for bad in ("biblioteca", "192.0.2.7", "https://biblioteca.example.org", "*.example.org"):
        library.publish("start", "--name", bad, "--accept-terms", refused=True)
    assert library.publish("status")["state"] == "off"

    # The server looks the name up before it speaks to the real authority, so this one, in a
    # zone that never exists (RFC 6761), does not leave the computer's own resolver.
    library.publish("start", "--name", "library.invalid", "--port", visits, "--accept-terms")
    view = library.state("waiting", problem="name_not_found")
    assert view["next_attempt"], view
    assert not (library.data / "https/account.json").exists(), "no authority was asked"
    print("Name that does not exist: explained, with the next attempt.")

    authority.name_exists()
    library.publish("start", "--name", NAME, "--port", wrong, "--accept-terms", *known)
    # Pebble says "unauthorized" where Let's Encrypt says "connection"; the unit tests cover
    # each reason. What matters here is that the refusal arrives and can be tried again.
    library.state("waiting", problem="another_answer")
    first = library.publish("status")["next_attempt"]
    library.publish("retry")
    view = library.state("waiting", problem="another_answer")
    assert view["next_attempt"] > first, "each failure waits longer"
    print("Visit that does not arrive: explained, and tried again when asked.")

    with socket.socket() as other:
        other.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        other.bind(("0.0.0.0", visits))
        other.listen()
        library.publish("start", "--name", NAME, "--port", visits, "--accept-terms", *known)
        library.state("port_busy")
        assert listening(library.port), "the desk goes on"
    library.publish("retry")
    view = library.state("published")
    assert view["certificate_until"] and not view["staff"], view
    print("Port in use by another program: waits, then publishes.")

    answer, page, serial = visit(visits, authority.root)
    assert answer.status == 200 and "<html" in page
    for path in ("/equipe", "/equipe/login"):
        assert visit(visits, authority.root, path)[0].status == 404, path
    assert visit(visits, authority.root, host="outra.example.org")[0].status == 421
    try:
        visit(visits, authority.root, name="outra.example.org")
        raise AssertionError("another name received a certificate")
    except ssl.SSLError:
        pass
    print("Catalog answers with a valid certificate; the staff area and other names do not.")

    library.publish("start", "--name", NAME, "--port", visits, "--staff", "--accept-terms", *known)
    library.state("published", staff=True)
    answer, _, again = visit(visits, authority.root, "/equipe/login")
    assert answer.status == 200 and again == serial, "the same certificate serves"
    cookies = answer.headers.get_all("Set-Cookie")
    assert cookies and all("; Secure" in cookie for cookie in cookies), cookies
    local = http.client.HTTPConnection("127.0.0.1", library.port)
    local.request("GET", "/equipe/login", headers={"x-elzevir-encrypted": "1"})
    cookies = local.getresponse().headers.get_all("Set-Cookie")
    assert not any("Secure" in cookie for cookie in cookies), "the local address stays as it was"
    print("Staff area only when asked; its cookies travel only with encryption.")

    library.stop()
    assert not listening(visits)
    library.start()
    library.state("published")
    assert visit(visits, authority.root)[2] == serial, "a restart asks for nothing"
    for name in ("publication.toml", "https/certificate.json", "https/account.json"):
        assert (library.data / name).stat().st_mode & 0o077 == 0, name
    print("Restart: same certificate, private files.")

    assert library.publish("stop")["state"] == "off"
    wait_for(lambda: not listening(visits), "closed port")
    assert listening(library.port) and not (library.data / "publication.toml").exists()
    print("Stop: the port closes and the desk goes on.")


def renew(library, folder, authority, visits):
    authority.name_exists()
    library.publish("start", "--name", NAME, "--port", visits, "--accept-terms", "--authority",
                    authority.directory, "--authority-root", folder / "ca.pem")
    library.state("published")
    first = visit(visits, authority.root)[2]

    def renewed():
        serial = visit(visits, authority.root)[2]
        return serial != first
    wait_for(renewed, "renewal", 70)
    print("Renewal: the new certificate replaces the old one with no visit refused.")


if __name__ == "__main__":
    main()
