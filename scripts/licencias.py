#!/usr/bin/env python3
"""Lista de licencias del código ajeno que va dentro de la app, para Ajustes › Licencias.

    scripts/licencias.py              # la genera en licencias/lista.json.gz, y la de fuera en aparte.json.gz
    scripts/licencias.py --comprobar  # falla si está desfasada o hay una licencia no admitida

La saca cargo-about de `Cargo.lock` y se le suma lo copiado en `vendor/`. Qué se admite está en
`licencias/about.toml`. Los programas que la app descarga aparte están en `licencias.rs`; aquí se juntan sus textos.
"""

import gzip
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

VERSION = "0.9.3"
RAIZ = Path(__file__).resolve().parent.parent
CONFIG = RAIZ / "licencias/about.toml"
LISTA = RAIZ / "licencias/lista.json.gz"
SUELTAS = RAIZ / "licencias/aparte.json.gz"
ENGRAM = RAIZ / "crates/undaload-engines/src/componentes/apuntes.rs"
NOMBRES = ("LICENSE*", "LICENCE*", "COPYING*")
# Código adaptado a mano, que no llega como dependencia: qué es y dónde está su licencia.
ADAPTADO = [
    (
        "MIT",
        RAIZ / "licencias/tern.txt",
        {
            "nombre": "tern",
            "version": "fa39da5, material de vidrio adaptado",
            "autores": ["Stencil Labs, Inc."],
            "web": "https://github.com/stencil-hq/tern",
        },
    ),
    (
        "MIT",
        RAIZ / "licencias/anime4k.txt",
        {
            "nombre": "Anime4K",
            "version": "4.0, dos sombreadores sin cambios",
            "autores": ["bloc97"],
            "web": "https://github.com/bloc97/Anime4K",
        },
    ),
    (
        "BSD-3-Clause",
        RAIZ / "licencias/ymfm.txt",
        {
            "nombre": "ymfm",
            "version": "los chips YM2151, YM2413 y ADPCM, pasados a Rust",
            "autores": ["Aaron Giles"],
            "web": "https://github.com/aaronsgiles/ymfm",
        },
    ),
    (
        "BSD-3-Clause",
        RAIZ / "licencias/mame-scsp.txt",
        {
            "nombre": "MAME (SCSP)",
            "version": "el chip de sonido de la Saturn y su procesador de efectos, pasados a Rust",
            "autores": ["ElSemi", "R. Belmont"],
            "web": "https://github.com/mamedev/mame",
        },
    ),
    (
        "BSD-3-Clause",
        RAIZ / "licencias/hivelytracker.txt",
        {
            "nombre": "HivelyTracker",
            "version": "f393ca7, el reproductor, pasado a Rust",
            "autores": ["Pete Gordon"],
            "web": "https://github.com/pete-gordon/hivelytracker",
        },
    ),
    (
        "MIT",
        RAIZ / "licencias/libxmp.txt",
        {
            "nombre": "libxmp",
            "version": "5c63c2f, la lectura de los módulos MED, DBM y PTM, pasada a Rust",
            "autores": ["Claudio Matsuoka", "Hipolito Carraro Jr"],
            "web": "https://github.com/libxmp/libxmp",
        },
    ),
    # Las tres van dentro de `stet`, el intérprete de PostScript, y no son suyas.
    (
        "OFL-1.1",
        RAIZ / "licencias/letras-urw.txt",
        {
            "nombre": "Letras base de URW++",
            "version": "2.0, las 35 de PostScript, sin cambios",
            "autores": ["(URW)++ Design & Development"],
            "web": "https://github.com/twardoch/urw-core35-fonts",
        },
    ),
    (
        "BSD-3-Clause",
        RAIZ / "licencias/adobe-letras.txt",
        {
            "nombre": "Adobe Glyph List",
            "version": "2.0, sin cambios",
            "autores": ["Adobe"],
            "web": "https://github.com/adobe-type-tools/agl-aglfn",
        },
    ),
    (
        "BSD-3-Clause",
        RAIZ / "licencias/adobe-cmap.txt",
        {
            "nombre": "CMap de Adobe",
            "version": "tablas de letras asiáticas",
            "autores": ["Adobe"],
            "web": "https://github.com/adobe-type-tools/cmap-resources",
        },
    ),
    (
        "OFL-1.1",
        RAIZ / "licencias/fredoka.txt",
        {
            "nombre": "Fredoka",
            "version": "2.001, un grosor y los signos del español, con otro nombre",
            "autores": ["The Fredoka Project Authors"],
            "web": "https://github.com/hafontia/Fredoka-One",
        },
    ),
    (
        "OFL-1.1",
        RAIZ / "licencias/opendyslexic.txt",
        {
            "nombre": "OpenDyslexic",
            "version": "2019, sin cambios",
            "autores": ["Abbie Gonzalez"],
            "web": "https://opendyslexic.org",
        },
    ),
    (
        "CC-BY-4.0",
        RAIZ / "licencias/db-ip-lite-2026-12.txt",
        {
            "nombre": "DB-IP Lite (país)",
            "version": "2026-12, base incluida sin modificar",
            "autores": ["DB-IP.com"],
            "web": "https://db-ip.com/db/lite.php",
        },
    ),
    # Lo mismo, con `scripts/dominios.py`.
    (
        "MPL-2.0",
        RAIZ / "licencias/aparte/mpl-2.0.txt",
        {
            "nombre": "Lista de dominios públicos",
            "version": "2026-12-23",
            "autores": ["Mozilla y quienes la mantienen"],
            "web": "https://publicsuffix.org",
        },
    ),
    # La versión es la fecha que lleva dentro la lista: `scripts/titulos.py` la cambia, y una prueba mira que coincidan.
    (
        "CC0-1.0",
        RAIZ / "licencias/cc0-1.0.txt",
        {
            "nombre": "Títulos de Wikidata",
            "version": "2026-12-27",
            "autores": ["Quienes escriben en Wikidata"],
            "web": "https://www.wikidata.org/wiki/Wikidata:Licensing",
        },
    ),
    (
        "CC-BY-4.0",
        RAIZ / "licencias/cc-by-4.0.txt",
        {
            "nombre": "recompiled-games-list",
            "version": "23-12-2026, para encontrar juegos rehechos; cada uno se comprobó y se completó aparte",
            "autores": ["wangxiaoxiang5599"],
            "web": "https://github.com/wangxiaoxiang5599/recompiled-games-list",
        },
    ),
]
# Lo que se descarga de su sitio y no va dentro: con qué textos. Los nombres son los de `licencias.rs`.
APARTE = {
    "aMule": ["gpl-2.0"],
    "ClamAV": ["clamav"],
    "mpv": ["gpl-3.0"],
    "FFmpeg": ["gpl-3.0"],
    "yt-dlp": ["ytdlp", "gpl-3.0"],
    "Deno": ["deno"],
    "7-Zip": ["7zip", "lgpl-2.1"],
    "gallery-dl": ["gpl-2.0"],
    "Python": ["python"],
    "Requests": ["apache-2.0"],
    "urllib3": ["urllib3"],
    "idna": ["idna"],
    "certifi": ["certifi", "mpl-2.0"],
    "charset-normalizer": ["charset"],
    "cua-driver": ["cua"],
    "Blood Browser": ["blood"],
    "Engram": ["engram"],
    "i2pd": ["i2pd"],
    "OpenSSL": ["apache-2.0"],
    "Boost": ["boost"],
    "Splash": ["apache-2.0"],
    "Qwen4 35B": ["apache-2.0"],
    "Nanbeige4.3 3B": ["apache-2.0"],
    "DFlash 2": ["apache-2.0"],
    "llama.cpp": ["llama"],
    "EmbeddingGemma 2": ["apache-2.0"],
    "ScummVM": ["gpl-3.0"],
    "Mast": ["agpl-3.0"],
    "EasyList": ["easylist", "gpl-3.0"],
}
# Una frase que solo está en el texto de cada una.
MARCAS = {
    "Apache-2.0": "Apache License Version 2.0",
    "MIT": "Permission is hereby granted, free of charge",
    "BSD-3-Clause": "Redistribution and use in source and binary forms",
}


