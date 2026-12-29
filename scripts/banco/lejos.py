"""Lo que `banco.py` no puede medir en este Mac: paquetes que se pierden y colas que se llenan.

Usa una máquina virtual de Lima con 2 GB, que se crea al empezar y se borra al acabar. Solo hablan este Mac y
ella, por la red privada que hace macOS para las máquinas virtuales; la red de casa no se toca. Dentro,
`tc netem` pone la distancia, las pérdidas y la cola del router. Sin Lima, estos casos quedan sin medir.
Uso, en LEEME.md.
"""

import argparse
import csv
import json
import os
import shutil
import socket
import statistics
import subprocess
import sys
import threading
import time
from pathlib import Path

import banco
from banco import MIB, acabar, clonar, escuchar, esperar_linea, lanzar

NOMBRE = "undaload-banco"
# La red de casa: 20 Mb/s y un router con un cuarto de segundo de cola, que es lo corriente.
CASA = dict(caudal="20mbit", ida=10, pierde=0, cola=420)
CASOS = {
    # 100 Mb/s a 40 ms: sin pérdidas, y perdiendo uno de cada doscientos paquetes.
    "limpia": dict(sentido="baja", red=dict(caudal="100mbit", ida=40, pierde=0, cola=2000), mide=150, pares=5, segundos=60),
    "perdida": dict(sentido="baja", red=dict(caudal="100mbit", ida=40, pierde=0.5, cola=2000), mide=60, pares=5, segundos=60),
    "perdida-subiendo": dict(sentido="sube", red=dict(caudal="100mbit", ida=40, pierde=0.5, cola=2000), mide=60, pares=5, segundos=20),
    # Lo que tarda en contestar otro programa mientras tanto.
    "molesta-bajando": dict(sentido="baja", red=CASA, mide=300, pares=5, segundos=15),
    "molesta-subiendo": dict(sentido="sube", red=CASA, mide=300, pares=5, segundos=15),
    "molesta-bajando-de-muchos": dict(sentido="baja", red=CASA, mide=300, pares=30, segundos=15),
    # Una directa de una web, sola en la línea: con el router de casa, lejos, deprisa y perdiendo.
    "web": dict(sentido="web", red=CASA, mide=60),
    "web-lejos": dict(sentido="web", red=dict(caudal="50mbit", ida=40, pierde=0, cola=1500), mide=150),
    "web-rapida": dict(sentido="web", red=dict(caudal="300mbit", ida=5, pierde=0, cola=3000), mide=900),
    "web-perdida": dict(sentido="web", red=dict(caudal="100mbit", ida=20, pierde=0.5, cola=2000), mide=400),
    # Con un límite de la persona, desde el principio y puesto a mitad: tiene que dar lo que diga, sin creer que hay otro.
    "web-con-limite": dict(sentido="web", red=CASA, mide=25, tope=1_000_000),
    "web-con-limite-a-mitad": dict(sentido="web", red=CASA, mide=45, tope=1_000_000, tope_a=10),
    # Lo mismo por el paso por el que bajan los vídeos, con curl en el sitio de yt-dlp.
    "video": dict(sentido="web", red=CASA, mide=60, paso=True),
    "video-y-un-directo": dict(sentido="web", red=CASA, mide=80, paso=True, otro=dict(baja=1_000_000, hasta=40)),
    # Y con alguien más en ella desde el segundo 6: un directo a 1 MB/s, otra descarga a tope y una copia que sube.
    "web-y-un-directo": dict(sentido="web", red=CASA, mide=80, otro=dict(baja=1_000_000, hasta=40)),
    "web-y-otra-descarga": dict(sentido="web", red=CASA, mide=60, otro=dict(baja=None, hasta=26)),
    "web-y-una-copia": dict(sentido="web", red=CASA | dict(sube="5mbit"), mide=60, otro=dict(sube=True, hasta=60)),
}

