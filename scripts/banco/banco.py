"""Banco de descargas: Undaload contra qBittorrent, Transmission y aria2 con la misma red simulada.

Todo pasa en este Mac y en carpetas temporales; no toca los programas ni los datos de la persona. Cada
pasada comprueba la huella de lo bajado. Uso y resultados, en LEEME.md.
"""

import argparse
import atexit
import base64
import copy
import csv
import ctypes
import hashlib
import http.server
import json
import os
import random
import resource
import shutil
import signal
import socket
import statistics
import struct
import subprocess
import sys
import threading
import time
import urllib.parse
import urllib.request
from pathlib import Path

AQUI = Path(__file__).resolve().parent
MIB = 1 << 20
# Con lo que macOS abre una app.
ARCHIVOS_DE_UNA_APP = 256
PUERTOS = iter(range(21000, 29000))
# La huella de cada torrent de `lejos.py`.
HUELLAS = {}


# ---- Lo que gasta un proceso ---------------------------------------------------------------------

class Gasto(ctypes.Structure):
    """`rusage_info_v4` de macOS."""

    _fields_ = [("uuid", ctypes.c_uint8 * 16)] + [(n, ctypes.c_uint64) for n in (
        "usuario", "sistema", "despertares", "interrupciones", "paginas", "fija", "residente",
        "huella", "inicio", "fin", "h_usuario", "h_sistema", "h_despertares", "h_interrupciones",
        "h_paginas", "h_tiempo", "disco_leido", "disco_escrito", "q0", "q1", "q2", "q3", "q4", "q5",
        "q6", "facturado", "atendido", "logico_escrito", "huella_maxima", "instrucciones", "ciclos",
        "energia", "energia_ajena", "huella_intervalo", "ejecutable")]


_libproc = ctypes.CDLL("/usr/lib/libproc.dylib")


class _Base(ctypes.Structure):
    _fields_ = [("n", ctypes.c_uint32), ("d", ctypes.c_uint32)]


_b = _Base()
ctypes.CDLL(None).mach_timebase_info(ctypes.byref(_b))
A_SEGUNDOS = _b.n / _b.d / 1e9


def gasto(pid):
    g = Gasto()
    if _libproc.proc_pid_rusage(pid, 4, ctypes.byref(g)) != 0:
        raise OSError(f"sin datos de {pid}")
    return g


# ---- Piezas comunes ------------------------------------------------------------------------------

def puerto():
    for p in PUERTOS:
        with socket.socket() as s:
            try:
                s.bind(("127.0.0.1", p))
                return p
            except OSError:
                continue
    raise RuntimeError("sin puertos")


def como_una_app():
    resource.setrlimit(resource.RLIMIT_NOFILE, (ARCHIVOS_DE_UNA_APP, resource.getrlimit(resource.RLIMIT_NOFILE)[1]))


LANZADOS = []


@atexit.register
def no_dejar_nada():
    """Aunque se corte a medias."""
    for p in LANZADOS:
        if p.poll() is None:
            p.kill()


def lanzar(orden, app=False, **mas):
    p = subprocess.Popen(
        [str(o) for o in orden], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
        stderr=mas.pop("stderr", subprocess.DEVNULL), text=True,
        preexec_fn=como_una_app if app else None, **mas)
    LANZADOS.append(p)
    return p


def esperar_linea(p, empieza, tope=60):
    """La línea que empieza así; las demás se guardan en `p.lineas`."""
    fin = time.monotonic() + tope
    while time.monotonic() < fin:
        for linea in list(p.lineas):
            if linea.startswith(empieza):
                p.lineas.remove(linea)
                return linea
        if p.poll() is not None and not p.hilo.is_alive():
            raise RuntimeError(f"se cerró sin decir «{empieza}»: {p.lineas[-3:]}")
        time.sleep(0.005)
    raise TimeoutError(empieza)


def escuchar(p):
    p.lineas = []

    def leer():
        for linea in p.stdout:
            p.lineas.append(linea.rstrip("\n"))

    p.hilo = threading.Thread(target=leer, daemon=True)
    p.hilo.start()
    return p


def fuera_de_este_mac(*pids):
    """Los sitios en los que unos programas y sus hijos escuchan, o hablan por UDP, sin quedarse en este Mac."""
    familia, nuevos = set(pids), list(pids)
    while nuevos:
        hijos = subprocess.run(["/usr/bin/pgrep", "-P", ",".join(map(str, nuevos))], capture_output=True, text=True).stdout.split()
        nuevos = [int(h) for h in hijos if int(h) not in familia]
        familia.update(nuevos)
    x = subprocess.run(["/usr/sbin/lsof", "-nP", "-a", "-p", ",".join(map(str, familia)), "-iTCP", "-sTCP:LISTEN", "-iUDP", "-Fn"],
                       capture_output=True, text=True).stdout
    # «*:*» es un UDP sin puerto todavía.
    sitios = {l[1:].split("->")[0] for l in x.splitlines() if l.startswith("n")} - {"*:*"}
    return sorted(s for s in sitios if not s.startswith(("127.", "[::1]", "[::ffff:127.")))


def vigilar(p):
    """La red de la persona no se toca, y su cortafuegos no le pregunta nada: si uno sale, se acaba el banco.

    Mira también lo demás que haya lanzado el banco: servidores, semillas y la red.
    """
    if p.poll() is None and (sitios := fuera_de_este_mac(os.getpid())):
        acabar(p)
        sys.exit(f"{Path(p.args[0]).name} o su red escuchan fuera de este Mac ({', '.join(sitios)}): banco parado")


def terminar(cliente):
    """Lo cierra. Antes mira otra vez dónde escucha: los hay que no abren el puerto hasta tener algo que bajar."""
    vigilar(cliente.p)
    acabar(cliente.p)


def acabar(p, tope=10):
    if p.poll() is None:
        try:
            p.stdin.close()
        except OSError:
            pass
        try:
            p.wait(1)
        except subprocess.TimeoutExpired:
            p.terminate()
            try:
                p.wait(tope)
            except subprocess.TimeoutExpired:
                p.kill()
                p.wait()


def pedir(url, datos=None, cabeceras=None, tope=20):
    r = urllib.request.Request(url, data=datos, headers=cabeceras or {})
    with urllib.request.urlopen(r, timeout=tope) as f:
        return f.read()


def hasta(cierto, tope=120):
    """Hasta que pase, aunque al principio aún no conteste."""
    fin = time.monotonic() + tope
    while time.monotonic() < fin:
        try:
            if cierto():
                return
        except OSError:
            pass
        time.sleep(0.01)
    raise TimeoutError(f"más de {tope} s")


def clonar(de, a):
    """Copia sin gastar disco ni calentar uno más que otro."""
    subprocess.run(["cp", "-cR", str(de), str(a)], check=True)


