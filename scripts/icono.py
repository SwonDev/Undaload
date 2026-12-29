#!/usr/bin/env python3
"""Dibuja los iconos de la app y la marca, y deja todo lo que sale de ellos.

    scripts/icono.py                # escribe los archivos
    scripts/icono.py --comprobar    # falla si alguno no es el que sale de aquí, o si un
                                    # icono de línea se salta las reglas de `ICONS.md`

Una sola ola, contada de dos maneras con las mismas curvas:

- **La ola lisa**. De ella salen también la marca de la app y la de la barra de menús.
- **La ola de puntos**, de serie. La lisa en una malla exacta, con el mismo tramado y las mismas tintas
  que la marea (`vista/marea.wgsl`). Cada tamaño tiene su malla: al encoger hay menos puntos y cada uno
  cae en píxeles enteros.

La ola viva de la portada (`vista/ola.wgsl`) tiene curvas propias: aquí solo se pasan a su mapa.

Solo necesita Python y `rsvg-convert`. Con la misma versión de `rsvg-convert` sale igual byte a byte;
con otra, los SVG y los `.icon` salen iguales y las imágenes pueden variar en el último decimal.
"""
import concurrent.futures
import itertools
import json
import math
import pathlib
import re
import struct
import subprocess
import sys
import tempfile
import zlib

RAIZ = pathlib.Path(__file__).resolve().parent.parent
ICONOS = RAIZ / "design/icons"
APP = RAIZ / "assets"
VUELTA = 2 * math.pi

# ---------------------------------------------------------------- la ola lisa, en un lienzo de 1024

ESPUMA = (
    "M182 712C130.9 623.4 127 557.8 127 520.4C127 312.9 313.8 141.5 512.9 141.5"
    "C642.5 141.5 795.1 226.6 795.1 374.1C795.1 438.4 751.7 524.1 668.1 524.1"
    "C623.2 524.1 590.3 493.8 590.3 461.3C590.3 437.3 607.3 422.6 623.9 422.6"
    "C648.4 422.6 646.4 437.7 665.6 437.7C683.9 437.7 699.2 415.8 699.2 394.8"
    "C699.2 339.7 630.7 302.4 561 302.4C446.7 302.4 363.3 391.2 352.4 402.3"
    "C251.2 504.8 199.1 651.4 182 712Z"
)
# La cara y la base siguen por debajo de lo que las tapa: a tope quedaría una rendija.
CARA = (
    "M613.7 316.9C518 316.9 434.4 399.1 434.4 493.5C434.4 554.3 474.8 614.4 549.6 652.5"
    "L480 668L330 642L200 696L183 703C190 640 240 480 340 385C430 300 520 288 640 300L648 318.8Z"
)
CRESTA = (
    "M181.4 711C223 606.5 286.5 580.4 345 580.4C411.9 580.4 479.4 626.3 549.6 652.5"
    "C571.3 663.5 620.7 683.2 677.4 683.2C780.5 683.2 852.7 629.3 888.9 592.1"
    "C880.3 657.7 786 770.7 634.8 770.7C571.7 770.7 519.2 750.3 477.9 732.5"
    "C438.9 715.8 385.2 688.4 323 688.4C268.1 688.4 225.4 709.2 197 734.2Z"
)
BASE = (
    "M888.9 592.1C843.6 788.9 677.9 907.3 513.1 907.3C343.1 907.3 231.7 793.3 197 734.2"
    "C230 705 270 650 340 640C430 640 520 735 640 730C760 725 850 650 888.9 592.1Z"
)
# La marca: la cara y la cresta en una pieza y la base, separadas nueve unidades de lo que tienen encima.
ONDA = (
    "M624 317L613.7 316.9C518 316.9 434.4 399.1 434.4 493.5C434.4 554.3 474.8 614.4 549.6 652.5"
    "C571.3 663.5 620.7 683.2 677.4 683.2C780.5 683.2 852.7 629.3 888.9 592.1"
    "C880.3 657.7 786 770.7 634.8 770.7C571.7 770.7 519.2 750.3 477.9 732.5"
    "C438.9 715.8 385.2 688.4 323 688.4C268.1 688.4 225.4 709.2 197 734.2L188.4 720.6"
    "C207.6 658 257.5 511 358.8 408.7C369.7 397.8 451 311.4 561 311.4C584 311.4 605 313.5 624 317Z"
)
FONDO = (
    "M884.5 609.6C833.7 795.9 673 907.3 513.1 907.3C351.6 907.3 243 804.4 202.8 743.5"
    "C231 716.5 272 697.4 323 697.4C383 697.4 435 723.9 474.3 740.8C516 758.7 570 779.7 634.8 779.7"
    "C775 779.7 862 686 884.5 609.6Z"
)
# Espuma, cresta, cara y base; y el cielo, que se funde de arriba abajo hasta los cuatro quintos.
LISA = {"espuma": "#f0faf7", "cresta": "#46e3d3", "cara": "#2ad5c7", "base": "#056b7d"}
CIELO_LISA = ("#078f9c", "#012c3a", 0.8)
NOCHE_LISA = ("#053f49", "#01131a", 0.8)

# ------------------------------------------------------------ la ola viva, en una pieza de 1

LOMO = (
    "M-.03 .76C.05 .46 .22 .15 .50 .135C.73 .122 .905 .27 .905 .45C.905 .575 .81 .66 .70 .66"
    "C.62 .66 .565 .61 .565 .55C.565 .50 .60 .465 .645 .465"
)
LABIO = "M.645 .465C.685 .465 .695 .50 .725 .50C.765 .50 .785 .465 .785 .42C.785 .335 .70 .285 .60 .285"
TUBO = "M.60 .285C.44 .285 .335 .42 .335 .565C.335 .72 .47 .805 .64 .805C.80 .805 .93 .73 1.03 .60"
LINDE = "M.60 .285C.36 .29 .17 .52 .075 .86"