def cargo_about() -> str:
    """cargo-about con la versión fijada: otra podría ordenar o elegir los textos de otro modo."""
    carpeta = Path(os.environ.get("CARGO_TARGET_DIR", RAIZ / "target")) / "herramientas"
    for posible in (os.environ.get("CARGO_ABOUT"), carpeta / "bin/cargo-about", shutil.which("cargo-about")):
        if posible and Path(posible).is_file():
            version = subprocess.run([posible, "--version"], capture_output=True, text=True).stdout
            if version.split()[-1:] == [VERSION]:
                return str(posible)
    print(f"instalando cargo-about {VERSION} en {carpeta}", file=sys.stderr)
    subprocess.run(
        ["cargo", "install", "--locked", "--features", "cli", "--root", carpeta, f"cargo-about@{VERSION}"],
        check=True,
    )
    return str(carpeta / "bin/cargo-about")


def leer(carpeta: Path, licencia: str) -> str | None:
    """El texto de `licencia` que hay en `carpeta`. Un repositorio puede tener varias."""
    marca = MARCAS.get(licencia)
    textos = {f.read_text("utf-8") for patron in NOMBRES for f in carpeta.glob(patron) if f.is_file()}
    textos = {t for t in textos if marca and marca in " ".join(t.split())}
    return textos.pop() if len(textos) == 1 else None