def esperar_a_que_comparta(puerto, huella, piezas, proceso, tope=120):
    """Hasta que quien comparte dice que lo tiene todo: unos lo comprueban antes y otros no."""
    fin = time.monotonic() + tope
    while time.monotonic() < fin:
        if proceso.poll() is not None:
            raise RuntimeError("se ha cerrado antes de compartir")
        try:
            with socket.create_connection(("127.0.0.1", puerto), 1) as c:
                c.settimeout(1)
                c.sendall(b"\x13BitTorrent protocol" + bytes(8) + huella + b"-GL0000-" + os.urandom(6).hex().encode())
                f = c.makefile("rb")
                if len(f.read(68)) < 68:
                    raise OSError
                while True:
                    largo = int.from_bytes(f.read(4), "big")
                    m = f.read(largo) if largo else b""
                    if m[:1] == b"\x05":
                        if sum(x.bit_count() for x in m[1:]) >= piezas:
                            return
                        break
                    if m[:1] not in (b"", b"\x14", b"\x01"):
                        break
        except OSError:
            pass
        time.sleep(0.2)
    raise TimeoutError("no comparte")


class Rastreador:
    """Contesta a cada torrent con sus pares y nada más."""

    def __init__(self):
        self.pares = {}
        yo = self

        class H(http.server.BaseHTTPRequestHandler):
            def do_GET(self):
                q = urllib.parse.urlsplit(self.path).query
                crudo = next(x[10:] for x in q.split("&") if x.startswith("info_hash="))
                puertos = yo.pares.get(urllib.parse.unquote_to_bytes(crudo), [])
                p = b"".join(bytes([127, 0, 0, 1]) + struct.pack(">H", x) for x in puertos)
                cuerpo = b"d8:completei%de10:incompletei0e8:intervali60e5:peers%d:%se" % (len(puertos), len(p), p)
                self.send_response(200)
                self.send_header("Content-Length", str(len(cuerpo)))
                self.end_headers()
                self.wfile.write(cuerpo)

            def log_message(self, *a):
                pass

        self.servidor = http.server.ThreadingHTTPServer(("127.0.0.1", puerto()), H)
        self.url = f"http://127.0.0.1:{self.servidor.server_port}/announce"
        threading.Thread(target=self.servidor.serve_forever, daemon=True).start()


# ---- Contenido -----------------------------------------------------------------------------------

def escribir_azar(ruta, largo, semilla):
    if ruta.exists() and ruta.stat().st_size == largo:
        return
    ruta.parent.mkdir(parents=True, exist_ok=True)
    azar = random.Random(semilla)
    with open(ruta, "wb") as f:
        falta = largo
        while falta:
            n = min(falta, 8 * MIB)
            f.write(azar.randbytes(n))
            falta -= n


def huella(ruta):
    h = hashlib.sha256()
    with open(ruta, "rb", buffering=0) as f:
        while trozo := f.read(8 * MIB):
            h.update(trozo)
    return h.hexdigest()


def torrent_de(origen, destino, rastreador, pieza, privado=False):
    import libtorrent as lt
    fs = lt.file_storage()
    lt.add_files(fs, str(origen))
    c = lt.create_torrent(fs, pieza, lt.create_torrent.v1_only)
    c.add_tracker(rastreador)
    # Que no se digan unos a otros la dirección de verdad de quien comparte.
    c.set_priv(privado)
    lt.set_piece_hashes(c, str(origen.parent))
    destino.write_bytes(lt.bencode(c.generate()))
    return lt.torrent_info(str(destino)).info_hash().to_bytes()


# ---- Clientes ------------------------------------------------------------------------------------

class Undaload:
    autoridad = None

    def __init__(self, nombre, binario):
        self.nombre, self.binario = nombre, binario
        # «fija+ventana128»: a cada persona, siempre 128 trozos por delante en vez de según lo que dé.
        self.ventana = next((int(x[7:]) for x in nombre.split("+")[1:] if x.startswith("ventana")), None)

    def arrancar(self, base, pedido):
        salida = base / "bajado"
        salida.mkdir()
        p = {"clase": pedido["clase"], "salida": str(salida), "ver": bool(pedido.get("ver")),
             "torrents": [str(t) for t in pedido.get("torrents", [])],
             "direcciones": pedido.get("direcciones", []), "espejos": bool(pedido.get("espejos")), "ventana": self.ventana}
        self.autoridad = pedido.get("autoridad")
        self.lanzar(base, p)
        esperar_linea(self.p, "listo")
        return salida

    def compartir(self, base, pedido):
        p = {"clase": "subir", "salida": str(pedido["datos"]), "torrents": [str(t) for t in pedido["torrents"]],
             "primera_semilla": bool(pedido.get("primera_semilla")), "tope": pedido.get("tope")}
        self.lanzar(base, p)
        return int(esperar_linea(self.p, "listo", 120).split()[1])

    def reabrir(self, base, pedido):
        self.compartir(base, pedido)
        acabar(self.p)
        inicio = time.monotonic()
        self.lanzar(base, {"clase": "reabrir", "salida": str(pedido["datos"]), "cuantos": len(pedido["torrents"])})
        esperar_linea(self.p, "abiertos", 120)
        return time.monotonic() - inicio

    def lanzar(self, base, p):
        entorno = dict(os.environ, UNDALOAD_BANCO=json.dumps(p), UNDALOAD_SOLO_LOCAL="1")
        if self.autoridad:
            entorno["UNDALOAD_BANCO_AUTORIDAD"] = str(self.autoridad)
        self.p = escuchar(lanzar([self.binario, "--ignored", "--exact", "banco::banco", "--nocapture"], app=True,
                                 env=entorno, stderr=open(base / "errores.txt", "w")))

    def empezar(self):
        self.p.stdin.write("ya\n")
        self.p.stdin.flush()

    def hecho(self):
        if any(x.startswith("hecho") for x in self.p.lineas):
            return True
        if self.p.poll() is not None:
            raise RuntimeError("Undaload se ha cerrado")
        return False

    def dicho(self, que):
        return next((int(x.split()[1]) for x in self.p.lineas if x.startswith(que + " ")), None)