# ------------------------------------------------------------------------- la ola de puntos

# Las de la marea en oscuro (`temas.rs`), de izquierda a derecha.
TINTAS = ("#ff8f8a", "#b38cf2", "#58a6f5", "#4fe0cf")
HONDO = "#0d2a40"
CIELO = ("#12283f", "#050a12", 1.0)
NOCHE = ("#0b131d", "#020407", 1.0)
# Píxeles del icono, de la pieza y celdas de lado.
TAMANOS = (
    (16, 14, 14), (32, 28, 28), (64, 52, 26), (128, 104, 26), (256, 208, 26), (512, 412, 52), (1024, 824, 52)
)
# Con el formato por capas, macOS dibuja un solo archivo a todos los tamaños. Pone la pieza en 52, 104 y
# 208 píxeles, así que con 26 celdas los puntos caen enteros en los tres.
CELDAS_CAPAS = 26


def rgb(tinta):
    return [int(tinta[i:i + 2], 16) for i in (1, 3, 5)]


def hexa(color):
    return "#" + "".join(f"{min(255, max(0, math.floor(c + 0.5))):02x}" for c in color)


def mezclar(a, b, t):
    return [x * (1 - t) + y * t for x, y in zip(a, b)]


def num(x):
    return f"{x:.2f}".rstrip("0").rstrip(".").replace("-0.", "-.") or "0"


def paso(desde, hasta, x):
    t = min(1.0, max(0.0, (x - desde) / (hasta - desde)))
    return t * t * (3 - 2 * t)


def bayer(x, y):
    a, b = x ^ y, y
    v = (a & 1) << 5 | (b & 1) << 4 | (a >> 1 & 1) << 3 | (b >> 1 & 1) << 2 | (a >> 2 & 1) << 1 | b >> 2 & 1
    return (v + 0.5) / 64


def amanecer(t):
    x = min(1.0, max(0.0, t)) * 3
    i = min(int(x), 2)
    return mezclar(rgb(TINTAS[i]), rgb(TINTAS[i + 1]), paso(0, 1, x - i))


def puntos_de(trazado, n=16):
    """La línea quebrada de un trazado de curvas y rectas."""
    linea = []
    for orden, cifras in re.findall(r"([MCL])([^MCLZ]*)", trazado):
        v = [float(x) for x in re.findall(r"-?\d*\.?\d+", cifras)]
        if orden != "C":
            linea += zip(v[::2], v[1::2])
            continue
        for k in range(0, len(v), 6):
            (x0, y0), (x1, y1, x2, y2, x3, y3) = linea[-1], v[k:k + 6]
            for i in range(1, n + 1):
                t = i / n
                a, b, c, d = (1 - t) ** 3, 3 * (1 - t) ** 2 * t, 3 * (1 - t) * t * t, t ** 3
                linea.append((a * x0 + b * x1 + c * x2 + d * x3, a * y0 + b * y1 + c * y2 + d * y3))
    return linea


def contiene(contorno, x, y):
    si = False
    for (a, b), (c, d) in zip(contorno, contorno[1:] + contorno[:1]):
        if (b > y) != (d > y) and x < (c - a) * (y - b) / (d - b) + a:
            si = not si
    return si


def lejos_de(linea, x, y):
    menor = 9.0
    for (a, b), (c, d) in zip(linea, linea[1:]):
        u, v = c - a, d - b
        t = min(1.0, max(0.0, ((x - a) * u + (y - b) * v) / (u * u + v * v)))
        menor = min(menor, (x - a - t * u) ** 2 + (y - b - t * v) ** 2)
    return math.sqrt(menor)


def en_la_pieza(trazado):
    return [(x / 1024, y / 1024) for x, y in puntos_de(trazado)]


LOMO_, TUBO_ = puntos_de(LOMO), puntos_de(TUBO)
# De delante atrás, como se tapan en la lisa. La cara y la cresta son la misma agua.
MASAS = [(quien, en_la_pieza(d)) for quien, d in (("espuma", ESPUMA), ("onda", CRESTA), ("onda", CARA), ("fondo", BASE))]
ESPUMA_ = MASAS[0][1]
# El canto de fuera de la espuma, que es donde da la luz, y la vuelta del tubo hasta la punta de la cresta.
CANTO_ = en_la_pieza(ESPUMA.split("C623.2")[0])
VUELTA_ = en_la_pieza("M613.7 316.9" + CARA.split("316.9", 1)[1].split("L")[0] + CRESTA.split("549.6 652.5")[1].split("C880.3")[0])
FRENTE_ = en_la_pieza("M888.9 592.1" + CRESTA.split("888.9 592.1")[1].split("Z")[0])
# De lado a lado de la ola.
ORILLAS = (127 / 1024, 888.9 / 1024)


def agua(x, y):
    """Densidad, espuma y luz en un sitio de la pieza; nada si es cielo. Cada masa se despega de la que tiene
    delante encogiendo los puntos junto a su borde: es la sombra de la lisa."""
    quien = next((q for q, contorno in MASAS if contiene(contorno, x, y)), None)
    if quien is None:
        return None
    if quien == "espuma":
        return 1.05, 0.25 + 0.75 * math.exp(-lejos_de(CANTO_, x, y) / 0.06), 1.0
    if quien == "onda":
        # Hilos de agua que siguen la vuelta del tubo.
        d = lejos_de(VUELTA_, x, y)
        hilo = (0.5 + 0.5 * math.cos(VUELTA * d / 0.092)) ** 1.3
        sombra = paso(-0.01, 0.045, lejos_de(ESPUMA_, x, y))
        return (0.68 + 0.44 * hilo * math.exp(-d / 0.34)) * sombra, 0.45 * math.exp(-d / 0.03) * sombra, 1.0
    return 0.44 * paso(-0.01, 0.06, lejos_de(FRENTE_, x, y)), 0.0, 0.8


