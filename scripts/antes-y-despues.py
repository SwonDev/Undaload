#!/usr/bin/env python3
"""La puerta de cada versión: qué se ve distinto entre la instalada y la que va a salir.

Abre todas las escenas en las dos, sin ventana, sin red y sin escribir fuera de SALIDA; en claro y oscuro, a 1440, 1120 y
390. Compara lo que se ve punto a punto, busca en el árbol de elementos qué ha cambiado en cada zona y junta lo mismo de
todas las escenas en una sola causa.

    scripts/antes-y-despues.py comparar ANTES DESPUES SALIDA [--parte 1/8] [--escenas a,b] [--a-la-vez 3]
    scripts/antes-y-despues.py juntar SALIDA
    scripts/antes-y-despues.py falta ARBOL_DE_ANTES ARBOL_DE_AHORA [--aposta fuente:Kenney …]

ANTES y DESPUES son dos `undaload-headless`. `comparar` se puede cortar y volver a lanzar: lo hecho no se repite, y con
`--parte` se reparte en turnos. `juntar` deja SALIDA/causas.md, con las causas por orden de en cuántas capturas salen, y
una lámina de cada una en SALIDA/laminas, a la izquierda antes y a la derecha después.

Con «reducir el movimiento» y el reloj parado en el mismo instante, dos pasadas de la misma versión salen iguales punto a
punto: lo que aquí sale distinto lo es. Aun así, la primera vez que sale una causa se abre otra vez esa escena en la versión
de antes, y lo que no coincida consigo mismo se descarta. No mira el movimiento, ni lo que solo pasa con un ratón de verdad.

`falta` mira el código de las dos: ninguna fuente, pantalla, orden, ajuste ni escena de la instalada puede faltar en la nueva,
y si falta alguna sale con error. Lo que se quite a propósito se dice con `--aposta`, y hace falta que lo haya decidido la
persona. `juntar` hace lo mismo con lo que se ve: los mandos de cada escena que ya no están.

OJO: `--inspect-socket` va siempre con `--realtime`. Sin él, la app abre una ventana de verdad en la pantalla.
"""

import argparse
import concurrent.futures
import contextlib
import gzip
import io
import itertools
import json
import os
import re
import signal
import socket
import subprocess
import sys
import threading
import time
from collections import Counter, defaultdict
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw

MEDIDAS = [(1440, 900), (1120, 740), (390, 844)]
TEMAS = ["dark", "light"]
# Lo que más se usa: por aquí se empieza, y con `--muestra` va solo esto. «resultados-nombres» lleva las copias de una obra
# abiertas: a 1120, en la 64 dejaron de decir su calidad y su idioma.
MUESTRA = """
    inicio resultados resultados-nombres resultados-filtrados resultados-serie resultados-programa-ficha detalle
    detalle-versiones obra-serie obra-temporada continuar buscando biblioteca-rejilla biblioteca-lista
    biblioteca-columnas biblioteca-llena biblioteca-ficha biblioteca-pelicula biblioteca-serie biblioteca-papelera
    biblioteca-espacio biblioteca-pegas descargas cola-larga descargas-terminadas descargas-con-error
    descarga-archivos descarga-datos torrent-control elegidas lentas-ficha descargas-vacias reproductor
    reproductor-subtitulos cine-lista reproductor-sonido asistente asistente-consejo asistente-obra asistente-plan
    conversaciones conversacion-larga asistente-vacio musica musica-canciones musica-listas musica-disco
    musica-barra carpetas-lista carpetas-en-marcha carpetas-invitar carpetas-la-invitacion casa-con-gente fuentes
    ajustes ajustes-red ajustes-compartir anadir-eligiendo anadir-mezcla video video-calidades libro lectura-pdf
    visor-imagen seguidos programas juegos
""".split()
# Segundos de la app en los que se empieza a mirar: el arranque ya ha pasado en las dos.
SE_MIRA_EN = 30.0
# Por debajo de esto, de 255, es el suavizado de un borde.
SE_NOTA = 12
# Lado de la rejilla con la que se juntan los puntos en zonas.
CELDA = 8
TOPE_DE_ESPERA = 120.0
# Con ese nombre delante, la app no lanza el proceso que recoge su carpeta: con cientos de capturas se multiplicaban.
TEMPORAL = "undaload-p-capturas"

CAJA = """(version 1)
(allow default)
(deny network-outbound (remote ip))
(deny lsopen)
(deny appleevent-send)
(deny file-write*)
(allow file-write* (subpath (param "SUYA")) (literal "/dev/null") (regex #"^/dev/(tty|fd)"))
"""