class Transmission:
    """No llama a nadie que esté en este Mac, pero atiende a quien le llama: aquí le llaman a él."""

    nombre = "Transmission"
    le_llaman = True

    def arrancar(self, base, pedido):
        salida = base / "bajado"
        salida.mkdir()
        self.abrir(base, pedido, salida)
        return salida

    def compartir(self, base, pedido):
        self.recibe = puerto()
        self.abrir(base, pedido, pedido["datos"])
        self.empezar()
        return self.recibe

    def abrir(self, base, pedido, salida):
        self.pedido = pedido
        self.rpc = puerto()
        conf = base / "conf"
        conf.mkdir()
        (conf / "settings.json").write_text(json.dumps({
            "pex-enabled": False, "dht-enabled": False, "lpd-enabled": False, "utp-enabled": False,
            "port-forwarding-enabled": False, "download-dir": str(salida), "rename-partial-files": False,
            "rpc-port": self.rpc, "rpc-bind-address": "127.0.0.1", "rpc-whitelist": "127.0.0.1",
            "peer-port": self.recibe, "bind-address-ipv4": "127.0.0.1", "bind-address-ipv6": "::1",
            "peer-limit-global": 2000, "peer-limit-per-torrent": 1000, "upload-slots-per-torrent": 1000,
            "speed-limit-up-enabled": bool(pedido.get("tope")), "speed-limit-up": (pedido.get("tope") or 0) // 1000,
            "blocklist-enabled": False}))
        self.p = escuchar(lanzar(["/opt/homebrew/bin/transmission-daemon", "-f", "-g", conf], app=True,
                                 stderr=open(base / "errores.txt", "w")))
        self.sesion = ""
        for _ in range(200):
            try:
                self.llamar("session-get", {"fields": ["version"]})
                break
            except OSError:
                time.sleep(0.05)

    def reabrir(self, base, pedido):
        def enteros():
            l = self.llamar("torrent-get", {"fields": ["leftUntilDone", "status"]})["torrents"]
            return sum(t["leftUntilDone"] == 0 and t["status"] == 6 for t in l) == len(pedido["torrents"])

        self.compartir(base, pedido)
        hasta(enteros)
        acabar(self.p, 60)
        inicio = time.monotonic()
        self.p = escuchar(lanzar(["/opt/homebrew/bin/transmission-daemon", "-f", "-g", base / "conf"], app=True))
        hasta(enteros)
        return time.monotonic() - inicio

    def llamar(self, metodo, argumentos):
        cuerpo = json.dumps({"method": metodo, "arguments": argumentos}).encode()
        for _ in range(2):
            try:
                r = json.loads(pedir(f"http://127.0.0.1:{self.rpc}/transmission/rpc", cuerpo,
                                     {"X-Transmission-Session-Id": self.sesion}))
                assert r["result"] == "success", r
                return r["arguments"]
            except urllib.error.HTTPError as e:
                if e.code != 409:
                    raise
                self.sesion = e.headers["X-Transmission-Session-Id"]
        raise OSError("sin sesión")

    def empezar(self):
        for t in self.pedido["torrents"]:
            a = {"metainfo": base64.b64encode(Path(t).read_bytes()).decode()}
            if self.pedido.get("ver"):
                a["sequential_download"] = True
            self.llamar("torrent-add", a)

    def hecho(self):
        l = self.llamar("torrent-get", {"fields": ["leftUntilDone", "metadataPercentComplete", "error", "errorString"]})["torrents"]
        for t in l:
            if t["error"] == 3:
                raise RuntimeError(t["errorString"])
        return len(l) == len(self.pedido["torrents"]) and all(t["leftUntilDone"] == 0 for t in l)


def _clave():
    sal = os.urandom(16)
    h = hashlib.pbkdf2_hmac("sha512", os.urandom(16).hex().encode(), sal, 100_000)
    return f"{base64.b64encode(sal).decode()}:{base64.b64encode(h).decode()}"


# Sin una contraseña puesta no abre su API, aunque desde este Mac no la pida.
CLAVE_QB = _clave()


class QBittorrent:
    nombre = "qBittorrent"

    def __init__(self, binario):
        self.binario = binario

    def arrancar(self, base, pedido):
        salida = base / "bajado"
        salida.mkdir()
        self.abrir(base, pedido, salida)
        return salida

    def compartir(self, base, pedido):
        self.abrir(base, pedido, pedido["datos"])
        self.empezar()
        return self.recibe

    def abrir(self, base, pedido, salida, red=("lo0", "127.0.0.1", "TCP")):
        interfaz, direccion, protocolo = red
        self.pedido, self.web, self.recibe = pedido, puerto(), puerto()
        conf = base / "perfil/qBittorrent/config"
        conf.mkdir(parents=True)
        (conf / "qBittorrent.ini").write_text(f"""[LegalNotice]
Accepted=true

[Preferences]
Advanced\\updateCheck=false
Connection\\ResolvePeerCountries=false
WebUI\\Enabled=true
WebUI\\Address=127.0.0.1
WebUI\\Port={self.web}
WebUI\\LocalHostAuth=false
WebUI\\Username=banco
WebUI\\Password_PBKDF2="@ByteArray({CLAVE_QB})"

[BitTorrent]
Session\\DHTEnabled=false
Session\\PeXEnabled=false
Session\\LSDEnabled=false
Session\\Interface={interfaz}
Session\\InterfaceName={interfaz}
Session\\InterfaceAddress={direccion}
Session\\MultiConnectionsPerIp=true
Session\\SSRFMitigation=false
Session\\BTProtocol={protocolo}
Session\\Port={self.recibe}
Session\\Encryption={int(pedido.get("cifrado") == "cifrado")}
Session\\MaxConnections=-1
Session\\MaxConnectionsPerTorrent=-1
Session\\MaxUploads=-1
Session\\MaxUploadsPerTorrent=-1
Session\\SendBufferWatermark=5120
Session\\SendBufferLowWatermark=512
Session\\SendBufferWatermarkFactor=250
Session\\GlobalUPSpeedLimit={(pedido.get("tope") or 0) // 1024}

[Network]
PortForwardingEnabled=false
""")
        self.lanzar(base)
        for _ in range(400):
            try:
                pedir(f"http://127.0.0.1:{self.web}/api/v2/app/version")
                break
            except OSError:
                time.sleep(0.05)
        self.salida = salida

    def lanzar(self, base):
        self.p = escuchar(lanzar([self.binario, f"--profile={base}/perfil"], app=True, env=dict(os.environ, HOME=str(base)),
                                 stderr=open(base / "errores.txt", "w")))

    def reabrir(self, base, pedido):
        def enteros():
            l = json.loads(pedir(f"http://127.0.0.1:{self.web}/api/v2/torrents/info"))
            bien = ("stalledUP", "uploading", "forcedUP", "queuedUP")
            return sum(t["progress"] == 1 and t["state"] in bien for t in l) == len(pedido["torrents"])

        self.compartir(base, pedido)
        hasta(enteros)
        # Guarda la lista cada poco, y al cerrarse.
        pedir(f"http://127.0.0.1:{self.web}/api/v2/app/shutdown", b"")
        self.p.wait(60)
        inicio = time.monotonic()
        self.lanzar(base)
        hasta(enteros)
        return time.monotonic() - inicio

    def super(self, huella):
        pedir(f"http://127.0.0.1:{self.web}/api/v2/torrents/setSuperSeeding", f"hashes={huella.hex()}&value=true".encode())

    def empezar(self):
        limite = "banco-de-descargas"
        for t in self.pedido["torrents"]:
            campos = {"savepath": str(self.salida)}
            if self.pedido.get("datos"):
                campos |= {"skip_checking": "true"}
            if self.pedido.get("ver"):
                campos |= {"sequentialDownload": "true", "firstLastPiecePrio": "true"}
            cuerpo = b"".join(
                f'--{limite}\r\nContent-Disposition: form-data; name="{k}"\r\n\r\n{v}\r\n'.encode() for k, v in campos.items())
            cuerpo += (f'--{limite}\r\nContent-Disposition: form-data; name="torrents"; filename="a.torrent"\r\n'
                       "Content-Type: application/x-bittorrent\r\n\r\n").encode() + Path(t).read_bytes()
            cuerpo += f"\r\n--{limite}--\r\n".encode()
            pedir(f"http://127.0.0.1:{self.web}/api/v2/torrents/add", cuerpo,
                  {"Content-Type": f"multipart/form-data; boundary={limite}"})

    def hecho(self):
        l = json.loads(pedir(f"http://127.0.0.1:{self.web}/api/v2/torrents/info"))
        for t in l:
            if t["state"] in ("error", "missingFiles"):
                raise RuntimeError(t["state"])
        return len(l) == len(self.pedido["torrents"]) and all(t["amount_left"] == 0 and t["size"] > 0 and t["progress"] == 1 for t in l)