def malla(n, lado=1.0, grosor=0.46, menor=0.36):
    """Los puntos de `n` por `n` celdas sobre `lado` de pieza, centrada: columna, fila, radio en celdas
    y color."""
    SUB = 5
    salida = []
    for j in range(n):
        for i in range(n):
            moja = densidad = espuma = luz = 0.0
            for b in range(SUB):
                for a in range(SUB):
                    x, y = (((k + (s + 0.5) / SUB) / n - 0.5) * lado + 0.5 for k, s in ((i, a), (j, b)))
                    aqui = agua(x, y)
                    if aqui:
                        moja, densidad, espuma, luz = moja + 1, densidad + aqui[0], espuma + aqui[1], luz + aqui[2]
            if not moja:
                continue
            densidad, espuma, luz, moja = densidad / moja, espuma / moja, luz / moja, moja / SUB ** 2
            fuerza = paso(-0.12, 0.26, densidad - 0.5 * bayer(i, j))
            lleno = min(1.0, 0.60 * min(densidad, 1) + 0.5 * espuma)
            radio = grosor * (menor + (1 - menor) * lleno) * math.sqrt(fuerza * paso(0.18, 0.85, moja))
            if radio < 0.08 or moja < 0.22:
                continue
            x, y = (((k + 0.5) / n - 0.5) * lado + 0.5 for k in (i, j))
            color = mezclar(amanecer((x - ORILLAS[0]) / (ORILLAS[1] - ORILLAS[0]) + 0.12 * (y - 0.5)), (255, 255, 255), 0.30 * espuma)
            color = mezclar(rgb(HONDO), color, luz * (0.55 + 0.45 * min(1.0, 1.15 * densidad + espuma)))
            salida.append((i, j, radio, hexa(color)))
    return salida


def punto(x, y, r, color):
    # Un trazado y no un `<circle>`: macOS ajusta los círculos al píxel y los pequeños desaparecen.
    x0, x1, y, r = num(x - r), num(x + r), num(y), num(r)
    return f'<path fill="{color}" d="M{x0} {y}A{r} {r} 0 1 1 {x1} {y}A{r} {r} 0 1 1 {x0} {y}Z"/>'


def lienzo(lado, dentro):
    return f'<svg xmlns="http://www.w3.org/2000/svg" width="{lado}" height="{lado}" viewBox="0 0 {lado} {lado}">\n{dentro}</svg>\n'


def fundido(nombre, tintas, y0, y1):
    return (
        f'<linearGradient id="{nombre}" gradientUnits="userSpaceOnUse" x1="0" y1="{num(y0)}" x2="0" y2="{num(y1)}">'
        f'<stop stop-color="{tintas[0]}"/><stop offset="1" stop-color="{tintas[1]}"/></linearGradient>'
    )


# --------------------------------------------------------------- la pieza de macOS

def esquina_continua(lado, x0):
    """Rectángulo de esquina continua de Apple: la curva empieza antes que un arco y no se nota dónde.
    Cada esquina son tres curvas con las proporciones del sistema."""
    a, b, c, d, e, f, g = (lado * 0.225 * k for k in (
        1.52866498, 1.08849296, 0.86840694, 0.63149379, 0.37282383, 0.16905956, 0.07491139))
    tramos = [((b, 0), (c, 0), (d, g)), ((e, f), (f, e), (g, d)), ((0, c), (0, b), (0, a))]
    lados = [  # (distancia al vértice por el borde de llegada, por el de salida) -> punto
        lambda u, v: (lado - u, v), lambda u, v: (lado - v, lado - u),
        lambda u, v: (u, lado - v), lambda u, v: (v, u)]
    sitio = lambda xy: f"{num(x0 + xy[0])} {num(x0 + xy[1])}"
    trazo = f"M{sitio((a, 0))}"
    for poner in lados:
        trazo += f"L{sitio(poner(a, 0))}"
        for curva in tramos:
            trazo += "C" + " ".join(sitio(poner(*xy)) for xy in curva)
    return trazo + "Z"


def pieza(px, lado, cielo, dentro, definiciones=""):
    """El icono entero para los sistemas que no componen las capas: sombra, cielo, dibujo y canto."""
    x0 = (px - lado) // 2
    forma = esquina_continua(lado, x0)
    k = px / 1024
    canto = max(1.0, px / 512)
    # En los pequeños el canto ocupa mucho: se apaga.
    luz = min(1.0, max(0.4, px / 128))
    return lienzo(px, (
        f'<defs>{fundido("cielo", cielo, x0, x0 + lado * cielo[2])}{definiciones}'
        f'<linearGradient id="canto" x1="0" y1="0" x2="0" y2="1"><stop stop-color="#fff" stop-opacity="{num(0.34 * luz)}"/>'
        f'<stop offset=".22" stop-color="#fff" stop-opacity=".06"/><stop offset="1" stop-color="#fff" stop-opacity="{num(0.1 * luz)}"/></linearGradient>'
        f'<filter id="sombra" x="-20%" y="-20%" width="140%" height="140%"><feGaussianBlur stdDeviation="{num(14 * k)}"/></filter>'
        f'<clipPath id="pieza"><path d="{forma}"/></clipPath></defs>\n'
        f'<path d="{forma}" transform="translate(0 {num(12 * k)})" fill-opacity=".32" filter="url(#sombra)"/>\n'
        f'<g clip-path="url(#pieza)"><path fill="url(#cielo)" d="{forma}"/>\n{dentro}'
        f'<path d="{forma}" fill="none" stroke="url(#canto)" stroke-width="{num(2 * canto)}"/></g>\n'))