DENTRO = r'''
import json, sys, time, libtorrent as lt
p = json.loads(sys.argv[1])
s = []
for i in range(p["pares"]):
    x = lt.session({"listen_interfaces": f"0.0.0.0:{p['puerto'] + i}", "enable_dht": False, "enable_lsd": False,
        "enable_upnp": False, "enable_natpmp": False, "allow_multiple_connections_per_ip": True, "unchoke_slots_limit": -1, "send_buffer_watermark": 4 << 20,
        "min_reconnect_time": 1, "alert_mask": 0})
    x.set_peer_class_filter(lt.ip_filter())
    t = lt.add_torrent_params()
    t.ti = lt.torrent_info("/dev/shm/t.torrent")
    t.trackers = []
    t.save_path = "/dev/shm" if p["sentido"] == "baja" else f"/dev/shm/b{i}"
    if p["sentido"] == "baja":
        t.flags |= lt.torrent_flags.seed_mode
    t.flags &= ~lt.torrent_flags.auto_managed
    t.flags &= ~lt.torrent_flags.paused
    s.append((x, x.add_torrent(t)))
print("listo", flush=True)
for orden in sys.stdin:
    if orden.startswith("llama"):
        _, ip, puerto = orden.split()
        for _, h in s:
            h.connect_peer((ip, int(puerto)))
    cuenta = "total_payload_upload" if p["sentido"] == "baja" else "total_payload_download"
    print("bytes", sum(getattr(h.status(), cuenta) for _, h in s), flush=True)
'''

# Una web que da ceros del largo que diga el nombre, por trozos o entera; y un puerto que se traga lo que le echen.
WEB = r'''
import re, socket, threading
CEROS = bytes(1 << 20)
def da(c):
    resto = b""
    while True:
        while b"\r\n\r\n" not in resto:
            mas = c.recv(65536)
            if not mas: return
            resto += mas
        pide, resto = resto.split(b"\r\n\r\n", 1)
        total = int(re.search(rb"/(\d+)", pide)[1])
        rango = re.search(rb"(?i)range: bytes=(\d+)-(\d*)", pide)
        a, z = (int(rango[1]), int(rango[2] or total - 1)) if rango else (0, total - 1)
        dice = [f"HTTP/1.1 {'206 Partial Content' if rango else '200 OK'}", f"Content-Length: {z - a + 1}", "Accept-Ranges: bytes",
                f'ETag: "{total}"', "Content-Type: application/octet-stream"] + [f"Content-Range: bytes {a}-{z}/{total}"] * bool(rango)
        c.sendall(("\r\n".join(dice) + "\r\n\r\n").encode())
        for i in range(a, z + 1, len(CEROS)):
            c.sendall(memoryview(CEROS)[:z + 1 - i])
def traga(c):
    while c.recv(1 << 18): pass
def abrir(puerto, hace):
    s = socket.create_server(("0.0.0.0", puerto), backlog=200)
    while True:
        threading.Thread(target=hace, args=(s.accept()[0],), daemon=True).start()
threading.excepthook = lambda _: None
threading.Thread(target=abrir, args=(8001, traga), daemon=True).start()
print("listo", flush=True)
abrir(8000, da)
'''


def lima(*orden, **mas):
    return subprocess.run(["limactl", *map(str, orden)], check=True, capture_output=True, text=True, **mas).stdout


def dentro(*orden):
    return lima("shell", "--workdir", "/", NOMBRE, "sudo", *orden)