class RTorrent:
    nombre = "rTorrent"

    def __init__(self, binario):
        self.binario = binario

    def compartir(self, base, pedido):
        p = puerto()
        (base / "sesion").mkdir()
        (base / "rt.rc").write_text("\n".join([
            "system.daemon.set = true", f"session.path.set = {base}/sesion", f"directory.default.set = {pedido['datos']}",
            f"network.listen.port.range.set = {p}-{p}", "network.listen.port.random.set = no", "network.bind_address.set = 127.0.0.1",
            "dht.mode.set = disable", "protocol.pex.set = no", "trackers.use_udp.set = no",
            "protocol.encryption.set = allow_incoming,prefer_plaintext",
            "throttle.max_uploads.set = 1000", "throttle.max_uploads.global.set = 1000", "throttle.max_peers.seed.set = 1000",
            "throttle.max_peers.normal.set = 1000", "network.send_buffer.size.set = 4M",
            f"throttle.global_up.max_rate.set_kb = {(pedido.get('tope') or 0) // 1024}",
            *(f"load.start = {t}" for t in pedido["torrents"]),
            *(["protocol.connection.seed.set = initial_seed"] if pedido.get("primera_semilla") else [])]) + "\n")
        # No abre con los 256 archivos que macOS da a una app; se usa desde una terminal, que da más.
        self.p = escuchar(lanzar([self.binario, "-n", "-o", f"import={base}/rt.rc"],
                                 stderr=open(base / "errores.txt", "w"), env=dict(os.environ, HOME=str(base), TERM="dumb")))
        return p


class Aria2:
    def __init__(self, nombre="aria2", mas=()):
        self.nombre, self.mas = nombre, mas

    def arrancar(self, base, pedido):
        salida = base / "bajado"
        salida.mkdir()
        self.pedido, self.rpc = pedido, puerto()
        orden = ["/opt/homebrew/bin/aria2c", "--no-conf", "--enable-rpc", f"--rpc-listen-port={self.rpc}", "--dir", salida,
                 "--enable-dht=false", "--enable-dht6=false", "--bt-enable-lpd=false", "--enable-peer-exchange=false",
                 "--interface=127.0.0.1", "--seed-time=0", f"--listen-port={puerto()}", "--quiet", *self.mas]
        if pedido.get("ver"):
            orden.append("--bt-prioritize-piece=head=4M,tail=1M")
        if pedido.get("autoridad"):
            orden.append(f"--ca-certificate={pedido['autoridad']}")
        self.p = escuchar(lanzar(orden, app=True, stderr=open(base / "errores.txt", "w")))
        for _ in range(200):
            try:
                self.llamar("aria2.getVersion", [])
                break
            except OSError:
                time.sleep(0.05)
        return salida

    def llamar(self, metodo, argumentos):
        cuerpo = json.dumps({"jsonrpc": "2.0", "id": 1, "method": metodo, "params": argumentos}).encode()
        return json.loads(pedir(f"http://127.0.0.1:{self.rpc}/jsonrpc", cuerpo))["result"]

    def empezar(self):
        for t in self.pedido.get("torrents", []):
            self.llamar("aria2.addTorrent", [base64.b64encode(Path(t).read_bytes()).decode()])
        todas = self.pedido.get("direcciones", [])
        for juntas in [todas] if self.pedido.get("espejos") else [[u] for u in todas]:
            self.llamar("aria2.addUri", [juntas])

    def hecho(self):
        n = len(self.pedido.get("torrents", [])) + (1 if self.pedido.get("espejos") else len(self.pedido.get("direcciones", [])))
        l = self.llamar("aria2.tellStopped", [0, 1000, ["status", "errorMessage"]])
        for t in l:
            if t["status"] == "error":
                raise RuntimeError(t.get("errorMessage", "error"))
        return sum(t["status"] == "complete" for t in l) == n


class Curl:
    """El de macOS. Solo baja por HTTP, y uno solo por una conexión."""

    nombre = "curl"

    def arrancar(self, base, pedido):
        salida = base / "bajado"
        salida.mkdir()
        orden = ["/usr/bin/curl", "-sS", "--fail", "--parallel", "--parallel-max", "50", "--remote-name-all", "--output-dir", str(salida)]
        if pedido.get("autoridad"):
            orden += ["--cacert", str(pedido["autoridad"])]
        todas = pedido["direcciones"]
        orden += todas[:1] if pedido.get("espejos") else todas
        # Espera la orden sin contar lo que tarda en abrirse, y luego es ya curl.
        self.p = escuchar(lanzar(["/bin/sh", "-c", 'read -r ya; exec "$@"', "sh", *orden], app=True,
                                 stderr=open(base / "errores.txt", "w")))
        return salida

    def empezar(self):
        self.p.stdin.write("ya\n")
        self.p.stdin.flush()

    def hecho(self):
        try:
            self.gastado = gasto(self.p.pid)
        except OSError:
            pass
        if self.p.poll() is None:
            return False
        if self.p.returncode:
            raise RuntimeError(f"curl acaba con {self.p.returncode}")
        return True


# ---- Casos ---------------------------------------------------------------------------------------

def par(bajada=0, retardo=0, atasco=0, cada=0, encendida=0, apagada=0, parte=None):
    return dict(bajada=bajada, retardo=retardo, atasco=atasco, cada=cada, encendida=encendida, apagada=apagada, parte=parte)