def tramada(px, lado, celdas):
    """La ola de puntos a ese tamaño. Las celdas miden píxeles enteros; si no dividen la pieza, lo que
    sobra se recorta igual por los cuatro lados."""
    celda = -(-lado // celdas)
    ancho = celda * celdas
    x0 = (px - ancho) / 2
    dentro = ""
    # Cuanto más pequeña la celda, más llena: si no, de lejos la ola se apaga.
    grosor, menor = (0.62, 0.36) if celda < 3 else (0.5, 0.5) if celdas == CELDAS_CAPAS else (0.46, 0.36)
    for i, j, r, color in malla(celdas, ancho / lado, grosor, menor):
        if celda == 1:
            # Un punto es un píxel.
            dentro += f'<path fill="{color}" fill-opacity="{num(min(1.0, math.pi * r * r))}" d="M{num(x0 + i)} {num(x0 + j)}h1v1h-1z"/>'
        else:
            dentro += punto(x0 + (i + 0.5) * celda, x0 + (j + 0.5) * celda, r * celda, color)
    return pieza(px, lado, CIELO, dentro + "\n")


def sombra(nombre, *capas_):
    """Un filtro con las sombras pedidas, de atrás adelante: difuminado, caída y fuerza."""
    pasos = "".join(
        f'<feGaussianBlur in="SourceAlpha" stdDeviation="{s}"/><feOffset dy="{dy}"/><feComponentTransfer result="s{i}">'
        '<feFuncR type="linear" slope="0"/><feFuncG type="linear" slope="0" intercept=".07"/>'
        f'<feFuncB type="linear" slope="0" intercept=".10"/><feFuncA type="linear" slope="{a}"/></feComponentTransfer>'
        for i, (s, dy, a) in enumerate(capas_))
    orden = "".join(f'<feMergeNode in="s{i}"/>' for i in range(len(capas_)))
    return (
        f'<filter id="{nombre}" filterUnits="userSpaceOnUse" x="0" y="0" width="1024" height="1024" color-interpolation-filters="sRGB">'
        f'{pasos}<feMerge>{orden}<feMergeNode in="SourceGraphic"/></feMerge></filter>')


def dibujo_liso():
    """La ola lisa con sus sombras, de atrás adelante."""
    trozo = lambda nombre, d, sombra: f'<path fill="{LISA[nombre]}" filter="url(#{sombra})" d="{d}"/>\n'
    return trozo("base", BASE, "suave") + trozo("cara", CARA, "suave") + trozo("cresta", CRESTA, "suave") + trozo("espuma", ESPUMA, "honda")


SOMBRAS_LISA = sombra("suave", (15, 9, 0.6)) + sombra("honda", (46, 6, 0.3), (15, 8, 0.72))


def lisa(px, lado):
    # El dibujo original mide 1024 a sangre: aquí ocupa la pieza.
    k = lado / 1024
    x0 = (px - lado) / 2
    return pieza(px, lado, CIELO_LISA, f'<g transform="translate({num(x0)} {num(x0)}) scale({k:.6f})">\n{dibujo_liso()}</g>\n', SOMBRAS_LISA)


def marca():
    """La ola de la app, en tres tonos de la tinta que se le ponga."""
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="108 124 800 800" fill="currentColor">\n'
        f'<path d="{ESPUMA}"/>\n<path opacity=".7" d="{ONDA}"/>\n<path opacity=".42" d="{FONDO}"/>\n</svg>\n')


def barra(px):
    """La marca para la barra de menús: una sola tinta, que macOS cambia por la suya. A este tamaño los
    tonos no se distinguen: quedan la espuma y el mar, con un hueco de más de un píxel, y el alto de la
    ola cae en píxeles enteros."""
    alto = px * 9 // 11
    k = alto / (907.3 - 141.5)
    hueco = 2 * (1.15 if px < 40 else 1.7) / k
    sitio = f'translate({num(px / 2)} {num((px - alto) // 2)}) scale({k:.6f}) translate(-507.95 -141.5)'
    mar = CRESTA.split("C880.3")[0] + BASE[len("M888.9 592.1"):].split("C230 705")[0] + "Z"
    return lienzo(px, (
        f'<defs><mask id="hueco" maskUnits="userSpaceOnUse" x="0" y="0" width="1024" height="1024">'
        f'<path fill="#fff" d="M0 0H1024V1024H0Z"/><path stroke="#000" stroke-width="{num(hueco)}" d="{ESPUMA}"/></mask></defs>\n'
        f'<g transform="{sitio}"><path d="{ESPUMA}"/><path mask="url(#hueco)" d="{mar}"/></g>\n'))


# --------------------------------------------------------------- formato por capas de Apple

def srgb(tinta, alfa=1):
    return "srgb:" + ",".join(f"{c / 255:.5f}" for c in rgb(tinta)) + f",{alfa:.5f}"


def solida(tinta):
    return {"solid": srgb(tinta)}


def capas(cielo, noche, grupos):
    """`grupos`, de delante atrás: sus capas y la fuerza de su sombra. De cada capa, el nombre, su tinta
    si no es la del dibujo, y, si no basta con dejar que el sistema la tiña, si entonces va en blanco (1)
    o no va (0)."""
    def fundido_de(tintas):
        return {"linear-gradient": [srgb(tintas[0]), srgb(tintas[1])],
                "orientation": {"start": {"x": 0.5, "y": 0}, "stop": {"x": 0.5, "y": tintas[2]}}}

    def capa(nombre, tinta, tenida):
        c = {"glass": False, "image-name": f"{nombre}.svg", "name": nombre}
        # Sin decirlo, en oscuro el blanco se cambia por el cielo.
        rellenos = [{"value": solida(tinta)}, {"appearance": "dark", "value": solida(tinta)}] if tinta else []
        if tenida == 1:
            rellenos.append({"appearance": "tinted", "value": solida("#ffffff")})
        if tenida == 0:
            c["hidden-specializations"] = [{"appearance": "tinted", "value": True}]
        if rellenos:
            c["fill-specializations"] = rellenos
        return c

    return json.dumps({
        "fill-specializations": [{"value": fundido_de(cielo)}, {"appearance": "dark", "value": fundido_de(noche)}],
        "groups": [{
            "layers": [capa(*c) for c in suyas],
            "shadow": {"kind": "neutral" if sombra else "none", "opacity": sombra or 0.5},
            "translucency": {"enabled": False, "value": 0.5},
        } for suyas, sombra in grupos],
        "supported-platforms": {"squares": ["macOS"]},
    }, indent=2) + "\n"


