#!/usr/bin/env python3
"""La puerta del consumo: falla si una versión pasa del presupuesto o empeora a la anterior más de un 5 %.

    scripts/presupuesto.py VISOR                       # el visor optimizado, `--features visor`
    scripts/presupuesto.py VISOR --version 0.66.1      # y apunta sus cifras en scripts/presupuesto.json
    scripts/presupuesto.py --instalada [SEGUNDOS]      # la app abierta, sin tocarla: solo mira

El visor no abre ventana, ni toca los datos de la persona, ni sale a la red. Sin ventana faltan unos 40 MB de superficies, y
por eso sus topes son más bajos. De los tiempos solo cuenta el tope: dependen de lo ocupado que esté el Mac.
"""

import argparse
import ctypes
import json
import os
import re
import socket
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

DATOS = Path(__file__).with_name("presupuesto.json")
VECES = 3
PEOR = 1.05
SECCIONES = ["Ajustes", "Descargas", "Biblioteca", "Fuentes", "Asistente", "Buscar"]
ESCENAS = {
    "memoria_recien_abierta": ("inicio", False),
    "memoria_en_reposo": ("inicio", True),
    "memoria_biblioteca_10000": ("biblioteca-diez-mil", True),
    "memoria_musica_10000": ("musica-diez-mil", True),
}
UNIDAD = {"procesador_en_reposo": "%", "despertares_en_reposo": "/s", "primera_pantalla": "ms"}
SIN_COMPARAR = {"primera_pantalla"}


class Visor:
    """Una copia abierta sin ventana, que atiende por su enchufe."""

    def __init__(self, visor: Path, escena: str, carpeta: str) -> None:
        enchufe = f"{carpeta}/v.sock"
        entorno = {**os.environ, "UNDALOAD_SOLO_LOCAL": "1", "MallocLargeCache": "0", "TMPDIR": carpeta}
        self.proceso = subprocess.Popen(
            [visor, "--scene", escena, "--theme", "dark", "--size", "1512x866", "--scale", "2",
             "--realtime", "--inspect-socket", enchufe, "--duration", "300"],
            env=entorno, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        )
        self.vez = 0
        hasta = time.monotonic() + 60
        while True:
            self.enchufe = socket.socket(socket.AF_UNIX)
            try:
                self.enchufe.connect(enchufe)
                break
            except OSError:
                self.enchufe.close()
                if self.proceso.poll() is not None or time.monotonic() > hasta:
                    self.cerrar()
                    sys.exit(f"presupuesto.py: el visor no abre «{escena}». ¿Lleva `--features visor`?")
                time.sleep(0.05)
        self.enchufe.settimeout(60)
        self.linea = self.enchufe.makefile("rw", encoding="utf-8")

    def pide(self, orden: str, **datos: object) -> dict:
        self.vez += 1
        self.linea.write(json.dumps({"jsonrpc": "2.0", "id": self.vez, "method": orden, "params": datos}) + "\n")
        self.linea.flush()
        while True:
            dicho = json.loads(self.linea.readline())
            if dicho.get("id") == self.vez:
                if "error" in dicho:
                    self.cerrar()
                    sys.exit(f"presupuesto.py: {orden}: {dicho['error']}")
                return dicho["result"]

    def visitar(self) -> None:
        for seccion in SECCIONES:
            hay = self.pide("find", text=seccion)["candidates"]
            suya = next((e for e in hay if "/seccion-" in e["path"]), None)
            if suya is None:
                self.cerrar()
                sys.exit(f"presupuesto.py: no se ve «{seccion}» en el lateral")
            x, y, ancho, alto = suya["rect"]
            self.pide("input", events=[{"type": "click", "x": x + ancho / 2, "y": y + alto / 2}])
            time.sleep(1.2)

    def cerrar(self) -> None:
        self.proceso.kill()
        self.proceso.wait()


def memoria(pid: int) -> float:
    """Como la cuenta el Monitor de Actividad, en MB."""
    dicho = subprocess.run(["footprint", str(pid)], capture_output=True, text=True, check=True).stdout
    cuanto, unidad = re.search(r"Footprint: ([\d.]+) ([KMG])B", dicho).groups()
    return float(cuanto) * {"K": 1 / 1024, "M": 1, "G": 1024}[unidad]


def medir(visor: Path) -> dict[str, float]:
    sale = {}
    for nombre, (escena, visita) in ESCENAS.items():
        veces = []
        for _ in range(VECES):
            with tempfile.TemporaryDirectory(prefix="u-", dir="/tmp") as carpeta:
                copia = Visor(visor, escena, carpeta)
                try:
                    time.sleep(3)
                    if visita:
                        copia.visitar()
                        time.sleep(3)
                    veces.append(memoria(copia.proceso.pid))
                finally:
                    copia.cerrar()
        sale[nombre] = round(statistics.median(veces))
    with tempfile.TemporaryDirectory(prefix="u-", dir="/tmp") as carpeta:
        orden = [visor, "--scene", "inicio", "--size", "1512x866", "--scale", "2", "--first-pixels", "--snap", f"{carpeta}/p.png"]
        entorno = {**os.environ, "UNDALOAD_SOLO_LOCAL": "1", "TMPDIR": carpeta}
        veces = []
        for _ in range(5):
            dicho = subprocess.run(orden, capture_output=True, text=True, env=entorno, timeout=60, check=True)
            veces.append(float(re.search(r'"headless_ms":([\d.]+)', dicho.stdout + dicho.stderr)[1]))
        sale["primera_pantalla"] = round(statistics.median(veces))
    return sale