BT = ("undaload", "qb", "tr", "aria2")
CASOS = {
    # Un par sin límite: el techo de cada programa.
    "rapido": dict(archivos=[(2048 * MIB, "g.bin")], pieza=MIB, pares=[par()]),
    "rapido-en-claro": dict(archivos=[(2048 * MIB, "g.bin")], pieza=MIB, pares=[par()], cifrado="en claro"),
    "rapido-cifrado": dict(archivos=[(2048 * MIB, "g.bin")], pieza=MIB, pares=[par()], cifrado="cifrado"),
    "rapido-y-lentos": dict(archivos=[(200 * MIB, "g.bin")], pieza=MIB, pares=[par(20 * MIB)] + [par(200 * 1024)] * 16),
    "latencia": dict(archivos=[(400 * MIB, "g.bin")], pieza=MIB, pares=[par(100 * MIB, retardo=50)]),
    # A 300 ms, llenar la línea pide 15 MB por delante.
    "lejos": dict(archivos=[(400 * MIB, "g.bin")], pieza=MIB, pares=[par(50 * MIB, retardo=150)]),
    "de-todo": dict(archivos=[(400 * MIB, "g.bin")], pieza=MIB,
                    pares=[par(20 * MIB), par(20 * MIB, retardo=150)] + [par(200 * 1024, retardo=40)] * 8),
    "latencia-y-atascos": dict(archivos=[(200 * MIB, "g.bin")], pieza=MIB, pares=[par(50 * MIB, retardo=50, atasco=300, cada=8192)] * 3),
    "mil-archivos": dict(archivos=[(10_000 + (i * 7919) % 200_000, f"d{i // 100}/a{i}.bin") for i in range(1000)], pieza=256 * 1024, pares=[par()]),
    "cortes": dict(archivos=[(300 * MIB, "g.bin")], pieza=MIB, pares=[par(30 * MIB, encendida=6000, apagada=2000)]),
    "repartido": dict(archivos=[(200 * MIB, "g.bin")], pieza=MIB, pares=[par(5 * MIB, parte=0.35)] * 8 + [par(2 * MIB)]),
    "cincuenta": dict(archivos=[(10 * MIB, "g.bin")], veces=50, pieza=256 * 1024, pares=[par(100 * MIB)]),
    "ver": dict(archivos=[(300 * MIB, "g.bin")], pieza=MIB, pares=[par(5 * MIB)], ver=True),
    "enorme": dict(archivos=[(20 * 1024 * MIB, "g.bin")], pieza=8 * MIB, pares=[par()]),
    # Subida: cuántos bajan, la línea que comparten, a qué distancia, y cada cuánto se va y vuelve la mitad.
    "sube-uno": dict(archivos=[(2048 * MIB, "g.bin")], pieza=MIB, sube=dict(cuantos=1, segundos=60)),
    "sube-uno-lejos": dict(archivos=[(400 * MIB, "g.bin")], pieza=MIB, sube=dict(cuantos=1, segundos=60, linea=100 * MIB, retardo=50)),
    "sube-cien": dict(archivos=[(400 * MIB, "g.bin")], pieza=MIB, sube=dict(cuantos=100, segundos=10, linea=100 * MIB)),
    "sube-cien-lejos": dict(archivos=[(400 * MIB, "g.bin")], pieza=MIB, sube=dict(cuantos=100, segundos=10, linea=100 * MIB, retardo=50)),
    "sube-van-y-vienen": dict(archivos=[(400 * MIB, "g.bin")], pieza=MIB, sube=dict(cuantos=100, segundos=10, linea=100 * MIB, retardo=20, cada=1500)),
    "sube-cien-con-tope": dict(archivos=[(400 * MIB, "g.bin")], pieza=MIB, sube=dict(cuantos=100, segundos=10, tope=20_000_000, retardo=20)),
    # Un solo origen con 10 MB/s de línea y ocho que se lo pasan entre ellos: cuándo lo tiene el último.
    "siembra": dict(archivos=[(100 * MIB, "g.bin")], pieza=256 * 1024, siembra=dict(cuantos=8, linea=10 * MIB, subida=10 * MIB)),
    # Abrir el programa con mil torrents ya bajados.
    "arranque-mil": dict(archivos=[(40_000, "g.bin")], veces=1000, pieza=16 * 1024, arranque=True),
    # HTTP: caudal por conexión, total, retardo, qué petición va lenta y a cuánto, trozo máximo y peticiones a la vez.
    "web": dict(archivos=[(400 * MIB, "g.bin")], web=(20 * MIB, 0, 20, 0, 0, 0, 0)),
    "web-sin-limite": dict(archivos=[(2048 * MIB, "g.bin")], web=(0, 0, 0, 0, 0, 0, 0)),
    # Un archivo solo, de un servidor que no admite tantas conexiones, y de otro que al rato admite más.
    "web-uno-cuatro": dict(archivos=[(400 * MIB, "g.bin")], web=(10 * MIB, 0, 20, 0, 0, 0, 4)),
    "web-uno-dos-y-luego": dict(archivos=[(800 * MIB, "g.bin")], web=(10 * MIB, 100 * MIB, 20, 0, 0, 0, 2, 3000, 16, 1)),
    # Una conexión ya llena la línea: las demás solo molestan.
    "web-una-basta": dict(archivos=[(400 * MIB, "g.bin")], web=(0, 50 * MIB, 20, 0, 0, 0, 0)),
    "web-tramo-lento": dict(archivos=[(200 * MIB, "g.bin")], web=(10 * MIB, 0, 20, 3, 512 * 1024, 0, 0)),
    # Servidores que ponen su límite: con más de cuatro, o de diez, contestan 503.
    "web-cincuenta-cuatro": dict(archivos=[(10 * MIB, "g.bin")], veces=50, web=(5 * MIB, 100 * MIB, 20, 0, 0, 0, 4)),
    "web-cincuenta-diez": dict(archivos=[(10 * MIB, "g.bin")], veces=50, web=(5 * MIB, 100 * MIB, 20, 0, 0, 0, 10)),
    # Muchos muy pequeños y lejos: manda lo que cuesta cada petición.
    "web-doscientos": dict(archivos=[(300_000, "g.bin")], veces=200, web=(20 * MIB, 100 * MIB, 40, 0, 0, 0, 0)),
    # HTTPS con HTTP/2, a 80 y a 100 ms: retardo de ida y línea.
    "h2-doscientos": dict(archivos=[(300_000, "g.bin")], veces=200, web=None, h2=(40, 100 * MIB)),
    "h2-lejos": dict(archivos=[(400 * MIB, "g.bin")], web=None, h2=(50, 100 * MIB)),
    # Por debajo de lo que se parte: manda lo que quepa en una sola conexión.
    "h2-mediano": dict(archivos=[(31 * MIB, "g.bin")], web=None, h2=(50, 100 * MIB)),
    # El mismo archivo en tres sitios, cada uno con su línea; y con el segundo, que se apaga al segundo y medio.
    "espejos": dict(archivos=[(400 * MIB, "g.bin")], web=(0, 30 * MIB, 20, 0, 0, 0, 0), espejos=3),
    "espejo-que-se-apaga": dict(archivos=[(400 * MIB, "g.bin")], web=(0, 30 * MIB, 20, 0, 0, 0, 0), espejos=3, apaga=1.5),
    "web-cincuenta": dict(archivos=[(10 * MIB, "g.bin")], veces=50, web=(5 * MIB, 100 * MIB, 20, 0, 0, 0, 0)),
}