def del_repositorio(manifiesto: Path, licencia: str) -> str | None:
    """Lo que viene de git suele tener la licencia en la raíz del repositorio y no en cada crate."""
    if "/git/checkouts/" not in str(manifiesto):
        return None
    for carpeta in manifiesto.parents:
        if texto := leer(carpeta, licencia):
            return texto
        if (carpeta / ".git").exists():
            return None
    return None


def nombres(autores: list[str]) -> list[str]:
    """Los autores sin su correo."""
    limpios = [re.sub(r"\s*<[^>]*>", "", a).strip() for a in autores]
    return [a for a in limpios if a and "@" not in a]


def de_git(origen: str | None) -> str:
    """`git+https://sitio/repo?rev=…#…` → `https://sitio/repo`."""
    return re.split(r"[?#]", origen.removeprefix("git+"))[0] if (origen or "").startswith("git+") else ""


# Los programas nuestros que van dentro de la app: cada uno, con su `Cargo.lock`.
PROGRAMAS = [("undaload", RAIZ), ("undaload-extension", RAIZ / "crates/undaload-extension")]


def cargo(*orden: str, en: Path = RAIZ) -> str:
    fin = subprocess.run(
        ["cargo", *orden, "--locked", "--offline"], cwd=en, capture_output=True, text=True
    )
    if fin.returncode != 0:
        sys.exit(fin.stderr)
    return fin.stdout


def ajenos_en(programa: str, en: Path) -> list[dict]:
    """Lo que cargo compila dentro de ese programa, sin lo nuestro ni lo que solo usan las pruebas."""
    datos = json.loads(cargo("metadata", "--format-version", "1", en=en))
    propios = set(datos["workspace_members"])
    dentro = set()
    for destino in tomllib.loads(CONFIG.read_text("utf-8"))["targets"]:
        arbol = cargo(
            *("tree", "-p", programa, "-e", "normal", "--target", destino),
            *("--prefix", "none", "--format", "{p}"),
            en=en,
        )
        # «nombre v1.2.3 (origen)»
        dentro |= {tuple(linea.split()[:2]) for linea in arbol.splitlines() if linea}
    return [
        p
        for p in datos["packages"]
        if (p["name"], f"v{p['version']}") in dentro and p["id"] not in propios
    ]


def segun_cargo_about(manifiesto: Path) -> list[dict]:
    with tempfile.TemporaryDirectory() as temporal:
        salida = Path(temporal) / "about.json"
        fin = subprocess.run(
            [cargo_about(), "generate", "--locked", "--offline", "--fail", "--format", "json"]
            + ["-m", manifiesto, "-c", CONFIG, "-o", salida],
            capture_output=True,
            text=True,
        )
        if fin.returncode != 0:
            sys.exit(f"{fin.stderr}\nLas licencias admitidas están en {CONFIG.relative_to(RAIZ)}")
        return json.loads(salida.read_text("utf-8"))["licenses"]