class ConVentana(RuntimeError):
    """La app ha abierto una ventana de verdad: se para todo."""


class Visor:
    """Una versión con una escena, sin ventana y con el reloj en la mano."""

    numeros = itertools.count(1)
    vivos: set = set()
    cerrojo = threading.Lock()
    con_material = False
    letra = "1"

    def __init__(self, binario: str, escena: str, salida: Path):
        # La ruta de un socket no puede pasar de 104 letras.
        self.toma = salida / f"s{os.getpid()}-{next(Visor.numeros)}"
        ancho, alto = MEDIDAS[0]
        orden = ["/usr/bin/sandbox-exec", "-D", f"SUYA={salida}", "-f", str(salida / "caja.sb"), binario]
        orden += ["--inspect-socket", str(self.toma), "--realtime", "--scale", "1", "--prefer", "reduce-motion"]
        orden += ["--text-scale", Visor.letra]
        orden += ["--size", f"{ancho}x{alto}", "--theme", TEMAS[0], "--scene", escena]
        nada = subprocess.DEVNULL
        entorno = dict(os.environ, TMPDIR=str(salida / TEMPORAL))
        if not Visor.con_material:
            entorno["UNDALOAD_SIN_MATERIAL"] = "1"
        self.proceso = subprocess.Popen(orden, env=entorno, stdin=nada, stdout=nada, stderr=nada)
        with Visor.cerrojo:
            Visor.vivos.add(self)
        self.pedidos = itertools.count(1)
        limite = time.monotonic() + TOPE_DE_ESPERA
        while True:
            self.tubo = socket.socket(socket.AF_UNIX)
            try:
                self.tubo.connect(str(self.toma))
                break
            except OSError:
                self.tubo.close()
                if self.proceso.poll() is not None or time.monotonic() > limite:
                    raise RuntimeError(f"no abre «{escena}»") from None
                time.sleep(0.05)
        self.tubo.settimeout(TOPE_DE_ESPERA)
        self.lee = self.tubo.makefile("r", encoding="utf-8")
        arbol = self.arbol()
        if arbol["viewport"] != [ancho, alto] or arbol["scale"] != 1.0:
            raise ConVentana(f"«{escena}» no está sin ventana: {arbol['viewport']} a {arbol['scale']}")
        self.pide("clock", mode="virtual")
        self.pide("clock", advance=max(0.0, SE_MIRA_EN - self.arbol()["t"]))

    def pide(self, que: str, **con):
        numero = next(self.pedidos)
        mensaje = {"jsonrpc": "2.0", "id": numero, "method": que, "params": con}
        self.tubo.sendall((json.dumps(mensaje) + "\n").encode())
        for linea in self.lee:
            dicho = json.loads(linea)
            if dicho.get("id") == numero:
                if "error" in dicho:
                    raise RuntimeError(f"{que}: {dicho['error']}")
                return dicho["result"]
        raise RuntimeError(f"se ha cerrado al pedir {que}")

    def arbol(self) -> dict:
        return self.pide("tree")["tree"]

    def capturas(self):
        """Una por medida y tema: su árbol y sus puntos."""
        for (ancho, alto), tema in itertools.product(MEDIDAS, TEMAS):
            self.pide("window.resize", width=ancho, height=alto)
            self.pide("window.appearance", scheme=tema)
            for _ in range(5):
                self.pide("clock", advance=0.3)
            arbol = self.arbol()
            foto = self.toma.with_suffix(".png")
            foto.unlink(missing_ok=True)
            self.pide("snap", path=str(foto))
            puntos = np.asarray(Image.open(foto).convert("RGB"))
            foto.unlink()
            yield arbol, puntos

    def cerrar(self):
        self.proceso.kill()
        self.proceso.wait()
        with contextlib.suppress(AttributeError):
            self.tubo.close()
        self.toma.unlink(missing_ok=True)
        with Visor.cerrojo:
            Visor.vivos.discard(self)


def ver(binario: str, escena: str, salida: Path) -> list:
    visor = None
    try:
        visor = Visor(binario, escena, salida)
        return list(visor.capturas())
    finally:
        if visor:
            visor.cerrar()