def crear(imagen, resumen):
    """Una Debian mínima. La imagen se comprueba con la suma que publica Debian."""
    plantilla = imagen.parent / "vm.yaml"
    plantilla.write_text(f"""vmType: vz
arch: aarch64
cpus: 4
memory: 2GiB
disk: 6GiB
images:
- location: "{imagen}"
  arch: aarch64
  digest: "sha512:{resumen}"
mounts: []
networks:
- vzNAT: true
containerd: {{system: false, user: false}}
""")
    lima("start", "--name", NOMBRE, "--tty=false", plantilla, timeout=240)
    dentro("sh", "-c", "apt-get -qq update && DEBIAN_FRONTEND=noninteractive apt-get -qq install -y python3-libtorrent iproute2 >/dev/null")
    dentro("sh", "-c", "modprobe ifb numifbs=1; ip link set ifb0 up; sysctl -qw net.core.rmem_max=16777216 net.core.wmem_max=16777216")
    (imagen.parent / "dentro.py").write_text(DENTRO)
    (imagen.parent / "web.py").write_text(WEB)
    for guion in ("dentro.py", "web.py"):
        lima("copy", imagen.parent / guion, f"{NOMBRE}:/tmp/{guion}")


def borrar():
    subprocess.run(["limactl", "delete", "--force", NOMBRE], capture_output=True)


def direcciones():
    """La de la máquina en la red privada y la de este Mac en ella."""
    suya = json.loads(dentro("ip", "-j", "-4", "addr", "show", "lima0"))[0]["addr_info"][0]["local"]
    mia = suya.rsplit(".", 1)[0] + ".1"
    return suya, mia


def poner_red(sentido, r):
    """Lo que baja sale de la máquina; lo que sube entra en ella y se hace pasar por `ifb0`."""
    forma = ["netem", "delay", f"{r['ida']}ms", "rate", r["caudal"], "limit", str(r["cola"])]
    if r["pierde"]:
        forma += ["loss", f"{r['pierde']}%"]
    lisa = ["netem", "delay", f"{r['ida']}ms", "limit", "10000"]
    guion = "tc qdisc del dev lima0 root 2>/dev/null; tc qdisc del dev lima0 ingress 2>/dev/null; tc qdisc del dev ifb0 root 2>/dev/null; "
    if "sube" in r:
        lisa = ["netem", "delay", f"{r['ida']}ms", "rate", r["sube"], "limit", "40"]
    guion += f"tc qdisc add dev lima0 root {' '.join(lisa if sentido == 'sube' else forma)}; "
    guion += "tc qdisc add dev lima0 handle ffff: ingress; tc filter add dev lima0 parent ffff: matchall action mirred egress redirect dev ifb0; "
    guion += f"tc qdisc add dev ifb0 root {' '.join(forma if sentido == 'sube' else lisa)}"
    dentro("sh", "-c", guion)


# ---- Clientes ------------------------------------------------------------------------------------

class Undaload(banco.Undaload):
    def __init__(self, nombre, binario):
        super().__init__(nombre, binario)
        self.cede = "+cede" in nombre
        self.respira = "+respira" in nombre

    def abrir_lejos(self, base, c):
        # No escucha: comparte llamando él.
        self.lanzar(base, dict(clase="lejos", salida=str(c["salida"]), torrents=[str(c["torrent"])], comparte=c["sentido"] == "sube",
                               cede=self.cede, respira=self.respira, pares=c["pares"]))
        esperar_linea(self.p, "listo", 60)
        banco.vigilar(self.p)

    def abrir_web(self, base, salida, suya, largo, c):
        """`largo` va en el nombre: es lo que mide."""
        os.environ["UNDALOAD_BANCO_SERVIDOR"] = suya
        self.lanzar(base, dict(clase="directas", salida=str(salida), direcciones=[f"http://{suya}:8000/{largo}.bin"], respira=self.respira,
                               tope=c.get("tope"), tope_a=c.get("tope_a", 0)))
        esperar_linea(self.p, "listo", 60)
        banco.vigilar(self.p)

    def bajar_por_el_paso(self, base, salida, suya, largo):
        """Lo que tarda, en segundos."""
        os.environ["UNDALOAD_BANCO_SERVIDOR"] = suya
        self.lanzar(base, dict(clase="paso", salida=str(salida), respira=self.respira))
        paso = esperar_linea(self.p, "listo", 60).split()[2]
        banco.vigilar(self.p)
        empieza = time.monotonic()
        subprocess.run(["/usr/bin/curl", "-sf", "-x", paso, "-o", salida / "video.mp4", f"http://{suya}:8000/{largo}.mp4"], check=True)
        return time.monotonic() - empieza

    def empezar_lejos(self, c):
        self.empezar()