class Escenario:
    def __init__(self, nombre, taller, herramienta):
        self.nombre, self.c, self.taller, self.red = nombre, CASOS[nombre], taller, herramienta
        self.contenido = taller / "contenido" / nombre
        self.preparar()

    def preparar(self):
        c, self.torrents, self.huellas, self.obras = self.c, [], {}, []
        self.rastreador = Rastreador() if "pares" in c else None
        for v in range(c.get("veces", 1)):
            obra = f"obra{v:02}"
            for i, (largo, nombre) in enumerate(c["archivos"]):
                # Con un solo archivo el torrent es de ese archivo, sin carpeta.
                rel = f"{obra}/{nombre}" if len(c["archivos"]) > 1 else f"{obra}.bin"
                escribir_azar(self.contenido / rel, largo, v * 100_003 + i)
                self.huellas[rel] = None
            self.obras.append(obra if len(c["archivos"]) > 1 else f"{obra}.bin")
        guardadas = self.contenido / "huellas.json"
        if guardadas.exists():
            self.huellas = json.loads(guardadas.read_text())
        else:
            self.huellas = {r: huella(self.contenido / r) for r in self.huellas}
            guardadas.write_text(json.dumps(self.huellas))
        if {"sube", "siembra", "arranque"} & c.keys():
            import libtorrent as lt
            for obra in self.obras:
                t = self.contenido / f"{obra}.torrent"
                self.huella = torrent_de(self.contenido / obra, t, "http://127.0.0.1:1/announce", c["pieza"], "siembra" in c)
                self.piezas = lt.torrent_info(str(t)).num_pieces()
                self.torrents.append(t)
        self.puertos = [puerto() for _ in c.get("pares", [])]
        if self.rastreador:
            for obra in self.obras:
                t = self.contenido / f"{obra}.torrent"
                h = torrent_de(self.contenido / obra, t, self.rastreador.url, c["pieza"])
                self.rastreador.pares[h] = self.puertos
                self.torrents.append(t)

    def abrir(self, base, cliente):
        """La red y quienes comparten, nuevos en cada pasada."""
        c, self.procesos = self.c, []
        if "h2" in c:
            return self.abrir_h2(base, *c["h2"])
        if "web" in c:
            sitios = [puerto() for _ in range(c.get("espejos", 1))]
            self.procesos = [escuchar(lanzar([self.red, "web", p, self.contenido, *c["web"]])) for p in sitios]
            for r in self.procesos:
                esperar_linea(r, "listo")
            self.puente = self.procesos[0]
            return dict(clase="directas", espejos="espejos" in c,
                        direcciones=[f"http://127.0.0.1:{p}/{o}" for p in sitios for o in self.obras])
        internos = [puerto() for _ in c["pares"]]
        revés = getattr(cliente, "le_llaman", False)
        if revés:
            cliente.recibe = puerto()
        orden = base / "semillas.json"
        orden.write_text(json.dumps({"cifrado": c.get("cifrado"), "pares": [
            dict(puerto=p, torrents=[str(t) for t in self.torrents], carpeta=str(self.contenido), parte=x["parte"], semilla=i + 1,
                 llamar=fuera if revés else None)
            for i, (p, fuera, x) in enumerate(zip(internos, self.puertos, c["pares"]))]}))
        s = escuchar(lanzar([sys.executable, "-I", AQUI / "semillas.py", orden], stderr=open(base / "semillas.txt", "w")))
        esperar_linea(s, "listo", 300)
        args = []
        for fuera, dentro, x in zip(self.puertos, internos, c["pares"]):
            args += [fuera, cliente.recibe if revés else dentro, x["bajada"], x["retardo"], x["atasco"], x["cada"], x["encendida"], x["apagada"], int(revés)]
        r = escuchar(lanzar([self.red, "puente", 0, *args]))
        esperar_linea(r, "listo")
        self.procesos, self.puente = [r, s], r
        return dict(clase="torrents", torrents=self.torrents, ver=c.get("ver"))

    def abrir_h2(self, base, retardo, linea):
        dentro, fuera = puerto(), puerto()
        (base / "Caddyfile").write_text(f"""{{
    admin off
    skip_install_trust
    auto_https disable_redirects
    storage file_system {base}/caddy
    servers {{
        protocols h1 h2
    }}
}}
https://127.0.0.1:{fuera} {{
    bind 127.0.0.1
    tls internal
    root * {self.contenido}
    file_server
}}
""".replace(f"127.0.0.1:{fuera} {{", f"127.0.0.1:{dentro} {{"))
        servidor = escuchar(lanzar([self.red.parent / "caddy/bin/caddy", "run", "--config", base / "Caddyfile", "--adapter", "caddyfile"],
                                   stderr=open(base / "caddy.txt", "w"), env=dict(os.environ, HOME=str(base))))
        autoridad = base / "caddy/pki/authorities/local/root.crt"
        r = escuchar(lanzar([self.red, "puente", 0, fuera, dentro, linea, retardo, 0, 0, 0, 0, 0]))
        self.procesos, self.puente = [r, servidor], r
        esperar_linea(r, "listo")

        def contesta():
            with socket.create_connection(("127.0.0.1", dentro), 1):
                return autoridad.exists()

        hasta(contesta, 20)
        time.sleep(0.5)
        return dict(clase="directas", autoridad=autoridad, direcciones=[f"https://127.0.0.1:{fuera}/{o}" for o in self.obras])

    def ya(self):
        """Quien comparte puede empezar a llamar."""
        if "web" in self.c:
            if "apaga" in self.c:
                threading.Timer(self.c["apaga"], self.procesos[1].kill).start()
            return
        if len(self.procesos) > 1:
            self.procesos[1].stdin.write("ya\n")
            self.procesos[1].stdin.flush()

    def cerrar(self):
        lineas = []
        for red in self.procesos if self.c.get("web") else [self.puente]:
            red.stdin.close()
            red.wait(10)
            red.hilo.join(2)
            lineas += red.lineas
        totales = [x.split() for x in lineas if x.startswith("total")]
        primeros = [int(x.split()[2]) for x in lineas if x.startswith("primero")]
        for p in self.procesos:
            acabar(p)
        return totales, min(primeros, default=None)

    def comprobar(self, salida):
        for rel, h in self.huellas.items():
            assert huella(salida / rel) == h, f"{rel} no es igual"


def se_ve(salida, esc, principio=4 * MIB, final=MIB):
    """¿Están ya en el disco el principio y el final?"""
    rel = esc.obras[0]
    original = esc.contenido / rel
    try:
        with open(salida / rel, "rb", buffering=0) as a, open(original, "rb", buffering=0) as b:
            largo = original.stat().st_size
            for desde, n in ((0, principio), (largo - final, final)):
                if os.pread(a.fileno(), n, desde) != os.pread(b.fileno(), n, desde):
                    return False
            return True
    except OSError:
        return False


def pasada(esc, cliente, taller, tope):
    base = taller / "pasada"
    shutil.rmtree(base, ignore_errors=True)
    base.mkdir()
    pedido = esc.abrir(base, cliente) | {"cifrado": esc.c.get("cifrado")}
    fila = dict(caso=esc.nombre, cliente=cliente.nombre, carga=round(os.getloadavg()[0], 1))
    try:
        salida = cliente.arrancar(base, pedido)
        vigilar(cliente.p)
        time.sleep(0.3)
        pid = cliente.p.pid
        antes = gasto(pid)
        epoca, inicio = time.time() * 1000, time.monotonic()
        cliente.empezar()
        esc.ya()
        ver = None
        while True:
            va = time.monotonic() - inicio
            if esc.c.get("ver"):
                propio = cliente.dicho("ver") if isinstance(cliente, Undaload) else None
                if propio is not None or (not isinstance(cliente, Undaload) and se_ve(salida, esc)):
                    ver = propio / 1000 if propio is not None else va
                    break
            elif cliente.hecho():
                break
            if va > tope:
                raise TimeoutError(f"más de {tope} s")
            time.sleep(0.02 if va < 5 else 0.05)
        segundos = ver if ver is not None else time.monotonic() - inicio
        g = getattr(cliente, "gastado", None) or gasto(pid)
        if isinstance(cliente, Undaload) and ver is not None:
            for _ in range(600):
                if cliente.dicho("salto") is not None:
                    fila["salto"] = cliente.dicho("salto") / 1000
                    break
                time.sleep(0.05)
        fila |= dict(segundos=round(segundos, 3),
                     cpu=round((g.usuario + g.sistema - antes.usuario - antes.sistema) * A_SEGUNDOS, 2),
                     memoria=round(g.huella_maxima / MIB), disco=round((g.disco_escrito - antes.disco_escrito) / MIB))
        terminar(cliente)
        totales, primero = esc.cerrar()
        if primero:
            fila["primero"] = round((primero - epoca) / 1000, 3)
        if rechazadas := [x for x in esc.puente.lineas if x.startswith("rechazadas")]:
            fila["rechazadas"] = int(rechazadas[0].split()[1])
        fila["red"] = round(sum(int(t[2]) for t in totales) / MIB)
        fila["pares"] = sum(int(t[3]) > 0 for t in totales)
        fila["conexiones"] = sum(int(t[3]) for t in totales)
        if not esc.c.get("ver"):
            esc.comprobar(salida)
        fila["bien"] = "sí"
    except (AssertionError, RuntimeError, TimeoutError, OSError) as e:
        fila["bien"] = f"no: {e}"[:160]
        if hasattr(cliente, "p"):
            terminar(cliente)
        for p in esc.procesos:
            acabar(p)
    shutil.rmtree(base, ignore_errors=True)
    return fila