def ver_la_de_antes(binario: str, escena: str, salida: Path) -> list:
    """La de antes no cambia: se guarda, y la siguiente vez solo se abre la nueva."""
    de_quien = Path(binario).stat()
    guardada = salida / "antes" / f"{escena}-{de_quien.st_size}-{int(de_quien.st_mtime)}-{int(Visor.con_material)}.npz"
    if guardada.exists():
        with np.load(guardada) as hay:
            arboles = json.loads(gzip.decompress(hay["arboles"].tobytes()))
            return [(a, np.asarray(Image.open(io.BytesIO(hay[f"foto{i}"].tobytes())).convert("RGB"))) for i, a in enumerate(arboles)]
    vistas = ver(binario, escena, salida)
    cosas = {"arboles": np.frombuffer(gzip.compress(json.dumps([a for a, _ in vistas]).encode()), dtype=np.uint8)}
    for i, (_, puntos) in enumerate(vistas):
        foto = io.BytesIO()
        Image.fromarray(puntos).save(foto, "WEBP", lossless=True, method=2)
        cosas[f"foto{i}"] = np.frombuffer(foto.getvalue(), dtype=np.uint8)
    a_medias = guardada.with_suffix(".tmp.npz")
    np.savez(a_medias, **cosas)
    a_medias.rename(guardada)
    return vistas


def distintos(a: np.ndarray, b: np.ndarray) -> np.ndarray:
    if a.shape != b.shape:
        raise RuntimeError(f"no miden lo mismo: {a.shape} y {b.shape}")
    return np.abs(a.astype(np.int16) - b.astype(np.int16)).max(axis=2) > SE_NOTA