def juzgar(cifras: dict[str, float], topes: dict[str, float], antes: dict[str, float], quien: str) -> list[str]:
    malo = []
    print(f"{'':28}{'ahora':>9}{'tope':>9}{quien:>12}")
    for nombre, cuanto in cifras.items():
        tope, previo = topes.get(nombre), antes.get(nombre)
        u = UNIDAD.get(nombre, "MB")
        pasa = tope is not None and cuanto > tope
        peor = previo is not None and nombre not in SIN_COMPARAR and cuanto > previo * PEOR
        if pasa:
            malo.append(f"{nombre}: {cuanto} {u}, y el tope es {tope}")
        if peor:
            malo.append(f"{nombre}: {cuanto} {u}, y en {quien} eran {previo}")
        nota = "  ← se pasa" if pasa else "  ← peor" if peor else ""
        print(f"{nombre.replace('_', ' '):28}{cuanto:>9}{tope if tope is not None else '-':>9}{previo if previo is not None else '-':>12} {u}{nota}")
    return malo


def instalada(segundos: float) -> tuple[dict[str, float], float]:
    """Lo que gasta la app abierta mientras no se toca. No la trae al frente ni la para."""
    pid = subprocess.run(["pgrep", "-x", "undaload"], capture_output=True, text=True).stdout.split()
    if len(pid) != 1:
        sys.exit("presupuesto.py: no hay una app abierta, o hay más de una")
    pid = int(pid[0])
    sistema = ctypes.CDLL("/usr/lib/libproc.dylib")

    def gasto() -> tuple[int, int]:
        # rusage_info_v4: dieciséis bytes de identificador y, detrás, los contadores. Los tiempos van en pulsos del reloj.
        datos = (ctypes.c_uint64 * 64)()
        if sistema.proc_pid_rusage(pid, 4, ctypes.byref(datos)):
            sys.exit("presupuesto.py: macOS no deja mirar la app")
        return datos[2] + datos[3], datos[5]

    class Base(ctypes.Structure):
        _fields_ = [("num", ctypes.c_uint32), ("den", ctypes.c_uint32)]

    base = Base()
    ctypes.CDLL("/usr/lib/libSystem.dylib").mach_timebase_info(ctypes.byref(base))
    (cpu, despierta), empieza = gasto(), time.monotonic()
    time.sleep(segundos)
    (cpu2, despierta2), rato = gasto(), time.monotonic() - empieza
    return {
        "memoria": round(memoria(pid)),
        "procesador_en_reposo": round((cpu2 - cpu) * base.num / base.den / 1e9 / rato * 100, 2),
        "despertares_en_reposo": round((despierta2 - despierta) / rato, 1),
    }, rato


def main() -> None:
    p = argparse.ArgumentParser(description="La puerta del consumo")
    p.add_argument("visor", nargs="?", type=Path)
    p.add_argument("--version", help="apunta las cifras con ese nombre, si pasan")
    p.add_argument("--ejecutable", type=Path, help="el de la app, para su tamaño")
    p.add_argument("--instalada", nargs="?", const=60.0, type=float, metavar="SEGUNDOS")
    a = p.parse_args()
    datos = json.loads(DATOS.read_text("utf-8"))
    if a.instalada is not None:
        cifras, rato = instalada(a.instalada)
        print(f"La app abierta, {rato:.0f} s sin tocarla. La memoria se compara con el tope de una sesión larga.")
        topes = {**datos["topes_con_ventana"], "memoria": datos["topes_con_ventana"]["memoria_sesion_larga"]}
        malo = juzgar(cifras, topes, {}, "antes")
    elif a.visor:
        cifras = medir(a.visor.resolve())
        if a.ejecutable:
            cifras["ejecutable"] = round(a.ejecutable.stat().st_size / 1e6)
        versiones = {v: c for v, c in datos["versiones"].items() if v != a.version}
        quien = next(reversed(versiones), "antes")
        malo = juzgar(cifras, datos["topes_sin_ventana"], versiones.get(quien, {}), quien)
        if a.version and not malo:
            datos["versiones"] = {**versiones, a.version: cifras}
            DATOS.write_text(json.dumps(datos, ensure_ascii=False, indent=2) + "\n", "utf-8")
            print(f"apuntada {a.version}")
    else:
        p.error("falta el visor, o --instalada")
    if malo:
        sys.exit("NO PASA\n  " + "\n  ".join(malo))
    print("pasa")


if __name__ == "__main__":
    main()