def pasada_de_subida(esc, cliente, taller, tope):
    """Cuánto da, si lo reparte por igual y lo que se espera al primer trozo. Quienes bajan no tocan el disco."""
    base = taller / "pasada"
    shutil.rmtree(base, ignore_errors=True)
    base.mkdir()
    c = esc.c["sube"]
    fila = dict(caso=esc.nombre, cliente=cliente.nombre, carga=round(os.getloadavg()[0], 1))
    procesos = []
    try:
        datos = base / "datos"
        datos.mkdir()
        clonar(esc.contenido / esc.obras[0], datos)
        pedido = dict(datos=datos, torrents=esc.torrents, tope=c.get("tope"))
        fuera = cliente.compartir(base, pedido)
        esperar_a_que_comparta(fuera, esc.huella, esc.piezas, cliente.p)
        if c.get("linea") or c.get("retardo"):
            entrada = puerto()
            red = escuchar(lanzar([esc.red, "puente", 0, entrada, fuera, c.get("linea", 0), c.get("retardo", 0), 0, 0, 0, 0, 0]))
            procesos.append(red)
            esperar_linea(red, "listo")
            fuera = entrada
        g = escuchar(lanzar([esc.red, "gloton", 512 if c["cuantos"] == 1 else 128, c["segundos"], esc.contenido / esc.obras[0],
                             esc.huella.hex(), esc.c["pieza"], c.get("cada", 0), *[fuera] * c["cuantos"]]))
        procesos.append(g)
        esperar_linea(g, "listo")
        time.sleep(0.5)
        antes = gasto(cliente.p.pid)
        g.stdin.write("ya\n")
        g.stdin.flush()
        hecho = esperar_linea(g, "hecho", c["segundos"] + 30).split()
        d = gasto(cliente.p.pid)
        g.hilo.join(2)
        suyos = [[int(n) for n in x.split()[2:]] for x in g.lineas if x.startswith("bajado")]
        bytes_, primeros = [x[0] for x in suyos], sorted(x[1] if x[1] >= 0 else c["segundos"] * 1000 for x in suyos)
        segundos = max(x[2] for x in suyos) / 1000
        # Lo que da desde que empieza: lo que se tarda en empezar se cuenta aparte.
        dando = max(segundos - primeros[0] / 1000, 0.001)
        assert int(hecho[2]) == c["cuantos"] == len(suyos), "ha llegado otra cosa"
        assert sum(bytes_), "no ha dado nada"
        fila |= dict(segundos=round(segundos, 3), caudal=round(sum(bytes_) / dando / 1e6, 1),
                     # Índice de Jain: 1, todos lo mismo; 1/n, uno se lo lleva todo.
                     justicia=round(sum(bytes_) ** 2 / (len(bytes_) * sum(b * b for b in bytes_)), 3),
                     peor=round(min(bytes_) / max(statistics.median(bytes_), 1), 2),
                     primero=primeros[len(primeros) // 2] / 1000, primero95=primeros[int(len(primeros) * 0.95)] / 1000,
                     cpu=round((d.usuario + d.sistema - antes.usuario - antes.sistema) * A_SEGUNDOS, 2),
                     memoria=round(d.huella_maxima / MIB), red=round(sum(bytes_) / MIB), bien="sí")
    except (AssertionError, RuntimeError, TimeoutError, OSError) as e:
        fila["bien"] = f"no: {e}"[:160]
    if hasattr(cliente, "p"):
        terminar(cliente)
    for p in procesos:
        acabar(p)
    shutil.rmtree(base, ignore_errors=True)
    return fila


def pasada_de_siembra(esc, cliente, taller, tope):
    """Cuánto tardan en tenerlo todos los que bajan de un solo origen, y cuántas veces lo ha tenido que dar."""
    base = taller / "pasada"
    shutil.rmtree(base, ignore_errors=True)
    base.mkdir()
    c = esc.c["siembra"]
    fila = dict(caso=esc.nombre, cliente=cliente.nombre, carga=round(os.getloadavg()[0], 1))
    procesos = []
    try:
        datos = base / "datos"
        datos.mkdir()
        clonar(esc.contenido / esc.obras[0], datos)
        primera = getattr(cliente, "primera", False)
        fuera = cliente.compartir(base, dict(datos=datos, torrents=esc.torrents, primera_semilla=primera))
        if primera and isinstance(cliente, QBittorrent):
            hasta(lambda: json.loads(pedir(f"http://127.0.0.1:{cliente.web}/api/v2/torrents/info")))
            cliente.super(esc.huella)
            time.sleep(1)
        elif primera:
            # Así no dice que lo tiene todo: no hay cómo preguntárselo.
            time.sleep(3)
        else:
            esperar_a_que_comparta(fuera, esc.huella, esc.piezas, cliente.p)
        entrada = puerto()
        red = escuchar(lanzar([esc.red, "puente", 0, entrada, fuera, c["linea"], 5, 0, 0, 0, 0, 0]))
        procesos.append(red)
        esperar_linea(red, "listo")
        orden = base / "enjambre.json"
        orden.write_text(json.dumps(dict(torrent=str(esc.torrents[0]), origen=entrada, carpeta=str(base / "bajan"),
                                         cuantos=c["cuantos"], subida=c["subida"])))
        e = escuchar(lanzar([sys.executable, "-I", AQUI / "enjambre.py", orden], stderr=open(base / "enjambre.txt", "w")))
        procesos.append(e)
        esperar_linea(e, "listo")
        e.stdin.write("ya\n")
        e.stdin.flush()
        _, antes, ultimo = esperar_linea(e, "hecho", tope).split()
        red.stdin.close()
        red.wait(10)
        red.hilo.join(2)
        dado = next(int(x.split()[2]) for x in red.lineas if x.startswith("total"))
        fila |= dict(segundos=int(ultimo) / 1000, primero=int(antes) / 1000, veces=round(dado / sum(n for n, _ in esc.c["archivos"]), 2),
                     red=round(dado / MIB))
        for i in range(c["cuantos"]):
            esc.comprobar(base / "bajan" / str(i))
        fila["bien"] = "sí"
    except (AssertionError, RuntimeError, TimeoutError, OSError) as e:
        fila["bien"] = f"no: {e}"[:160]
    if hasattr(cliente, "p"):
        terminar(cliente)
    for p in procesos:
        acabar(p)
    shutil.rmtree(base, ignore_errors=True)
    return fila


def pasada_de_arranque(esc, cliente, taller, tope):
    """Lo que tarda en abrirse con todo lo que ya tenía, listo para compartir."""
    base = taller / "pasada"
    shutil.rmtree(base, ignore_errors=True)
    base.mkdir()
    fila = dict(caso=esc.nombre, cliente=cliente.nombre, carga=round(os.getloadavg()[0], 1))
    try:
        datos = base / "datos"
        datos.mkdir()
        for obra in esc.obras:
            shutil.copy(esc.contenido / obra, datos)
        fila["segundos"] = round(cliente.reabrir(base, dict(datos=datos, torrents=esc.torrents)), 3)
        g = gasto(cliente.p.pid)
        fila |= dict(cpu=round((g.usuario + g.sistema) * A_SEGUNDOS, 2), memoria=round(g.huella_maxima / MIB), bien="sí")
    except (AssertionError, RuntimeError, TimeoutError, OSError, subprocess.TimeoutExpired) as e:
        fila["bien"] = f"no: {e}"[:160]
    if hasattr(cliente, "p"):
        terminar(cliente)
    shutil.rmtree(base, ignore_errors=True)
    return fila


CAMPOS = ["caso", "cliente", "veces", "pasada", "caudal", "justicia", "peor", "primero95", "rechazadas", "conexiones", "segundos", "primero", "salto", "cpu", "memoria", "disco", "red", "pares", "carga", "bien"]


def primera_semilla(cliente):
    otro = copy.copy(cliente)
    otro.nombre, otro.primera = f"{cliente.nombre}, única semilla", True
    return otro


def tomar_turno(turno, minutos):
    fd = os.open(turno, os.O_CREAT | os.O_EXCL | os.O_WRONLY)
    os.write(fd, f"banco de descargas, {os.getpid()}, {minutos} min\n".encode())
    os.close(fd)
    atexit.register(lambda: turno.unlink(missing_ok=True))


def resumen(ruta):
    filas = list(csv.DictReader(open(ruta)))
    for caso in dict.fromkeys(f["caso"] for f in filas):
        print(f"\n{caso}")
        for cliente in dict.fromkeys(f["cliente"] for f in filas if f["caso"] == caso):
            suyas = [f for f in filas if f["caso"] == caso and f["cliente"] == cliente]
            bien = [f for f in suyas if f["bien"] == "sí"]
            if not bien:
                print(f"  {cliente:18} {suyas[-1]['bien']}")
                continue
            m = {k: statistics.median(float(f[k]) for f in bien if f[k]) if any(f[k] for f in bien) else None
                 for k in ("veces", "caudal", "justicia", "peor", "primero95", "rechazadas", "conexiones", "segundos", "primero", "salto", "cpu", "memoria", "disco", "red", "pares")}
            t = [float(f["segundos"]) for f in bien]
            print(f"  {cliente:18} {m['segundos']:7.2f} s ± {statistics.pstdev(t):.2f} [{min(t):.2f}–{max(t):.2f}] {len(bien)}/{len(suyas)}  1.º {m['primero']}  "
                  f"cpu {m['cpu'] or 0}  mem {m['memoria'] or 0:.0f}  disco {m['disco'] or 0:.0f}  red {m['red'] or 0:.0f}  pares {m['pares'] or 0:.0f}"
                  + "".join(f"  {k} {m[k]}" for k in ("salto", "veces", "caudal", "justicia", "peor", "primero95", "rechazadas", "conexiones") if m[k] is not None))


def main():
    for s in (signal.SIGTERM, signal.SIGINT, signal.SIGHUP):
        signal.signal(s, lambda *_: sys.exit(1))
    a = argparse.ArgumentParser(description=__doc__)
    a.add_argument("--taller", type=Path, required=True, help="carpeta de trabajo")
    a.add_argument("--red", type=Path, help="red.rs compilado")
    a.add_argument("--undaload", action="append", default=[], help="nombre=binario de las pruebas de undaload-engines; se puede repetir")
    a.add_argument("--qbittorrent", type=Path, help="qbittorrent-nox: el que no tiene interfaz")
    a.add_argument("--rtorrent", type=Path, help="rtorrent compilado; solo se mide compartiendo")
    a.add_argument("--sin", default="", help="clientes que no se miden: qb,tr,rt,aria2,aria2-de-serie")
    a.add_argument("--casos", default=",".join(CASOS))
    a.add_argument("--pasadas", type=int, default=5)
    a.add_argument("--tope", type=int, default=120)
    a.add_argument("--resultados", type=Path)
    a.add_argument("--turno", type=Path, help="archivo que existe mientras se mide, para que nadie compile a la vez")
    a.add_argument("--minutos", type=float, default=28)
    a.add_argument("--resumen", action="store_true")
    o = a.parse_args()
    ruta = o.resultados or o.taller / "resultados.csv"
    if o.resumen:
        return resumen(ruta)
    resource.setrlimit(resource.RLIMIT_NOFILE, (8192, resource.getrlimit(resource.RLIMIT_NOFILE)[1]))
    o.taller.mkdir(parents=True, exist_ok=True)
    fin = time.monotonic() + o.minutos * 60
    if o.turno:
        tomar_turno(o.turno, o.minutos)
    sin = set(o.sin.split(","))
    undaloads = [Undaload(*c.split("=", 1)) for c in o.undaload]
    hechas = {(f["caso"], f["cliente"], int(f["pasada"])) for f in csv.DictReader(open(ruta))} if ruta.exists() else set()
    if not ruta.exists():
        with open(ruta, "w", newline="") as f:
            csv.DictWriter(f, CAMPOS).writeheader()
    for caso in o.casos.split(","):
        c = CASOS[caso]
        web, sube = "web" in c, not {"pares", "web"} & c.keys()
        medir = (pasada_de_subida if "sube" in c else pasada_de_siembra if "siembra" in c
                 else pasada_de_arranque if "arranque" in c else pasada)
        clientes = list(undaloads)
        if not web and "qb" not in sin and o.qbittorrent:
            clientes.append(QBittorrent(o.qbittorrent))
        if not web and "tr" not in sin:
            clientes.append(Transmission())
        if sube and "arranque" not in c and "rt" not in sin and o.rtorrent:
            clientes.append(RTorrent(o.rtorrent))
        if "siembra" in c:
            # Cada uno de las dos maneras: compartiendo sin más y como única semilla. Transmission no la tiene.
            clientes += [primera_semilla(x) for x in clientes if x.nombre != "Transmission"]
        # Compartiendo, aria2 atiende a cuatro y no se puede cambiar: no compite.
        if "aria2" not in sin and not sube:
            # Como viene va mucho más despacio, y ya se sabe: se puede dejar fuera para no alargar la tanda.
            if "aria2-de-serie" not in sin:
                clientes.append(Aria2())
            if web:
                clientes.append(Curl())
                clientes.append(Aria2("aria2 -j16", ["-j16", "-x16", "-s16", "-k1M", "--retry-wait=1", "--max-tries=0"]))
        if all((caso, c.nombre, n) in hechas for c in clientes for n in range(o.pasadas)):
            continue
        esc = Escenario(caso, o.taller, o.red)
        for n in range(o.pasadas):
            # Cada vuelta empieza por uno distinto: quien va detrás encuentra el Mac más caliente.
            for c in clientes[n % len(clientes):] + clientes[:n % len(clientes)]:
                if (caso, c.nombre, n) in hechas:
                    continue
                if time.monotonic() > fin:
                    print("se acabó el turno")
                    return resumen(ruta)
                fila = dict(pasada=n, **medir(esc, c, o.taller, o.tope))
                with open(ruta, "a", newline="") as f:
                    csv.DictWriter(f, CAMPOS).writerow(fila)
                print({k: fila[k] for k in CAMPOS if k in fila}, flush=True)
        shutil.rmtree(esc.contenido)
    resumen(ruta)


if __name__ == "__main__":
    main()
