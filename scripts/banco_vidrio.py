#!/usr/bin/env python3
"""Banco del vidrio: pinta la interfaz sobre un escritorio dado, sin abrir ventanas.

    scripts/banco_vidrio.py SALIDA [--escenas inicio,anadir] [--fondos terminal,foto] [--temas dark,light]
                            [--identidades marea,coral] [--niveles 0,0.6,1] [--anchos 1120,390] [--escala 2]

El visor da la interfaz con su transparencia (`UNDALOAD_SIN_FONDO`) y aquí se pone detrás el
escritorio con los mismos filtros que macOS: desenfoque, matriz de color y freno de luces. La
cuenta está en `transparencia.rs` y se comprueba contra los filtros de verdad con
`scripts/filtros_macos.swift`. Necesita numpy, scipy y Pillow.
"""

import argparse
import itertools
import os
import pathlib
import subprocess
from concurrent.futures import ThreadPoolExecutor

import numpy as np
from PIL import Image, ImageDraw, ImageFont
from scipy.ndimage import gaussian_filter

RAIZ = pathlib.Path(__file__).resolve().parent.parent
BIN = pathlib.Path(os.environ.get("CARGO_TARGET_DIR", RAIZ / "target"))
LUMA = np.array([0.2126, 0.7152, 0.0722])
ESCALA = 2
ALTOS = {1120: 740, 390: 780}


def letra(tamano, fija=True):
    ruta = "/System/Library/Fonts/Menlo.ttc" if fija else "/System/Library/Fonts/Helvetica.ttc"
    return ImageFont.truetype(ruta, tamano)


def texto(ancho, alto, papel, tintas, tamano=26):
    """Una ventana llena de renglones, como un terminal o un editor."""
    img = Image.new("RGB", (ancho, alto), papel)
    d = ImageDraw.Draw(img)
    azar = np.random.default_rng(7)
    palabras = "let fondo = sobre(panel, ventana); fn pintar -> Color cargo build --release marea escritorio".split()
    y = 20
    while y < alto:
        x = 30 + 40 * int(azar.integers(0, 4))
        for _ in range(int(azar.integers(2, 12))):
            p = str(azar.choice(palabras))
            d.text((x, y), p, fill=tintas[int(azar.integers(0, len(tintas)))], font=letra(tamano))
            x += int(d.textlength(p + " ", font=letra(tamano)))
        y += int(tamano * 1.5)
    return img


def foto(ancho, alto):
    """Un paisaje: cielo de atardecer, montañas y agua."""
    y, x = np.mgrid[0:alto, 0:ancho].astype(float)
    v, u = y / alto, x / ancho
    paradas = np.array([[0.10, 0.16, 0.42], [0.42, 0.30, 0.62], [0.96, 0.55, 0.42], [1.0, 0.82, 0.52]])
    t = np.clip(v / 0.62, 0, 1) * 3
    i = np.minimum(t.astype(int), 2)
    c = paradas[i] + (paradas[i + 1] - paradas[i]) * (t - i)[..., None]
    sol = np.exp(-(((u - 0.68) * 1.5) ** 2 + (v - 0.5) ** 2) / 0.004)
    c = c + sol[..., None] * np.array([0.5, 0.45, 0.3])
    for base, alza, tono in [(0.60, 0.13, [0.28, 0.22, 0.42]), (0.68, 0.10, [0.12, 0.13, 0.26])]:
        cumbre = base - alza * (0.5 + 0.5 * np.sin(u * 9 + base * 40)) * (0.7 + 0.3 * np.sin(u * 31))
        c = np.where((v > cumbre)[..., None], tono, c)
    agua = v > 0.74
    c = np.where(agua[..., None], np.array([0.10, 0.36, 0.44]) + 0.10 * np.sin(v * 260 + u * 14)[..., None], c)
    return Image.fromarray((np.clip(c, 0, 1) * 255).astype(np.uint8))


def liso(color):
    return lambda an, al: Image.new("RGB", (an, al), color)