def en_capas_tramada():
    n = CELDAS_CAPAS
    c = 1024 / n
    puntos = "".join(punto((i + 0.5) * c, (j + 0.5) * c, r * c, color) for i, j, r, color in malla(n, grosor=0.5, menor=0.5))
    return {
        "icon.json": capas(CIELO, NOCHE, [([("puntos", None, 1)], 0), ([("agua", None, 0)], 0)]),
        "Assets/puntos.svg": lienzo(1024, puntos + "\n"),
        "Assets/agua.svg": lienzo(1024, fondo_de_agua()),
    }


def fondo_de_agua():
    """El agua bajo los puntos, muy apagada: de lejos los une y de cerca no se ve como una forma. Las tres
    masas de la lisa, cada una con su fuerza."""
    x0, x1 = (1024 * x for x in ORILLAS)
    tintas = "".join(f'<stop offset="{num(i / 3)}" stop-color="{t}"/>' for i, t in enumerate(TINTAS))
    capa = lambda d, fuerza: f'<path fill="url(#agua)" fill-opacity="{fuerza}" d="{d}"/>\n'
    return (
        f'<defs><linearGradient id="agua" gradientUnits="userSpaceOnUse" x1="{num(x0)}" y1="0" x2="{num(x1)}" y2="0">{tintas}</linearGradient></defs>\n'
        + capa(FONDO, ".12") + capa(ONDA, ".26") + capa(ESPUMA, ".50"))


def en_capas_lisa():
    hoja = lambda nombre, d: lienzo(1024, f'<path fill="{LISA[nombre]}" d="{d}"/>\n')
    return {
        "icon.json": capas(CIELO_LISA, NOCHE_LISA, [
            ([("espuma", LISA["espuma"], None)], 0.5), ([("cresta", LISA["cresta"], None)], 0.5),
            ([("cara", LISA["cara"], None), ("base", LISA["base"], None)], 0.3)]),
        "Assets/espuma.svg": hoja("espuma", ESPUMA),
        "Assets/cresta.svg": hoja("cresta", CRESTA),
        "Assets/cara.svg": hoja("cara", CARA),
        "Assets/base.svg": hoja("base", BASE),
    }


# --------------------------------------------------------------- la ola viva

# Lo que ocupa sin el cuadro del icono, en piezas: a los lados sigue el mar. Y la finura del mapa.
AIRE = (-0.25, 1.25)
FINURA = 96
# Por la izquierda el lomo sale del agua y por la derecha vuelve a ella, en vez de cortarse en el borde.
ENTRADA = "M-.32 .97C-.18 .96 -.06 .87 -.03 .76"
SALIDA = "M1.03 .60C1.07 .548 1.11 .60 1.30 .82"
ALCANCE = 0.25


def a_lo_largo(linea, x, y):
    """Qué parte de la línea queda a la altura de un punto, de 0 a 1."""
    largos = [math.dist(a, b) for a, b in zip(linea, linea[1:])]
    mejor, donde, hecho = 9.0, 0.0, 0.0
    for (a, b), (c, d), largo in zip(linea, linea[1:], largos):
        u, v = c - a, d - b
        t = min(1.0, max(0.0, ((x - a) * u + (y - b) * v) / (u * u + v * v)))
        lejos = (x - a - t * u) ** 2 + (y - b - t * v) ** 2
        if lejos < mejor:
            mejor, donde = lejos, hecho + t * largo
        hecho += largo
    return donde / sum(largos)


def mapa():
    """Lo que `vista/ola.wgsl` necesita saber de las curvas, en una imagen con dos pisos.

    Arriba: a cuánto está el borde del agua, a cuánto el de la espuma (los dos con signo, medio es el
    borde) y a cuánto el lomo. Abajo: a cuánto está el tubo, y por qué parte del tubo y del lomo se va.
    La tarjeta gráfica deshace la curva de sRGB al leer: se guarda ya hecha."""
    lomo = puntos_de(ENTRADA) + LOMO_[1:]
    labio, linde = puntos_de(LABIO), puntos_de(LINDE)
    orilla = lomo + labio[1:] + TUBO_[1:] + puntos_de(SALIDA)[1:]
    cuerpo = orilla + [(1.3, 1.2), (-0.32, 1.2)]
    espuma = lomo + labio[1:] + linde[1:] + [(-0.1, 1.2), (-0.32, 1.2)]
    ancho, alto = round((AIRE[1] - AIRE[0]) * FINURA), FINURA

    def tono(v):
        v = min(1.0, max(0.0, v))
        v = v * 12.92 if v <= 0.0031308 else 1.055 * v ** (1 / 2.4) - 0.055
        return math.floor(v * 255 + 0.5)

    pisos = [bytearray(), bytearray()]
    for j in range(alto):
        for i in range(ancho):
            x, y = AIRE[0] + (i + 0.5) / FINURA, (j + 0.5) / FINURA
            al_borde, a_la_linde = lejos_de(orilla, x, y), min(lejos_de(lomo + labio[1:], x, y), lejos_de(linde, x, y))
            signo = lambda dentro, d: 0.5 + (d if dentro else -d) / (2 * ALCANCE)
            pisos[0] += bytes((tono(signo(contiene(cuerpo, x, y), al_borde)), tono(signo(contiene(espuma, x, y), a_la_linde)),
                               tono(lejos_de(lomo, x, y)), 255))
            pisos[1] += bytes((tono(lejos_de(TUBO_, x, y)), tono(a_lo_largo(TUBO_, x, y)), tono(a_lo_largo(lomo, x, y)), 255))
    return png(ancho, 2 * alto, pisos[0] + pisos[1])


