#!/usr/bin/env python3
"""El delfín que salta en el mar: su silueta de perfil, estirada, como mapa de distancias.

Escribe `assets/delfin-mapa.png`. El sombreador (`vista/delfin.wgsl`) lo dobla, lo gira y lo pasa a puntos.
Sin argumentos, lo escribe; con `--comprobar`, dice si el que hay es el que sale de aquí.

Medidas de un delfín mular en largos de su cuerpo: `s` va del morro (0) a la muesca de la cola (1) y `n`, de la
barriga al lomo. La aleta de la cola es horizontal: de perfil se ve casi de canto, un poco en escorzo.
"""

import math
import struct
import sys
import zlib
from pathlib import Path

SALIDA = Path(__file__).resolve().parent.parent / "assets" / "delfin-mapa.png"

# Lo mismo que en `delfin.wgsl`.
S0, S1 = -0.08, 1.16
N0, N1 = -0.24, 0.24
ALCANCE = 0.08
ANCHO, ALTO = 310, 120

# Un pico corto y aparte de la frente, que sube de golpe; lo más hondo, delante de la dorsal; el pedúnculo, fino.
LOMO = [
    (-0.012, 0.000), (0.012, 0.017), (0.050, 0.023), (0.078, 0.028), (0.093, 0.050), (0.120, 0.071),
    (0.160, 0.084), (0.230, 0.093), (0.310, 0.098), (0.400, 0.100),
]
DORSAL = [
    (0.430, 0.108), (0.470, 0.142), (0.515, 0.180), (0.560, 0.203), (0.578, 0.204),
    (0.572, 0.180), (0.572, 0.145), (0.590, 0.108), (0.612, 0.088),
]
PEDUNCULO = [
    (0.680, 0.072), (0.760, 0.051), (0.840, 0.032), (0.905, 0.021), (0.945, 0.020),
]
# El lóbulo de detrás, más corto por la perspectiva, la muesca y el de delante.
COLA = [
    (0.985, 0.042), (1.030, 0.072), (1.076, 0.090), (1.092, 0.088),
    (1.066, 0.056), (1.036, 0.022), (1.022, -0.004),
    (1.044, -0.030), (1.084, -0.068), (1.118, -0.112), (1.116, -0.124),
    (1.074, -0.112), (1.016, -0.078), (0.965, -0.040), (0.935, -0.022),
]
VIENTRE = [
    (0.880, -0.024), (0.800, -0.036), (0.700, -0.054), (0.600, -0.071), (0.500, -0.083), (0.400, -0.090),
    (0.330, -0.091),
]
PECTORAL = [
    (0.318, -0.096), (0.336, -0.128), (0.366, -0.164), (0.392, -0.190), (0.388, -0.198),
    (0.350, -0.188), (0.300, -0.158), (0.262, -0.122), (0.240, -0.088),
]
BARBILLA = [
    (0.190, -0.075), (0.130, -0.056), (0.088, -0.036), (0.050, -0.025), (0.012, -0.021), (-0.012, -0.012),
]


def curva(puntos, pasos=8):
    """Una Catmull-Rom cerrada por todos ellos."""
    n = len(puntos)
    sale = []
    for i in range(n):
        a, b, c, d = (puntos[(i + k) % n] for k in (-1, 0, 1, 2))
        for j in range(pasos):
            t = j / pasos
            sale.append(tuple(
                0.5 * (2 * q + (r - p) * t + (2 * p - 5 * q + 4 * r - s) * t * t + (3 * q - p - 3 * r + s) * t ** 3)
                for p, q, r, s in zip(a, b, c, d)
            ))
    return sale


CONTORNO = curva(LOMO + DORSAL + PEDUNCULO + COLA + VIENTRE + PECTORAL + BARBILLA)


def lejos(x, y):
    """Distancia con signo al contorno: positiva, dentro."""
    menor, dentro = 9.0, False
    x0, y0 = CONTORNO[-1]
    for x1, y1 in CONTORNO:
        dx, dy = x1 - x0, y1 - y0
        largo = dx * dx + dy * dy
        t = 0.0 if largo == 0 else max(0.0, min(1.0, ((x - x0) * dx + (y - y0) * dy) / largo))
        menor = min(menor, math.hypot(x - x0 - t * dx, y - y0 - t * dy))
        if (y0 > y) != (y1 > y) and x < (x1 - x0) * (y - y0) / (y1 - y0) + x0:
            dentro = not dentro
        x0, y0 = x1, y1
    return menor if dentro else -menor


def claro(s, n):
    """Lo blanco de la barriga: del pico a la mitad de la cola, con el borde que sube bajo el ojo."""
    borde = -0.030 - 0.022 * math.exp(-((s - 0.32) / 0.12) ** 2) + 0.018 * math.exp(-((s - 0.10) / 0.06) ** 2)
    cola = max(0.0, min(1.0, (0.86 - s) / 0.16))
    # Las aletas van por delante y son oscuras.
    aleta = max(0.0, min(1.0, (n + 0.108) / 0.02))
    return max(0.0, min(1.0, 0.5 + (borde - n) / 0.03)) * cola * aleta


def tono(v):
    """La tarjeta gráfica deshace la curva de sRGB al leer: se guarda ya hecha."""
    v = max(0.0, min(1.0, v))
    v = v * 12.92 if v <= 0.0031308 else 1.055 * v ** (1 / 2.4) - 0.055
    return math.floor(v * 255 + 0.5)


def mapa():
    filas = bytearray()
    for j in range(ALTO):
        filas.append(0)
        n = N1 + (N0 - N1) * (j + 0.5) / ALTO
        for i in range(ANCHO):
            s = S0 + (S1 - S0) * (i + 0.5) / ANCHO
            filas += bytes((tono(0.5 + lejos(s, n) / (2 * ALCANCE)), tono(claro(s, n)), 0, 255))
    return bytes(filas)


def png(filas):
    def trozo(clase, datos):
        return struct.pack(">I", len(datos)) + clase + datos + struct.pack(">I", zlib.crc32(clase + datos))

    cabecera = struct.pack(">IIBBBBB", ANCHO, ALTO, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + trozo(b"IHDR", cabecera) + trozo(b"IDAT", zlib.compress(filas, 9)) + trozo(b"IEND", b"")


if __name__ == "__main__":
    hecho = png(mapa())
    if "--comprobar" in sys.argv:
        igual = SALIDA.exists() and SALIDA.read_bytes() == hecho
        print("igual" if igual else "ha cambiado: vuelve a pasar scripts/delfin.py")
        sys.exit(not igual)
    SALIDA.write_bytes(hecho)
    print(SALIDA, len(hecho), "bytes")