def saturado(an, al):
    img = Image.new("RGB", (an, al))
    d = ImageDraw.Draw(img)
    colores = ["#ff0000", "#00ff00", "#0000ff", "#ffff00", "#ff00ff", "#00ffff"]
    for i in range(12):
        x, y = i % 4, i // 4
        d.rectangle([x * an // 4, y * al // 3, (x + 1) * an // 4, (y + 1) * al // 3], fill=colores[(i + y) % 6])
    return img


def persona(an, al):
    """Un fondo de escritorio oscuro con formas marrones, como el de la prueba en pantalla."""
    y, x = np.mgrid[0:al, 0:an].astype(float)
    y, x = y / al, x / an
    img = np.full((al, an, 3), [0.066, 0.063, 0.055])
    for cx, cy, rx, ry, tono in [(0.02, 0.0, 0.42, 0.55, 0.20), (0.75, 1.05, 0.50, 0.62, 0.46), (0.20, 1.15, 0.30, 0.45, 0.30)]:
        d = np.hypot((x - cx) / rx, (y - cy) / ry)
        cubre = np.clip((1 - d) * 120, 0, 1)[..., None]
        color = tono * np.array([1.0, 0.88, 0.76]) * (0.75 + 0.25 * d)[..., None]
        img = img * (1 - cubre) + color * cubre
    return Image.fromarray((np.clip(img, 0, 1) * 255).astype(np.uint8))


FONDOS = {
    "persona": persona,
    "terminal": lambda a, b: texto(a, b, "#1e1e1e", ["#d4d4d4", "#d4d4d4", "#8ec07c", "#83a598"]),
    "editor": lambda a, b: texto(a, b, "#282c34", ["#abb2bf", "#c678dd", "#98c379", "#61afef", "#5c6370"]),
    "gris": liso("#5a5a5c"),
    "foto": foto,
    "blanco": liso("#ffffff"),
    "negro": liso("#000000"),
    "saturado": saturado,
    "documento": lambda a, b: texto(a, b, "#ffffff", ["#111111"], 34),
}


def reparto(oscuro, nivel):
    """El de `transparencia.rs`, para una ventana activa."""
    e = lambda a, b: a + (b - a) * nivel
    blur = 60 * (7 / 60) ** nivel
    if oscuro:
        return dict(blur=blur, s=e(1.4, 0.9), g=e(1.0, 1.5), l=e(0.05, 0.07), tope=e(0.33, 0.345))
    return dict(blur=blur, s=e(1.8, 2.6), g=1 - e(0.84, 0.68), l=e(0.84, 0.68), tope=None)


def esmerilar(img, oscuro, nivel):
    r = reparto(oscuro, nivel)
    c = np.asarray(img, dtype=np.float32) / 255
    sigma = r["blur"] * ESCALA
    c = np.stack([gaussian_filter(c[::4, ::4, i], sigma / 4, mode="nearest") for i in range(3)], -1)
    chica = Image.fromarray((np.clip(c, 0, 1) * 255).astype(np.uint8))
    c = np.asarray(chica.resize(img.size, Image.BICUBIC), dtype=np.float32) / 255
    y = (c @ LUMA)[..., None]
    c = r["g"] * (y + r["s"] * (c - y)) + r["l"]
    if r["tope"]:
        c = c / (1 + (1 / r["tope"] - 1) * (c @ LUMA)[..., None])
    return np.clip(c, 0, 1)


def interfaz(escena, tema, identidad, nivel, ancho, destino, extra=()):
    entorno = dict(os.environ, UNDALOAD_SIN_FONDO="1", UNDALOAD_IDENTIDAD=identidad, UNDALOAD_TRANSPARENCIA=str(nivel))
    perfil = "release" if (BIN / "release/undaload-headless").exists() else "debug"
    orden = [BIN / perfil / "undaload-headless", "--snap", destino, "--scene", escena, "--theme", tema,
             "--size", f"{ancho}x{ALTOS[ancho]}", "--scale", str(ESCALA), *extra]
    if not extra:
        orden.append("--settle")
    subprocess.run(orden, env=entorno, check=True, capture_output=True)
    return np.asarray(Image.open(destino).convert("RGBA"), dtype=np.float32) / 255


def componer(ui, fondo):
    return ui[..., :3] * ui[..., 3:] + fondo * (1 - ui[..., 3:])


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("salida", type=pathlib.Path)
    lista = lambda t: [x for x in t.split(",") if x]
    p.add_argument("--escenas", type=lista, default=["inicio"])
    p.add_argument("--fondos", type=lista, default=list(FONDOS))
    p.add_argument("--temas", type=lista, default=["dark", "light"])
    p.add_argument("--identidades", type=lista, default=["marea"])
    p.add_argument("--niveles", type=lista, default=["0.7"])
    p.add_argument("--anchos", type=lista, default=["1120"])
    p.add_argument("--escala", type=int, default=2, help="píxeles por punto")
    a = p.parse_args()
    global ESCALA
    ESCALA = a.escala
    a.salida.mkdir(parents=True, exist_ok=True)
    tamanos = {int(n): (int(n) * ESCALA, ALTOS[int(n)] * ESCALA) for n in a.anchos}
    pintados = {(f, n): FONDOS[f](*tam) for f in a.fondos for n, tam in tamanos.items()}
    detras = {
        (f, t, n, w): esmerilar(img, t == "dark", float(n))
        for (f, w), img in pintados.items() for t in a.temas for n in a.niveles
    }

    def una(caso):
        escena, tema, identidad, nivel, ancho = caso
        nombre = f"{escena}-{identidad}-{tema}-n{round(float(nivel) * 100):03}-{ancho}"
        crudo = a.salida / f".{nombre}.png"
        ui = interfaz(escena, tema, identidad, nivel, int(ancho), crudo)
        crudo.unlink()
        for f in a.fondos:
            sale = componer(ui, detras[f, tema, nivel, int(ancho)])
            Image.fromarray((sale * 255 + 0.5).astype(np.uint8)).save(a.salida / f"{nombre}-{f}.png")

    casos = itertools.product(a.escenas, a.temas, a.identidades, a.niveles, a.anchos)
    with ThreadPoolExecutor(4) as grupo:
        list(grupo.map(una, casos))


if __name__ == "__main__":
    main()