LAMINA = ICONOS / "fuente/agua.svg"


def aguas():
    """Los huecos de los iconos grandes para `vista/trama.wgsl`: en rojo, si ahí cabe agua; en verde, a qué
    altura de su hueco está, de 255 arriba a 0 en el fondo."""
    svg = LAMINA.read_text("utf-8")
    ancho, alto = (int(x) for x in re.search(r'viewBox="0 0 (\d+) (\d+)"', svg).groups())
    lado, puntos = 96, bytearray(ancho * alto * 16)
    tapa = pixeles(pintar(svg, ancho * 2, alto * 2))[0]
    for fila in range(alto // 48):
        for columna in range(ancho // 48):
            sitios = [(y, x) for y in range(lado) for x in range(lado)
                      if tapa[(fila * lado + y) * ancho * 2 + columna * lado + x] > 127]
            if not sitios:
                continue  # las que sobran al final de la lámina
            arriba, abajo = min(sitios)[0], max(sitios)[0]
            for y, x in sitios:
                k = ((fila * lado + y) * ancho * 2 + columna * lado + x) * 4
                puntos[k:k + 2] = bytes((255, round(255 * (abajo - y) / (abajo - arriba))))
    puntos[3::4] = b"\xff" * (len(puntos) // 4)
    return png(ancho * 2, alto * 2, bytes(puntos))


def png(ancho, alto, puntos):
    trozo = lambda clase, dato: struct.pack(">I", len(dato)) + clase + dato + struct.pack(">I", zlib.crc32(clase + dato))
    filas = b"".join(b"\0" + puntos[y * ancho * 4:(y + 1) * ancho * 4] for y in range(alto))
    return b"\x89PNG\r\n\x1a\n" + trozo(b"IHDR", struct.pack(">IIBBBBB", ancho, alto, 8, 6, 0, 0, 0)) + trozo(b"IDAT", zlib.compress(filas, 9)) + trozo(b"IEND", b"")


# --------------------------------------------------------------- imágenes

def pintar(svg, px, alto=None):
    with tempfile.NamedTemporaryFile(suffix=".svg") as f:
        f.write(svg.encode())
        f.flush()
        return subprocess.run(["rsvg-convert", "-w", str(px), "-h", str(alto or px), f.name], check=True, capture_output=True).stdout


def pixeles(png):
    """Los planos A, R, G y B de un PNG de 8 bits con alfa, el único que escribe `rsvg-convert`."""
    ancho, alto, bits, clase = struct.unpack(">IIBB", png[16:26])
    if (bits, clase, png[28]) != (8, 6, 0):
        sys.exit("icono.py: rsvg-convert ha dado un PNG que no se esperaba")
    datos, k = b"", 8
    while k < len(png):
        largo = struct.unpack(">I", png[k:k + 4])[0]
        if png[k + 4:k + 8] == b"IDAT":
            datos += png[k + 8:k + 8 + largo]
        k += largo + 12
    datos, fila, antes, todo_ = zlib.decompress(datos), ancho * 4, bytes(ancho * 4), b""
    for y in range(alto):
        filtro, linea = datos[y * (fila + 1)], bytearray(datos[y * (fila + 1) + 1:(y + 1) * (fila + 1)])
        for x in range(fila):
            a, b, c = linea[x - 4] if x > 3 else 0, antes[x], antes[x - 4] if x > 3 else 0
            cerca = min((abs(b - c), 0, a), (abs(a - c), 1, b), (abs(a + b - 2 * c), 2, c))[2]
            linea[x] = (linea[x] + (0, a, b, (a + b) // 2, cerca)[filtro]) & 255
        antes = bytes(linea)
        todo_ += antes
    return [todo_[c::4] for c in (3, 0, 1, 2)]


def argb(png):
    """El formato de los tamaños sueltos de 16 y 32, que macOS no lee en PNG: cuatro planos con las
    repeticiones encogidas."""
    salida = b"ARGB"
    for plano in pixeles(png):
        k = 0
        while k < len(plano):
            igual = 1
            while k + igual < len(plano) and igual < 130 and plano[k + igual] == plano[k]:
                igual += 1
            if igual > 2:
                salida += bytes((igual + 125, plano[k]))
                k += igual
                continue
            suelto = k
            while k < len(plano) and k - suelto < 128 and plano[k:k + 3] != plano[k:k + 1] * 3:
                k += 1
            salida += bytes((k - suelto - 1,)) + plano[suelto:k]
    return salida


def icns(imagenes):
    """Un `.icns` con un dibujo por tamaño."""
    CLASES = ((b"ic04", 16), (b"ic11", 32), (b"ic05", 32), (b"ic12", 64), (b"ic07", 128), (b"ic13", 256), (b"ic08", 256),
              (b"ic14", 512), (b"ic09", 512), (b"ic10", 1024))
    cuerpo = b""
    for clase, px in CLASES:
        dato = argb(imagenes[px]) if clase in (b"ic04", b"ic05") else imagenes[px]
        cuerpo += clase + struct.pack(">I", len(dato) + 8) + dato
    return b"icns" + struct.pack(">I", len(cuerpo) + 8) + cuerpo


def todo():
    """Cada archivo y lo que lleva dentro."""
    s = {}
    olas = {px: tramada(px, lado, n) for px, lado, n in TAMANOS}
    for px, svg in olas.items():
        s[ICONOS / f"ola-de-puntos/{px}.svg"] = svg
    s[ICONOS / "ola-lisa.svg"] = lienzo(1024, f'<defs>{fundido("cielo", CIELO_LISA, 0, 1024 * CIELO_LISA[2])}{SOMBRAS_LISA}</defs>\n<path fill="url(#cielo)" d="M0 0H1024V1024H0Z"/>\n{dibujo_liso()}')
    for nombre, hojas in (("OlaDePuntos", en_capas_tramada()), ("OlaLisa", en_capas_lisa())):
        for ruta, texto in hojas.items():
            s[ICONOS / f"{nombre}.icon" / ruta] = texto
    puntos = {px: pintar(svg, px) for px, svg in olas.items()}
    lisas = {px: pintar(lisa(px, lado), px) for px, lado, _ in TAMANOS}
    s[ICONOS / "OlaDePuntos.icns"], s[ICONOS / "OlaLisa.icns"] = icns(puntos), icns(lisas)
    s[ICONOS / "ola-marca.svg"] = s[APP / "icons/ola-marca.svg"] = marca()
    # Lo que la app lleva dentro: la muestra de cada icono y la marca de la barra a 1x y a 2x.
    s[APP / "icono-puntos.png"], s[APP / "icono-lisa.png"] = puntos[256], lisas[256]
    s[APP / "ola-mapa.png"] = mapa()
    s[APP / "iconos-agua.png"] = aguas()
    for px, nombre in ((22, "ola-barra.png"), (44, "ola-barra@2x.png")):
        s[APP / nombre] = pintar(barra(px), px)
    return s


# --------------------------------------------------------------- el set de iconos

CODIGO = RAIZ / "crates/undaload-ui/src"
AGUA = "0.3"
PX = 96


def clase_de(nombre):
    """Lienzo, grosor y área viva: los de línea y los llenos, o los grandes."""
    return (48, "2.25", 5) if nombre.endswith("-grande") else (24, "1.75", 2.5)


def medir(ruta):
    """La tinta firme de un icono, sin su agua, y sus orillas en unidades de su lienzo."""
    svg = re.sub(r'<path [^>]*opacity="[^"]*"/>', "", ruta.read_text("utf-8"))
    tinta = pixeles(pintar(svg, PX))[0]
    filas = [tinta[y * PX:(y + 1) * PX] for y in range(PX)]
    unidad = clase_de(ruta.stem)[0] / PX
    # Con lo que cubre el punto de la orilla se sabe dónde acaba a menos de una décima.
    borde = lambda lineas: next((i + 1 - max(l) / 255) * unidad for i, l in enumerate(lineas) if max(l) > 12)
    columnas = [bytes(c) for c in zip(*filas)]
    return filas, [borde(columnas), borde(filas), borde(columnas[::-1]), borde(filas[::-1])]


def huella(filas):
    """El dibujo encajado en una rejilla de 20: así se comparan sin contar el sitio ni el tamaño."""
    dentro = [(x, y) for y, f in enumerate(filas) for x, a in enumerate(f) if a > 127]
    x0, x1 = min(x for x, _ in dentro), max(x for x, _ in dentro)
    y0, y1 = min(y for _, y in dentro), max(y for _, y in dentro)
    lado = max(x1 - x0, y1 - y0) + 1
    x0, y0, n = x0 - (lado - x1 + x0 - 1) / 2, y0 - (lado - y1 + y0 - 1) / 2, 20
    en = lambda x, y: filas[int(y)][int(x)] if 0 <= x < PX and 0 <= y < PX else 0
    return [sum(en(x0 + (i + a) * lado / n, y0 + (j + b) * lado / n) for a in (0.25, 0.75) for b in (0.25, 0.75)) / 1020
            for j in range(n) for i in range(n)]


def torcido(filas, eje):
    """Qué parte de la tinta no cae sobre la suya al doblar el dibujo por su eje."""
    otra = [f[::-1] for f in filas] if eje == "v" else filas[::-1]
    distinta = sum(abs(a - b) for f, g in zip(filas, otra) for a, b in zip(f, g))
    return distinta / max(1, 2 * sum(map(sum, filas)))


def revisar_el_uso(nombres):
    """Cada icono, en `icons.rs` y con sitio en la app; los de `por_venir`, solo en la lámina de los grandes."""
    fallos, grupo, puestos = [], "icons", {}
    for linea in (CODIGO / "icons.rs").read_text("utf-8").splitlines():
        if m := re.match(r"pub mod (\w+)", linea):
            grupo = m[1]
        elif m := re.match(r'\s+([A-Z_]+) = "([a-z-]+)";', linea):
            puestos[m[2]] = (grupo, m[1])
    for nombre in sorted(set(nombres) ^ set(puestos)):
        fallos.append(f"{nombre}: " + ("no está en icons.rs" if nombre in nombres else "no tiene dibujo"))
    usos = set()
    for ruta in CODIGO.rglob("*.rs"):
        if ruta.name == "icons.rs":
            continue
        texto = ruta.read_text("utf-8")
        # La lámina de los grandes los nombra a todos: no por eso se usan.
        texto = re.sub(r"const LAMINA:.*?\];", "", texto, flags=re.S)
        usos |= set(re.findall(r"\b(icons|lleno|vacio|grande|por_venir)::([A-Z_]+)\b", texto))
    for nombre, (grupo, constante) in puestos.items():
        if ((grupo, constante) in usos) == (grupo == "por_venir"):
            fallos.append(f"{nombre}: " + ("ya se usa, y sigue en por_venir" if grupo == "por_venir" else "no se usa en ningún sitio"))
    return fallos


def revisar_el_set():
    """Las reglas de `ICONS.md` que se pueden medir: lienzo, un solo grosor, un solo tono de agua, copia
    exacta en la app, área viva, centro, simetría, nada repetido y ninguno sin usar."""
    rutas = [r for r in sorted(ICONOS.glob("*.svg")) if not r.stem.startswith("ola-")]
    # Dibujados y sin sección: se revisa el dibujo, y en la app no van.
    sin_sitio = set(json.loads((ICONOS / "fuente/sin-sitio.json").read_text("utf-8")))
    fallos = revisar_el_uso([r.stem for r in rutas if r.stem not in sin_sitio])
    ejes = json.loads((ICONOS / "fuente/ejes.json").read_text("utf-8"))
    with concurrent.futures.ProcessPoolExecutor(4) as varios:
        medidas = dict(zip(rutas, varios.map(medir, rutas, chunksize=8)))
        huellas = dict(zip(rutas, varios.map(huella, [m[0] for m in medidas.values()], chunksize=8)))
    for ruta, (filas, orillas) in medidas.items():
        svg, nombre = ruta.read_text("utf-8"), ruta.stem
        lado, grosor, viva = clase_de(nombre)
        copia = APP / "icons" / ruta.name
        if nombre in sin_sitio:
            if copia.exists():
                fallos.append(f"{nombre}: está en assets/icons y no tiene sitio en la app")
        elif not copia.is_file() or copia.read_text("utf-8") != svg:
            fallos.append(f"{nombre}: no es igual en assets/icons")
        if f'viewBox="0 0 {lado} {lado}"' not in svg or re.findall(r'stroke-width="([^"]*)"', svg) != [grosor]:
            fallos.append(f"{nombre}: lienzo o grosor")
        if set(re.findall(r'opacity="([^"]*)"', svg)) - {AGUA} or re.search(r"<(image|mask|clipPath|text|use|filter)|#[0-9a-f]{3}", svg):
            fallos.append(f"{nombre}: un tono, una tinta o una pieza que no es del set")
        if min(orillas) < viva - 0.15:
            fallos.append(f"{nombre}: se sale del área viva ({min(orillas):.2f})")
        # Las piezas de «descarga» van donde van en ella.
        entero = not nombre.startswith("descarga-")
        izq, arriba, der, abajo = orillas
        # Centrado por su caja o, si es asimétrico, por su masa.
        masa = sum(map(sum, filas))
        por_masa = [sum((i + 0.5) * sum(l) for i, l in enumerate(ls)) / masa * lado / PX - lado / 2 for ls in (zip(*filas), filas)]
        torcidos = [min(abs(a), abs(b)) for a, b in zip(((izq - der) / 2, (arriba - abajo) / 2), por_masa)]
        if entero and max(torcidos) > lado * 0.05:
            fallos.append(f"{nombre}: descentrado ({torcidos[0]:.2f}, {torcidos[1]:.2f})")
        eje = ejes.get(re.sub("-(lleno|vacio|grande)$", "", nombre))
        if eje and not nombre.endswith("-grande") and torcido(filas, eje) > 0.03:
            fallos.append(f"{nombre}: no es simétrico ({torcido(filas, eje):.3f})")
    for a, b in itertools.combinations(rutas, 2):
        # Sin su agua, el vacío y el suyo son el mismo trazo: es lo que se quiere.
        if f"{b.stem}-vacio" == a.stem:
            continue
        distinto = sum(abs(x - y) for x, y in zip(huellas[a], huellas[b])) / sum(map(max, huellas[a], huellas[b]))
        # Los que más se parecen a propósito, acercar y alejar, se separan 0,08.
        if distinto < 0.07:
            fallos.append(f"{a.stem} y {b.stem}: casi el mismo dibujo ({distinto:.2f})")
    return fallos


def revisar_la_forma():
    """La silueta de puntos es la de la lisa: ningún punto fuera de ella y casi ninguna celda suya sin punto."""
    fallos = []
    silueta = f'<path d="{ESPUMA}"/><path d="{CRESTA}"/><path d="{CARA}"/><path d="{BASE}"/>'
    for px, lado, n in TAMANOS:
        celda = -(-lado // n)
        ancho = celda * n / lado
        borde = 512 * (1 - ancho)
        svg = lienzo(1024, silueta).replace('viewBox="0 0 1024 1024"', f'viewBox="{num(borde)} {num(borde)} {num(1024 * ancho)} {num(1024 * ancho)}"')
        lisa_ = pixeles(pintar(svg, n * 8))[0]
        tapa = {(i, j): sum(sum(lisa_[(j * 8 + b) * n * 8 + i * 8:][:8]) for b in range(8)) / (64 * 255) for j in range(n) for i in range(n)}
        puestos = {(i, j) for i, j, *_ in malla(n, ancho)}
        faltan = [c for c, t in tapa.items() if t > 0.85 and c not in puestos]
        sobran = [c for c in puestos if tapa[c] < 0.15]
        # El tramado y la sombra entre masas dejan alguna celda sin punto.
        if sobran or len(faltan) > 0.12 * len(puestos):
            fallos.append(f"ola de puntos a {px}: no es la silueta de la lisa (faltan {len(faltan)} de {len(puestos)}, sobran {len(sobran)})")
    return fallos


def main():
    comprobar = sys.argv[1:] == ["--comprobar"]
    if sys.argv[1:] and not comprobar:
        sys.exit(__doc__)
    distintos = revisar_el_set() + revisar_la_forma() if comprobar else []
    for ruta, dato in todo().items():
        dato = dato.encode() if isinstance(dato, str) else dato
        if comprobar:
            if not ruta.is_file() or ruta.read_bytes() != dato:
                distintos.append(f"{ruta.relative_to(RAIZ)}: no es el que sale de aquí")
        else:
            ruta.parent.mkdir(parents=True, exist_ok=True)
            ruta.write_bytes(dato)
    if distintos:
        sys.exit("icono.py:\n  " + "\n  ".join(distintos))


if __name__ == "__main__":
    main()