class QBittorrent(banco.QBittorrent):
    def __init__(self, binario, nombre="qBittorrent"):
        super().__init__(binario)
        self.nombre = nombre

    def abrir_lejos(self, base, c):
        # Como viene: TCP y uTP.
        self.abrir(base, dict(torrents=[c["torrent"]], datos=c["salida"] if c["sentido"] == "sube" else None), c["salida"],
                   red=(c["puente"], c["mia"], "Both"))
        if c["sentido"] == "sube":
            self.empezar()
        return self.recibe

    def empezar_lejos(self, c):
        self.empezar()
        huella = c["huella"].hex()
        banco.hasta(lambda: huella in banco.pedir(f"http://127.0.0.1:{self.web}/api/v2/torrents/info").decode(), 10)
        banco.pedir(f"http://127.0.0.1:{self.web}/api/v2/torrents/addPeers", f"hashes={huella}&peers={'|'.join(c['pares'])}".encode())


# ---- Medir ---------------------------------------------------------------------------------------

def sonda(ip, segundos):
    """Lo que nota otro programa: un eco cada décima, por la misma línea."""
    return subprocess.Popen(["/sbin/ping", "-n", "-i", "0.1", "-c", str(int(segundos * 10)), ip], stdout=subprocess.PIPE, text=True)


def ecos(p):
    p.send_signal(2)
    texto = p.communicate(timeout=10)[0]
    return sorted(float(l.split("time=")[1].split()[0]) for l in texto.splitlines() if "time=" in l)


def alguien_mas(suya, otro, movido, acaba):
    """Otro programa por la misma línea desde el segundo 6: baja, a ese ritmo o a tope, o sube. Apunta lo que mueve."""
    if acaba.wait(6):
        return
    empieza = time.monotonic()
    with socket.create_connection((suya, 8001 if otro.get("sube") else 8000)) as s:
        s.settimeout(1)
        if not otro.get("sube"):
            s.sendall(b"GET /4000000000.bin HTTP/1.1\r\nHost: x\r\n\r\n")
        while time.monotonic() - empieza < otro["hasta"] - 6 and not acaba.is_set():
            try:
                movido[0] += s.send(bytes(16384)) if otro.get("sube") else len(s.recv(1 << 15))
            except TimeoutError:
                continue
            if otro.get("baja"):
                time.sleep(max(0, movido[0] / otro["baja"] - (time.monotonic() - empieza)))
    movido[1] = time.monotonic() - empieza


def pasada_de_web(caso, cliente, taller, suya):
    c, base = CASOS[caso], taller / "pasada"
    shutil.rmtree(base, ignore_errors=True)
    salida = base / "bajado"
    salida.mkdir(parents=True)
    fila, movido, acaba = dict(caso=caso, cliente=cliente.nombre), [0, 0], threading.Event()
    hilo = threading.Thread(target=alguien_mas, args=(suya, c.get("otro"), movido, acaba))
    web = escuchar(lanzar(["limactl", "shell", "--workdir", "/", NOMBRE, "sudo", "python3", "/tmp/web.py"]))
    try:
        esperar_linea(web, "listo", 30)
        largo = c["mide"] * 1_000_000
        if not c.get("paso"):
            cliente.abrir_web(base, salida, suya, largo, c)
        ping = sonda(suya, 300)
        if c.get("otro"):
            hilo.start()
        if c.get("paso"):
            dura = cliente.bajar_por_el_paso(base, salida, suya, largo)
        else:
            cliente.empezar()
            dura = int(esperar_linea(cliente.p, "hecho", 280).split()[1]) / 1000
            # Si ha dicho en algún momento que se apartaba porque había alguien más.
            fila["cedio"] = "sí" if esperar_linea(cliente.p, "cedio", 5).split()[1] == "true" else "no"
        acaba.set()
        if c.get("otro"):
            hilo.join()
            fila["otro"] = round(movido[0] / max(movido[1], 1) / 1e6, 2)
        e = ecos(ping)
        fila |= dict(segundos=round(dura, 2), caudal=round(c["mide"] / dura, 2), eco=round(statistics.median(e), 1),
                     eco95=round(e[int(len(e) * 0.95)], 1), bien="sí")
    except (AssertionError, RuntimeError, TimeoutError, OSError, subprocess.SubprocessError, StopIteration) as e:
        fila["bien"] = f"no: {e!r}"[:200]
    acaba.set()
    if hasattr(cliente, "p"):
        acabar(cliente.p)
    acabar(web)
    dentro("sh", "-c", "pkill -f '[w]eb.py'; true")
    shutil.rmtree(base, ignore_errors=True)
    return fila


