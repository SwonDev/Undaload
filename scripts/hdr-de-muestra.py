#!/usr/bin/env python3
"""hdr-de-muestra.py carpeta : vídeos HDR de valor conocido, para comprobar la luz con números.

Ocho barras grises de lo oscuro a lo claro: en `hdr-pq.mkv` y `hdr-pq-4000.mkv` valen los nits de `PQ` y
`PQ_4000`; en `hdr-hlg.mkv`, la señal de `HLG`, donde 0,75 es el blanco de un documento. No baja nada."""

import struct
import subprocess
import sys

ANCHO, ALTO, CUADROS = 1280, 720, 96
PQ = [0.1, 10, 100, 203, 400, 600, 800, 1000]
PQ_4000 = [0.1, 10, 100, 203, 1000, 2000, 3000, 4000]
HLG = [0.0, 0.25, 0.38, 0.5, 0.75, 0.85, 0.95, 1.0]


def a_pq(nits):
    """La señal de unos nits (SMPTE ST 2084)."""
    y = (nits / 10_000) ** 0.1593017578125
    return ((0.8359375 + 18.8515625 * y) / (1 + 18.6875 * y)) ** 78.84375


def hacer(sale, curva, senales, pantalla=None):
    luces = [round(64 + 876 * s) for s in senales]
    fila = b"".join(struct.pack("<H", luces[x * len(luces) // ANCHO]) for x in range(ANCHO))
    cuadro = fila * ALTO + struct.pack("<H", 512) * (ANCHO * ALTO // 2)
    x265 = f"log-level=none:lossless=1:repeat-headers=1:colorprim=bt2020:transfer={curva}:colormatrix=bt2020nc"
    if pantalla:
        x265 += (
            ":hdr10=1:master-display=G(13250,34500)B(7500,3000)R(34000,16000)WP(15635,16450)"
            f"L({pantalla * 10_000},1):max-cll={pantalla},400"
        )
    color = ["-color_trc", curva, "-color_primaries", "bt2020", "-colorspace", "bt2020nc"]
    orden = ["ffmpeg", "-nostdin", "-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "yuv420p10le"]
    orden += ["-s", f"{ANCHO}x{ALTO}", "-r", "24", *color, "-i", "pipe:0", "-c:v", "libx265"]
    orden += ["-preset", "ultrafast", "-x265-params", x265, *color, sale]
    with subprocess.Popen(orden, stdin=subprocess.PIPE) as p:
        for _ in range(CUADROS):
            p.stdin.write(cuadro)
        p.stdin.close()
        if p.wait() != 0:
            sys.exit(f"ffmpeg no ha podido con {sale}")


carpeta = sys.argv[1]
hacer(f"{carpeta}/hdr-pq.mkv", "smpte2084", map(a_pq, PQ), 1000)
hacer(f"{carpeta}/hdr-pq-4000.mkv", "smpte2084", map(a_pq, PQ_4000), 4000)
hacer(f"{carpeta}/hdr-hlg.mkv", "arib-std-b67", HLG)