def zonas(mascara: np.ndarray) -> list:
    """Los puntos distintos, en cajas [x, y, ancho, alto, puntos]. Lo que está a menos de una celda va junto."""
    alto, ancho = mascara.shape
    filas, columnas = -(-alto // CELDA), -(-ancho // CELDA)
    llena = np.zeros((filas * CELDA, columnas * CELDA), dtype=bool)
    llena[:alto, :ancho] = mascara
    cuentas = llena.reshape(filas, CELDA, columnas, CELDA).sum(axis=(1, 3))
    faltan = {(int(f), int(c)) for f, c in zip(*np.nonzero(cuentas), strict=True)}
    cajas = []
    while faltan:
        pila = [faltan.pop()]
        suyas = []
        while pila:
            f, c = pila.pop()
            suyas.append((f, c))
            for df, dc in itertools.product((-1, 0, 1), (-2, -1, 0, 1, 2)):
                vecina = (f + df, c + dc)
                if vecina in faltan:
                    faltan.remove(vecina)
                    pila.append(vecina)
        fs, cs = [f for f, _ in suyas], [c for _, c in suyas]
        x, y = min(cs) * CELDA, min(fs) * CELDA
        x1, y1 = min((max(cs) + 1) * CELDA, ancho), min((max(fs) + 1) * CELDA, alto)
        cajas.append([x, y, x1 - x, y1 - y, int(sum(cuentas[c] for c in suyas))])
    return sorted(cajas, key=lambda z: -z[4])


def se_ve(e: dict, vista: list) -> bool:
    x, y, w, h = e["rect"]
    return w > 0 and h > 0 and x < vista[0] and y < vista[1] and x + w > 0 and y + h > 0 and e["opacity"] > 0.02


def sin_cifras(texto: str) -> str:
    return re.sub(r"\d+([.,]\d+)*", "#", texto)


def sitio(camino: str) -> str:
    """El nombre de lo que es, sin decir cuál de todos: los últimos trozos del camino que tienen nombre."""
    # De «fila-reciente-Blender» queda «fila-reciente-·»: lo demás es de qué cosa es.
    con_nombre = [re.sub(r"[-:](?=[^a-zñ]|v\||[0-9a-f]*\d[0-9a-f]*$).*", "-·", p) for p in camino.split("/") if not p.startswith("#")]
    return sin_cifras("/".join(con_nombre[-2:]))[:90]


def cambios(antes: dict, despues: dict) -> list:
    """Lo que cambia entre los dos árboles: (clase, firma, caja antes, caja después)."""
    de = [{e["path"]: e for e in a["elements"] if se_ve(e, a["viewport"])} for a in (antes, despues)]
    # Meter algo dentro de una caja nueva cambia el camino de todo lo de dentro, y sigue siendo lo mismo: se empareja por
    # el final del camino.
    sueltos = [defaultdict(list), defaultdict(list)]
    for i in (0, 1):
        for camino in de[i]:
            if camino not in de[1 - i]:
                sueltos[i]["/".join(camino.split("/")[-3:])].append(camino)
    for fin, suyos in sueltos[0].items():
        for viejo, nuevo in zip(suyos, sueltos[1].get(fin, []), strict=False):
            de[1][viejo] = de[1].pop(nuevo)
    hay = []
    for camino in de[0].keys() - de[1].keys():
        padre = camino.rsplit("/", 1)[0]
        if padre in de[1] or padre not in de[0]:
            e = de[0][camino]
            hay.append(("falta", f"{sitio(camino)} «{sin_cifras(e.get('text') or e.get('label') or '')[:50]}»", e["rect"], None))
    for camino in de[1].keys() - de[0].keys():
        padre = camino.rsplit("/", 1)[0]
        if padre in de[0] or padre not in de[1]:
            e = de[1][camino]
            hay.append(("nuevo", f"{sitio(camino)} «{sin_cifras(e.get('text') or e.get('label') or '')[:50]}»", None, e["rect"]))
    for camino in de[0].keys() & de[1].keys():
        a, b = de[0][camino], de[1][camino]
        if a.get("text") != b.get("text"):
            dicho = f"«{sin_cifras(a.get('text') or '')[:70]}» → «{sin_cifras(b.get('text') or '')[:70]}»"
            hay.append(("texto", dicho, a["rect"], b["rect"]))
        for que in ("fill", "color", "borderColor", "textStyle", "textSize", "radius", "shadows", "blur", "backdropBlur"):
            if a.get(que) != b.get(que):
                hay.append(("aspecto", f"{sitio(camino)}: {que}", a["rect"], b["rect"]))
        va = [round(q - p) for p, q in zip(a["rect"], b["rect"], strict=True)]
        if any(abs(v) >= 1 for v in va):
            clase = "mide" if abs(va[2]) >= 1 or abs(va[3]) >= 1 else "sitio"
            hay.append((clase, f"{sitio(camino)}", a["rect"], b["rect"]))
    return hay


# Lo que se pulsa, se elige o se escribe.
MANDOS = {"button", "tab", "radio", "checkbox", "switch", "option", "link", "slider", "textbox", "searchbox", "combobox", "menuitem"}


def mandos(arbol: dict) -> Counter:
    """Los mandos de una captura, por lo que dicen. También los que quedan más abajo de lo que se ve."""
    dichos = ((e.get("role"), e.get("label") or e.get("text") or "") for e in arbol["elements"])
    return Counter(f"{papel} «{sin_cifras(dicho)[:80]}»" for papel, dicho in dichos if papel in MANDOS and dicho)


def cortados(antes: dict, despues: dict) -> list:
    """Lo que se leía entero en un renglón y ahora sale con puntos suspensivos: el mismo texto y letra, en menos ancho."""

    def de_un_renglon(e: dict) -> bool:
        return bool(e.get("text") and e.get("textSize")) and e["textSize"][1] < e["textStyle"]["lineHeight"] * 1.5

    def quien(e: dict) -> tuple:
        # Un espacio que no se parte es el mismo texto.
        return e["text"].replace("\u00a0", " "), e["textStyle"]["size"], e["textStyle"]["weight"]

    anchos = defaultdict(list)
    for e in filter(de_un_renglon, antes["elements"]):
        anchos[quien(e)].append(e["textSize"][0])
    hay = []
    for e in filter(de_un_renglon, despues["elements"]):
        suyos = anchos.get(quien(e))
        if e.get("truncate") and suyos and e["textSize"][0] < min(suyos) - 2 and se_ve(e, despues["viewport"]):
            hay.append(e["text"][:80])
    return hay


def callados(antes: dict, despues: dict) -> list:
    """Los renglones que dicen menos datos que antes: «Muy buena · 1080p · Castellano» que se queda en «Muy buena · 1080p»."""
    dichos = {e["path"]: e["text"].replace("\u00a0", " ") for e in despues["elements"] if e.get("text") and se_ve(e, despues["viewport"])}
    hay = []
    for e in antes["elements"]:
        antes_decia = (e.get("text") or "").replace("\u00a0", " ")
        dice = dichos.get(e["path"])
        if dice and " · " in antes_decia and antes_decia.startswith(f"{dice} · "):
            hay.append(f"{antes_decia[:90]} → {dice[:60]}")
    return hay


def tocan(a: list | None, z: list) -> bool:
    return a is not None and a[0] < z[0] + z[2] and z[0] < a[0] + a[2] and a[1] < z[1] + z[3] and z[1] < a[1] + a[3]


def causa(zona: list, hay: list, despues: dict) -> tuple[str, str]:
    """Por qué cambia esa zona. Lo que se dice o aparece manda sobre lo que se mueve por ello."""
    suyos = [c for c in hay if tocan(c[2], zona) or tocan(c[3], zona)]
    for clase in ("texto", "nuevo", "falta", "aspecto", "mide", "sitio"):
        de_esa = [c for c in suyos if c[0] == clase]
        if de_esa:
            # El más pequeño es el que cambia; los que lo contienen lo acompañan.
            mejor = min(de_esa, key=lambda c: ((c[3] or c[2])[2] * (c[3] or c[2])[3], c[1]))
            return clase, mejor[1]
    x, y = zona[0] + zona[2] / 2, zona[1] + zona[3] / 2
    dentro = [
        e
        for e in despues["elements"]
        if se_ve(e, despues["viewport"]) and tocan(e["rect"], [x, y, 1, 1]) and not e["path"].split("/")[-1].startswith("#")
    ]
    if not dentro:
        return "dibujo", "fondo"
    e = min(dentro, key=lambda e: e["rect"][2] * e["rect"][3])
    return "dibujo", sitio(e["path"])


def lo_que_cambia(mascaras: list, a: list, b: list) -> list:
    """Por captura, sus zonas con su causa."""
    todas = []
    for mascara, antes, despues in zip(mascaras, a, b, strict=True):
        suyas = []
        if mascara.any():
            hay = cambios(antes[0], despues[0])
            for z in zonas(mascara):
                clase, firma = causa(z, hay, despues[0])
                suyas.append({"caja": z[:4], "puntos": z[4], "clase": clase, "firma": firma})
        todas.append(suyas)
    return todas


# Las causas que ya se han visto dos veces: no son ruido, y no hace falta volver a abrir la escena por ellas.
CONFIRMADAS: set = set()


def una_escena(escena: str, antes: str, despues: str, salida: Path) -> None:
    with concurrent.futures.ThreadPoolExecutor(2) as dos:
        a, b = dos.submit(ver_la_de_antes, antes, escena, salida), dos.submit(ver, despues, escena, salida)
        a, b = a.result(), b.result()
    mascaras = [distintos(x[1], y[1]) for x, y in zip(a, b, strict=True)]
    suyas = lo_que_cambia(mascaras, a, b)
    firmas = {(z["clase"], z["firma"]) for zs in suyas for z in zs}
    ruido = [0] * len(a)
    if firmas - CONFIRMADAS:
        otra = ver(antes, escena, salida)
        sucias = [distintos(x[1], y[1]) for x, y in zip(a, otra, strict=True)]
        ruido = [int(m.sum()) for m in sucias]
        if any(ruido):
            suyas = lo_que_cambia([m & ~s for m, s in zip(mascaras, sucias, strict=True)], a, b)
        else:
            CONFIRMADAS.update(firmas)
    hechas = []
    for i, ((ancho, _), tema) in enumerate(itertools.product(MEDIDAS, TEMAS)):
        hechas.append({"escena": escena, "ancho": ancho, "tema": tema, "ruido": ruido[i], "zonas": suyas[i]})
        # Se lleva la cuenta: que quede uno de dos iguales también es que falta uno.
        hechas[-1]["faltan"] = sorted((mandos(a[i][0]) - mandos(b[i][0])).elements())
        hechas[-1]["cortados"] = cortados(a[i][0], b[i][0])
        hechas[-1]["callados"] = callados(a[i][0], b[i][0])
        hechas[-1]["nuevos"] = sorted((mandos(b[i][0]) - mandos(a[i][0])).elements())
        for cual, foto in (("a", a[i][1]), ("b", b[i][1])):
            if suyas[i]:
                Image.fromarray(foto).save(salida / "fotos" / f"{escena}-{ancho}-{tema}-{cual}.webp", quality=92, method=2)
    # Se escribe entero o nada: lo que hay en `hechas` está acabado.
    fichero = salida / "hechas" / f"{escena}.json"
    fichero.with_suffix(".tmp").write_text(json.dumps(hechas, ensure_ascii=False))
    fichero.with_suffix(".tmp").rename(fichero)


def escenas_de(binario: str) -> list[str]:
    dicho = subprocess.run([binario, "--list-scenes"], capture_output=True, text=True, check=True, timeout=TOPE_DE_ESPERA)
    return dicho.stdout.split()


def comparar(o: argparse.Namespace) -> int:
    # Si la paran a medias, que no se quede ninguna app detrás.
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
    Visor.con_material = o.con_material
    Visor.letra = o.letra
    if o.medidas:
        MEDIDAS[:] = [tuple(int(n) for n in m.split("x")) for m in o.medidas.split(",")]
    if o.temas:
        TEMAS[:] = o.temas.split(",")
    salida = o.salida.resolve()
    if len(str(salida)) > 80:
        sys.exit("la ruta de SALIDA es demasiado larga para un socket: usa una más corta")
    for sub in (TEMPORAL, "hechas", "fotos", "antes"):
        (salida / sub).mkdir(parents=True, exist_ok=True)
    (salida / "caja.sb").write_text(CAJA)
    de_antes, de_ahora = escenas_de(o.antes), escenas_de(o.despues)
    (salida / "escenas.json").write_text(json.dumps({"antes": de_antes, "despues": de_ahora}))
    ambas = [e for e in de_ahora if e in set(de_antes)]
    if o.escenas:
        ambas = o.escenas.split(",")
    elif o.muestra:
        ambas = [e for e in MUESTRA if e in set(ambas)]
    parte, partes = (int(n) for n in o.parte.split("/"))
    ambas = ambas[parte - 1 :: partes]
    faltan = [e for e in ambas if not (salida / "hechas" / f"{e}.json").exists()]
    print(f"{len(ambas)} escenas, {len(faltan)} por hacer", flush=True)
    mal = 0
    empieza = time.monotonic()
    grupo = concurrent.futures.ThreadPoolExecutor(o.a_la_vez)
    try:
        encargos = {grupo.submit(una_escena, e, o.antes, o.despues, salida): e for e in faltan}
        for n, hecho in enumerate(concurrent.futures.as_completed(encargos), 1):
            try:
                hecho.result()
            except ConVentana:
                raise
            except Exception as fallo:  # Una escena que no se deja no para las demás: se cuenta al final.
                mal += 1
                print(f"  «{encargos[hecho]}» sin comparar: {fallo}", flush=True)
            if n % 20 == 0:
                print(f"  {n} de {len(faltan)}, {time.monotonic() - empieza:.0f} s", flush=True)
    finally:
        grupo.shutdown(wait=False, cancel_futures=True)
        for visor in list(Visor.vivos):
            visor.cerrar()
    return 1 if mal else 0


def lamina(donde: Path, salida: Path, muestras: list) -> None:
    """Recortes de una causa: a la izquierda antes, a la derecha después."""
    filas = []
    for m in muestras:
        x, y, w, h = m["caja"]
        fotos = [Image.open(salida / "fotos" / f"{m['escena']}-{m['ancho']}-{m['tema']}-{c}.webp") for c in "ab"]
        total = fotos[0].size
        ancho, alto = min(max(w + 80, 460), 760, total[0]), min(max(h + 60, 150), 460, total[1])
        x0 = int(min(max(0, x + w / 2 - ancho / 2), total[0] - ancho))
        y0 = int(min(max(0, y + min(h, alto) / 2 - alto / 2), total[1] - alto))
        filas.append((m, [f.crop((x0, y0, x0 + ancho, y0 + alto)) for f in fotos], (x - x0, y - y0, w, h)))
    mide = max(r[0].width for _, r, _ in filas) * 2 + 30, sum(r[0].height + 34 for _, r, _ in filas) + 10
    hoja = Image.new("RGB", mide, "#777")
    pluma = ImageDraw.Draw(hoja)
    alto = 8
    for m, recortes, (x, y, w, h) in filas:
        pluma.text((10, alto), f"{m['escena']} {m['ancho']} {m['tema']}", fill="white")
        for i, r in enumerate(recortes):
            izquierda = 10 + i * (mide[0] // 2)
            hoja.paste(r, (izquierda, alto + 16))
            caja = [izquierda + x - 3, alto + 13 + y, izquierda + x + w + 2, alto + 18 + y + h]
            pluma.rectangle([max(izquierda, caja[0]), max(alto + 16, caja[1]), min(izquierda + r.width - 1, caja[2]), min(alto + 15 + r.height, caja[3])], outline="#ff2d8a")
        alto += recortes[0].height + 34
    hoja.save(donde)


def juntar(o: argparse.Namespace) -> int:
    salida = o.salida.resolve()
    hechas = [c for f in sorted((salida / "hechas").glob("*.json")) for c in json.loads(f.read_text())]
    listas = json.loads((salida / "escenas.json").read_text())
    por_causa: dict = defaultdict(list)
    for c in hechas:
        for z in c["zonas"]:
            por_causa[z["clase"], z["firma"]].append({**{k: c[k] for k in ("escena", "ancho", "tema")}, **z})
    laminas = salida / "laminas"
    laminas.mkdir(exist_ok=True)
    for vieja in laminas.glob("*.png"):
        vieja.unlink()
    capturas = lambda zs: len({(z["escena"], z["ancho"], z["tema"]) for z in zs})
    orden = sorted(por_causa.items(), key=lambda x: (-capturas(x[1]), x[0]))
    cambian = [c for c in hechas if c["zonas"]]
    comparadas = {c["escena"] for c in hechas}
    sin_mirar = sorted(set(listas["antes"]) & set(listas["despues"]) - comparadas)
    lineas = [
        f"{len(comparadas)} escenas y {len(hechas)} capturas comparadas; {len(cambian)} cambian, en {len({c['escena'] for c in cambian})} escenas.",
        f"Con ruido descartado: {sum(1 for c in hechas if c['ruido'])} capturas.",
        f"Sin comparar: {len(sin_mirar)} escenas. {', '.join(sin_mirar[:20])}.",
        f"Solo están en la de ahora: {', '.join(e for e in listas['despues'] if e not in set(listas['antes'])) or 'ninguna'}.",
        f"Ya no están: {', '.join(e for e in listas['antes'] if e not in set(listas['despues'])) or 'ninguna'}.",
        "",
        "| n.º | clase | qué cambia | capturas | escenas | anchos | puntos | por ejemplo |",
        "|---|---|---|---|---|---|---|---|",
    ]
    for n, ((clase, firma), zs) in enumerate(orden, 1):
        escenas = Counter(z["escena"] for z in zs)
        anchos = ", ".join(str(a) for a in sorted({z["ancho"] for z in zs}, reverse=True))
        mayor = sorted(zs, key=lambda z: -z["puntos"])
        firma = firma.replace("|", "¦").replace("\n", " ")
        ejemplo = ", ".join(e for e, _ in escenas.most_common(3))
        lineas.append(f"| {n} | {clase} | {firma} | {capturas(zs)} | {len(escenas)} | {anchos} | {mayor[0]['puntos']} | {ejemplo} |")
        # De escenas distintas, para ver si es lo mismo en todas.
        vistas: list = []
        for z in mayor:
            if len(vistas) < 3 and z["escena"] not in {v["escena"] for v in vistas}:
                vistas.append(z)
        lamina(laminas / f"{n:04}-{clase}.png", salida, vistas)
    for que, titulo in (("cortados", "Se leía entero y ahora sale cortado"), ("callados", "Dicen menos que antes"), ("faltan", "Mandos que ya no están"), ("nuevos", "Mandos nuevos")):
        donde: dict = defaultdict(set)
        for c in hechas:
            for m in set(c.get(que, ())):
                donde[m].add((c["escena"], c["ancho"]))
        lineas += ["", f"## {titulo}: {len(donde)}", ""]
        for m, sitios in sorted(donde.items(), key=lambda x: (-len(x[1]), x[0])):
            suyas = sorted({e for e, _ in sitios})
            medidas = ", ".join(str(a) for a in sorted({a for _, a in sitios}, reverse=True))
            lineas.append(f"- {m}: {len(suyas)} escenas ({medidas}); {', '.join(suyas[:4])}")
    (salida / "causas.md").write_text("\n".join(lineas) + "\n")
    print("\n".join(lineas[:5]))
    print(f"{len(orden)} causas en {salida / 'causas.md'}")
    return 0


# Dónde se dice lo que hay de cada cosa. Lo primero es el archivo; lo segundo, desde dónde y hasta dónde se mira, o nada
# si es entero; lo tercero, cómo se llama cada una.
INVENTARIO = {
    "fuente": [("undaload-ui/src/consultor.rs", r"const FUENTES.*?^\];", r"SourceKind::(\w+)"), ("undaload-sources/src/source.rs", r"pub enum SourceKind \{.*?^\}", r"^    (\w+)")],
    "categoría": [("undaload-sources/src/category.rs", r"pub enum Category \{.*?^\}", r"^    (\w+)")],
    "pantalla": [("undaload-ui/src/state.rs", r"pub enum Pantalla \{.*?^\}", r"^    (\w+)")],
    "cuadro": [("undaload-ui/src/state.rs", r"pub enum Dialogo \{.*?^\}", r"^    (\w+)")],
    "sitio de la Biblioteca": [("undaload-ui/src/biblioteca.rs", r"pub enum (?:Sitio|Vista) \{.*?^\}", r"^    (\w+)")],
    "clase de la Biblioteca": [("undaload-ui/src/biblioteca/lectura.rs", r"pub enum Clase \{.*?^\}", r"^    (\w+)")],
    "sitio de Música": [("undaload-ui/src/musica.rs", r"pub enum Sitio \{.*?^\}", r"^    (\w+)")],
    "apartado de Ajustes": [("undaload-ui/src/vista/ajustes.rs", r"pub enum Apartado \{.*?^\}", r"^    (\w+)")],
    "orden": [("undaload-ui/src/ordenes.rs", None, r"^\s*orden\(\s*\"([^\"]+)\"")],
    "orden del navegador": [("undaload-ui/src/navegador/mandos.rs", None, r"^\s*orden\(\s*\"([^\"]+)\"")],
    "orden de un menú": [("undaload-ui/src/menus/tabla.rs", None, r"verbo\(\"([^\"]+)\"")],
    "menú": [("undaload-ui/src/menus/sobre.rs", r"pub\(crate\) enum Sobre \{.*?^\}", r"^    (\w+)")],
    "mando del reproductor": [("undaload-ui/src/reproduccion/mandos.rs", None, r"mando\(\s*\"([^\"]+)\"")],
    "ajuste": [("undaload-ui/src/agente/ajustes.rs", None, r"^\s*id: \"([^\"]+)\"")],
    "herramienta del asistente": [("undaload-brain/src/agente/orden.rs", None, r"\"name\": \"([^\"]+)\"")],
    "escena": [("undaload-ui/src/escenas.rs", None, r"^\s*\(?\s*\"([a-z0-9-]+)\",\s"), ("undaload-ui/src/navegador/escenas.rs", None, r"^\s*\(\"([a-z0-9-]+)\",\s")],
}


def inventario(arbol: Path) -> dict[str, set[str]]:
    hay = {}
    for que, sitios in INVENTARIO.items():
        suyas: set[str] = set()
        for archivo, trozo, cada in sitios:
            texto = (arbol / "crates" / archivo).read_text()
            if trozo:
                texto = "\n".join(re.findall(trozo, texto, re.S | re.M))
            suyas.update(re.findall(cada, texto, re.M))
        if not suyas:
            # Un archivo que ha cambiado de forma no puede pasar por «no falta nada».
            sys.exit(f"no encuentro ninguna «{que}» en {arbol}: hay que poner al día INVENTARIO")
        hay[que] = suyas
    return hay


def falta(o: argparse.Namespace) -> int:
    antes, ahora = inventario(o.antes), inventario(o.despues)
    aposta = set(o.aposta)
    mal = 0
    for que, suyas in antes.items():
        perdidas = {x for x in suyas - ahora[que] if f"{que}:{x}" not in aposta}
        mal += len(perdidas)
        nuevas = len(ahora[que] - suyas)
        print(f"{que}: {len(suyas)} antes, {len(ahora[que])} ahora, {nuevas} nuevas" + (f". FALTAN {len(perdidas)}: {', '.join(sorted(perdidas))}" if perdidas else ""))
    print("No falta nada." if not mal else f"Faltan {mal} cosas de la instalada: no puede salir así.")
    return 1 if mal else 0


def main() -> int:
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ordenes = p.add_subparsers(required=True)
    c = ordenes.add_parser("comparar")
    c.add_argument("antes")
    c.add_argument("despues")
    c.add_argument("salida", type=Path)
    c.add_argument("--parte", default="1/1", help="n/total")
    c.add_argument("--escenas", help="solo esas, con comas")
    c.add_argument("--muestra", action="store_true", help="solo lo que más se usa, con las copias de una obra abiertas")
    c.add_argument("--a-la-vez", type=int, default=2, help="escenas; cada una son hasta dos apps")
    c.add_argument("--medidas", help="en vez de las de siempre, como «1512x982,390x844»; con otra SALIDA")
    c.add_argument("--temas", help="solo «dark» o solo «light»")
    c.add_argument("--letra", default="1", help="cuánto crece el texto en macOS, como 1.6; con otra SALIDA")
    c.add_argument("--con-material", action="store_true", help="con el escritorio de muestra detrás: desde la 63, si las dos lo pintan")
    c.set_defaults(hacer=comparar)
    j = ordenes.add_parser("juntar")
    j.add_argument("salida", type=Path)
    j.set_defaults(hacer=juntar)
    f = ordenes.add_parser("falta")
    f.add_argument("antes", type=Path)
    f.add_argument("despues", type=Path)
    f.add_argument("--aposta", nargs="*", default=[], help="lo quitado a propósito, como «fuente:Kenney»")
    f.set_defaults(hacer=falta)
    o = p.parse_args()
    return o.hacer(o)


if __name__ == "__main__":
    sys.exit(main())