def pasada(caso, cliente, taller, remoto):
    if CASOS[caso]["sentido"] == "web":
        return pasada_de_web(caso, cliente, taller, remoto[0])
    c, base = CASOS[caso], taller / "pasada"
    suya, mia, puente = remoto
    shutil.rmtree(base, ignore_errors=True)
    base.mkdir(parents=True)
    contenido = taller / "contenido" / f"{c['mide']}.bin"
    torrent = contenido.with_suffix(".torrent")
    salida = base / "bajado"
    salida.mkdir()
    fila = dict(caso=caso, cliente=cliente.nombre)
    otros = None
    try:
        orden = json.dumps(dict(pares=c["pares"], puerto=20000, sentido=c["sentido"]))
        dentro("sh", "-c", "pkill -f '[d]entro.py'; rm -rf /dev/shm/b*; true")
        otros = escuchar(lanzar(["limactl", "shell", "--workdir", "/", NOMBRE, "sudo", "python3", "/tmp/dentro.py", orden]))
        esperar_linea(otros, "listo", 30)
        if c["sentido"] == "sube":
            clonar(contenido, salida)
        d = dict(sentido=c["sentido"], salida=salida, torrent=torrent, mia=mia, puente=puente, huella=banco.HUELLAS[str(torrent)],
                 pares=[f"{suya}:{20000 + i}" for i in range(c["pares"])])
        recibe = cliente.abrir_lejos(base, d)
        time.sleep(1)
        ping = sonda(suya, c["segundos"] + 5)
        inicio = time.monotonic()
        if c["sentido"] == "baja":
            cliente.empezar_lejos(d)
            while not cliente.hecho() and time.monotonic() - inicio < c["segundos"]:
                time.sleep(0.05)
            dura = time.monotonic() - inicio
            otros.stdin.write("cuanto\n")
            otros.stdin.flush()
            movido = int(esperar_linea(otros, "bytes").split()[1])
        else:
            if recibe:
                otros.stdin.write(f"llama {mia} {recibe}\n")
                otros.stdin.flush()
                esperar_linea(otros, "bytes")
            else:
                cliente.empezar_lejos(d)
            time.sleep(c["segundos"])
            dura = time.monotonic() - inicio
            otros.stdin.write("cuanto\n")
            otros.stdin.flush()
            movido = int(esperar_linea(otros, "bytes").split()[1])
        e = ecos(ping)
        fila |= dict(segundos=round(dura, 2), caudal=round(movido / dura / 1e6, 2), eco=round(statistics.median(e), 1),
                     eco95=round(e[int(len(e) * 0.95)], 1), bien="sí" if movido else "no: no ha dado nada")
    except (AssertionError, RuntimeError, TimeoutError, OSError, subprocess.SubprocessError, StopIteration) as e:
        fila["bien"] = f"no: {e!r}"[:200]
    if hasattr(cliente, "p"):
        acabar(cliente.p)
    if otros:
        acabar(otros)
    shutil.rmtree(base, ignore_errors=True)
    return fila


CAMPOS = ["caso", "cliente", "pasada", "caudal", "eco", "eco95", "otro", "cedio", "segundos", "bien"]