def generar() -> list[dict]:
    textos: dict[tuple[str, str], dict] = {}

    def anotar(licencia: str, nombre: str, texto: str, pieza: dict) -> None:
        texto = limpio(texto)
        entrada = textos.setdefault((licencia, texto), {"id": licencia, "nombre": nombre, "piezas": []})
        if pieza not in entrada["piezas"]:
            entrada["piezas"].append(pieza)

    for licencia in (l for nombre, _ in PROGRAMAS for l in segun_cargo_about(RAIZ / f"crates/{nombre}/Cargo.toml")):
        for uso in licencia["used_by"]:
            crate = uso["crate"]
            texto = licencia["text"]
            if licencia.get("source_path") is None:
                # El crate no trae el archivo: se pone el de su repositorio o el texto de la licencia
                # con sus autores.
                texto = del_repositorio(Path(crate["manifest_path"]), licencia["id"]) or re.sub(
                    r"(?im)^.*<(year|copyright holders|owner)>.*$",
                    "Copyright de sus autores, que figuran arriba.",
                    texto,
                )
            pieza = {
                "nombre": crate["name"],
                "version": crate["version"],
                "autores": nombres(crate["authors"]),
                "web": crate.get("repository") or crate.get("homepage") or de_git(crate["source"]),
            }
            anotar(licencia["id"], licencia["name"], texto, pieza)

    # cargo-about calla lo que lleva `publish = false`: lo copiado en `vendor/` y parte de lo que viene
    # de git.
    admitidas = tomllib.loads(CONFIG.read_text("utf-8"))["accepted"]
    puestas = {(p["nombre"], p["version"]) for e in textos.values() for p in e["piezas"]}
    for paquete in (p for nombre, en in PROGRAMAS for p in ajenos_en(nombre, en)):
        if (paquete["name"], paquete["version"]) in puestas:
            continue
        manifiesto = Path(paquete["manifest_path"])
        copiado = manifiesto.is_relative_to(RAIZ / "vendor")
        licencia = next((o for o in (paquete["license"] or "").split(" OR ") if o in admitidas), None)
        texto = licencia and (leer(manifiesto.parent, licencia) or del_repositorio(manifiesto, licencia))
        if not licencia or not texto:
            sys.exit(f"{paquete['name']}: licencia no admitida o sin su texto: «{paquete['license']}»")
        pieza = {
            "nombre": paquete["name"],
            "version": paquete["version"] + (", modificada" if copiado else ""),
            "autores": nombres(paquete["authors"]),
            "web": paquete["repository"] or de_git(paquete["source"]),
        }
        anotar(licencia, licencia, texto, pieza)
        aviso = manifiesto.parent / "NOTICE"
        if aviso.is_file():
            anotar(licencia, licencia, aviso.read_text("utf-8"), pieza)

    for licencia, texto, pieza in ADAPTADO:
        anotar(licencia, "MIT License", texto.read_text("utf-8"), pieza)

    # Engram va dentro tal cual lo publican, con las bibliotecas que lleva compiladas.
    engram = json.loads((RAIZ / "licencias/engram.json").read_text("utf-8"))
    if f'VERSION: &str = "{engram["version"]}"' not in ENGRAM.read_text("utf-8"):
        sys.exit("licencias/engram.json es de otra versión de Engram: scripts/licencias_engram.py")
    for suya in engram["textos"]:
        for pieza in suya["piezas"]:
            anotar(suya["id"], suya["id"], suya["texto"], pieza)

    lista = [{**entrada, "texto": texto} for (_, texto), entrada in textos.items()]
    for entrada in lista:
        entrada["piezas"].sort(key=lambda p: (p["nombre"], p["version"]))
    return sorted(lista, key=lambda e: (e["id"], e["piezas"][0]["nombre"], e["texto"]))


def limpio(texto: str) -> str:
    return "\n".join(linea.rstrip() for linea in texto.strip().splitlines())


def sueltas() -> dict:
    """Cada texto una vez, y cuáles lleva cada cosa."""
    textos = {f.stem: limpio(f.read_text("utf-8")) for f in sorted((RAIZ / "licencias/aparte").glob("*.txt"))}
    usados = {t for suyos in APARTE.values() for t in suyos}
    if usados != set(textos):
        sys.exit(f"licencias/aparte no casa con APARTE: {', '.join(sorted(usados ^ set(textos)))}")
    return {"textos": textos, "de": APARTE}


def guardar(ruta: Path, datos: object) -> None:
    ruta.write_bytes(gzip.compress(json.dumps(datos, ensure_ascii=False, separators=(",", ":")).encode(), 9, mtime=0))


def guardado(ruta: Path) -> object:
    return json.loads(gzip.decompress(ruta.read_bytes())) if ruta.is_file() else []


def piezas(lista: list[dict]) -> set[str]:
    return {f"{p['nombre']} {p['version']} ({e['id']})" for e in lista for p in e["piezas"]}


def main() -> None:
    lista = generar()
    if sys.argv[1:] == ["--comprobar"]:
        guardada = guardado(LISTA)
        if guardada != lista:
            faltan, sobran = piezas(lista) - piezas(guardada), piezas(guardada) - piezas(lista)
            for signo, nombres in (("+", faltan), ("-", sobran)):
                for nombre in sorted(nombres):
                    print(f"{signo} {nombre}", file=sys.stderr)
            sys.exit("La lista de licencias está desfasada: ejecuta scripts/licencias.py")
        if guardado(SUELTAS) != sueltas():
            sys.exit("Los textos de lo que se descarga aparte están desfasados: ejecuta scripts/licencias.py")
        print(f"licencias: {len(piezas(lista))} piezas, todas admitidas y al día")
        return
    guardar(LISTA, lista)
    guardar(SUELTAS, sueltas())
    print(f"{LISTA.relative_to(RAIZ)}: {len(piezas(lista))} piezas, {len(lista)} textos, {LISTA.stat().st_size} bytes")


if __name__ == "__main__":
    main()
