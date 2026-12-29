#!/usr/bin/env python3
"""Lo que Engram lleva dentro, con sus licencias: como va en la app, hay que darlas con ella.

    scripts/licencias_engram.py ENGRAM    # el programa de sus autores. Rehace licencias/engram.json

Go deja escrito en el programa qué bibliotecas lleva y en qué versión. Los textos se traen de `proxy.golang.org`, de esa misma versión.
"""

import io
import json
import re
import sys
import urllib.request
import zipfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

RAIZ = Path(__file__).resolve().parent.parent
SALE = RAIZ / "licencias/engram.json"
VERSION = re.search(
    r'VERSION: &str = "([^"]+)"', (RAIZ / "crates/undaload-engines/src/componentes/apuntes.rs").read_text("utf-8")
)[1]
NOMBRES = re.compile(r"(LICEN[CS]E|COPYING|NOTICE)[^/]*", re.I)
# Los del dibujo de su página y los de sus pruebas no van en el programa.
FUERA = re.compile(r"(^|/)(testdata/|LICENSE-LOGO$)")
CLASES = (
    ("MIT", "Permission is hereby granted, free of charge"),
    ("Apache-2.0", "Apache License"),
    ("BSD-3-Clause", "Redistribution and use in source and binary forms"),
)


def traer(url: str) -> bytes:
    with urllib.request.urlopen(url, timeout=90) as r:
        return r.read()


def clase(nombre: str, texto: str) -> str:
    seguido = " ".join(texto.split())
    if "GNU " in seguido or "Mozilla Public" in seguido:
        sys.exit(f"{nombre}: licencia no admitida")
    if "SQLite" in seguido and "public domain" in seguido:
        return "Dominio público"
    for id_, marca in CLASES:
        if marca in seguido:
            # «Neither the name…»: sin esa frase es la de dos cláusulas.
            if id_ == "BSD-3-Clause" and not re.search(r"neither the name|names? of .{0,60}contributors", seguido, re.I):
                return "BSD-2-Clause"
            return id_
    sys.exit(f"{nombre}: no se reconoce su licencia")


def de_una(modulo: str, version: str) -> list[tuple[str, str, dict]]:
    escrito = re.sub("[A-Z]", lambda x: "!" + x[0].lower(), modulo)
    paquete = zipfile.ZipFile(io.BytesIO(traer(f"https://proxy.golang.org/{escrito}/@v/{version}.zip")))
    raiz = f"{modulo}@{version}/"
    suyos = [n.removeprefix(raiz) for n in paquete.namelist()]
    suyos = [n for n in suyos if NOMBRES.fullmatch(n.rsplit("/", 1)[-1]) and not n.endswith(".go") and not FUERA.search(n)]
    if not suyos:
        sys.exit(f"{modulo}: sin licencia")
    pieza = {"nombre": modulo, "version": version.removeprefix("v"), "autores": [], "web": f"https://pkg.go.dev/{modulo}"}
    return [(clase(f"{modulo}/{n}", t), t, pieza) for n in sorted(suyos) for t in [paquete.read(raiz + n).decode("utf-8")]]


def main() -> None:
    programa = Path(sys.argv[1]).read_bytes()
    # Lo del final del texto que Go mete en el programa: «dep  módulo  versión  suma».
    modulos = sorted({(a.decode(), b.decode()) for a, b in re.findall(rb"dep\t([!-~]+)\t(v[!-~]+)", programa)})
    go = re.search(rb"go(1\.\d+(?:\.\d+)?)", programa)[1].decode()
    if f"v{VERSION}".encode() not in programa and VERSION.encode() not in programa:
        sys.exit(f"ese no es el Engram {VERSION}")
    if len(modulos) < 10:
        sys.exit("no se lee qué bibliotecas lleva")
    todo = [
        (
            "BSD-3-Clause",
            traer(f"https://raw.githubusercontent.com/golang/go/go{go}/LICENSE").decode(),
            {"nombre": "Go", "version": go, "autores": ["The Go Authors"], "web": "https://go.dev"},
        ),
        (
            "MIT",
            (RAIZ / "licencias/aparte/engram.txt").read_text("utf-8"),
            {
                "nombre": "Engram",
                "version": f"{VERSION}, sin cambios",
                "autores": ["Alan Buscaglia"],
                "web": "https://github.com/Gentleman-Programming/engram",
            },
        ),
    ]
    with ThreadPoolExecutor(8) as varios:
        for suyos in varios.map(lambda m: de_una(*m), modulos):
            todo += suyos
    # La de yaml.v3 dice que parte es Apache-2.0 y no trae el texto, que esa licencia pide dar.
    apache = next(t for l, t, _ in todo if l == "Apache-2.0" and "TERMS AND CONDITIONS" in t)
    con_texto = {p["nombre"] for l, t, p in todo if t == apache}
    nombrada = [p for l, t, p in todo if "Apache License" in t and p["nombre"] not in con_texto]
    todo += [("Apache-2.0", apache, p) for i, p in enumerate(nombrada) if p not in nombrada[:i]]

    datos = {"version": VERSION, "textos": []}
    for licencia, texto, pieza in todo:
        texto = "\n".join(linea.rstrip() for linea in texto.strip().splitlines())
        igual = next((t for t in datos["textos"] if (t["id"], t["texto"]) == (licencia, texto)), None)
        if igual is None:
            igual = {"id": licencia, "texto": texto, "piezas": []}
            datos["textos"].append(igual)
        if pieza not in igual["piezas"]:
            igual["piezas"].append(pieza)
    SALE.write_text(json.dumps(datos, ensure_ascii=False, indent=1) + "\n", "utf-8")
    print(f"{SALE.relative_to(RAIZ)}: Engram {VERSION}, Go {go} y {len(modulos)} bibliotecas, {len(datos['textos'])} textos")


if __name__ == "__main__":
    main()