def main():
    a = argparse.ArgumentParser(description=__doc__)
    a.add_argument("--taller", type=Path, required=True)
    a.add_argument("--imagen", type=Path, required=True, help="Debian genericcloud arm64, en qcow2, con SHA512SUMS al lado como SUMAS")
    a.add_argument("--undaload", action="append", default=[], help="nombre=binario; con +cede en el nombre se aparta al compartir, y con +respira, al bajar")
    a.add_argument("--qbittorrent", type=Path)
    a.add_argument("--casos", default=",".join(CASOS))
    a.add_argument("--pasadas", type=int, default=3)
    a.add_argument("--resultados", type=Path)
    a.add_argument("--turno", type=Path)
    a.add_argument("--minutos", type=float, default=9)
    o = a.parse_args()
    if not shutil.which("limactl"):
        print("sin Lima: " + ", ".join(CASOS) + ", no medido")
        return
    fin = time.monotonic() + o.minutos * 60
    if o.turno:
        banco.tomar_turno(o.turno, o.minutos)
    ruta = o.resultados or o.taller / "lejos.csv"
    ruta.parent.mkdir(parents=True, exist_ok=True)
    hechas = {(f["caso"], f["cliente"], int(f["pasada"])) for f in csv.DictReader(open(ruta))} if ruta.exists() else set()
    if not ruta.exists():
        with open(ruta, "w", newline="") as f:
            csv.DictWriter(f, CAMPOS).writeheader()
    clientes = [Undaload(*x.split("=", 1)) for x in o.undaload]
    if o.qbittorrent:
        clientes.append(QBittorrent(o.qbittorrent))
    resumen = next(l.split()[0] for l in open(o.imagen.parent / "SUMAS") if l.strip().endswith(o.imagen.name))
    borrar()
    try:
        crear(o.imagen, resumen)
        suya, mia = direcciones()
        puente = next(l.split(":")[0] for l in subprocess.check_output("ifconfig", text=True).replace("\n\t", " ").splitlines() if f"inet {mia} " in l)
        print("listo", suya, mia, puente, flush=True)
        puesto = None
        for caso in o.casos.split(","):
            c = CASOS[caso]
            # Lo de una web no hay que prepararlo: lo inventa ella.
            if c["sentido"] != "web":
                contenido = o.taller / "contenido" / f"{c['mide']}.bin"
                banco.escribir_azar(contenido, c["mide"] * MIB, c["mide"])
                torrent = contenido.with_suffix(".torrent")
                banco.HUELLAS[str(torrent)] = banco.torrent_de(contenido, torrent, "http://127.0.0.1:1/announce", MIB // 4)
                if puesto != c["mide"]:
                    dentro("sh", "-c", "tc qdisc del dev lima0 root 2>/dev/null; rm -rf /dev/shm/*; true")
                    lima("copy", contenido, f"{NOMBRE}:/tmp/{contenido.name}")
                    lima("copy", torrent, f"{NOMBRE}:/tmp/t.torrent")
                    dentro("sh", "-c", f"mv /tmp/{contenido.name} /tmp/t.torrent /dev/shm/; chmod 644 /dev/shm/*")
                    puesto = c["mide"]
            poner_red(c["sentido"], c["red"])
            for n in range(o.pasadas):
                for cliente in clientes[n % len(clientes):] + clientes[:n % len(clientes)]:
                    # qBittorrent no baja de una web.
                    if (caso, cliente.nombre, n) in hechas or (c["sentido"] == "web" and not hasattr(cliente, "abrir_web")):
                        continue
                    if time.monotonic() > fin:
                        print("se acabó el turno")
                        return
                    fila = dict(pasada=n, **pasada(caso, cliente, o.taller, (suya, mia, puente)))
                    with open(ruta, "a", newline="") as f:
                        csv.DictWriter(f, CAMPOS).writerow(fila)
                    print(fila, flush=True)
    finally:
        borrar()


if __name__ == "__main__":
    main()
