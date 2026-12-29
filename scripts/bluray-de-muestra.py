#!/usr/bin/env python3
"""bluray-de-muestra.py vídeo.m2ts segundos carpeta : un Blu-ray sin protección con un solo título, para las pruebas.

El vídeo lo hace ffmpeg (H.264 y AC-3 en un M2TS): aquí se escriben los índices que lo convierten en un disco."""
import os, shutil, struct, sys

video, segundos, carpeta = sys.argv[1], float(sys.argv[2]), sys.argv[3]
B = os.path.join(carpeta, "BDMV")
for d in ("PLAYLIST", "CLIPINF", "STREAM", "BACKUP"):
    os.makedirs(os.path.join(B, d), exist_ok=True)
shutil.copy(video, os.path.join(B, "STREAM", "00000.m2ts"))
datos = open(video, "rb").read()
paquetes = len(datos) // 192
IMAGEN, SONIDO = 0x1011, 0x1100


def u(n, *v):
    return struct.pack(">" + {1: "B", 2: "H", 4: "I", 8: "Q"}[n] * len(v), *v)


def con_largo(n, b):
    return u(n, len(b)) + b


def pts(pid):
    """El primero y el último de una pista, a 45 kHz, y el paquete en el que va cada imagen completa."""
    hay, claves = [], []
    for i in range(paquetes):
        p = datos[i * 192 + 4 : i * 192 + 192]
        if ((p[1] & 31) << 8 | p[2]) != pid or not p[1] & 0x40:
            continue
        o = 4 + (p[4] + 1 if p[3] & 0x20 else 0)
        if p[o : o + 3] != b"\0\0\1" or not p[o + 7] & 0x80:
            continue
        a = p[o + 9 : o + 14]
        t = (a[0] >> 1 & 7) << 30 | a[1] << 22 | (a[2] >> 1) << 15 | a[3] << 7 | a[4] >> 1
        hay.append(t)
        if p[3] & 0x20 and p[4] and p[5] & 0x40:
            claves.append((t, i))
    return min(hay) // 2, max(hay) // 2, claves


entra, _, claves = pts(IMAGEN)
sale = entra + int(segundos * 45000)
atributos = [con_largo(1, u(1, 0x1B, 0x61) + bytes(3)), con_largo(1, u(1, 0x81, 0x31) + b"spa")]
pistas = b"".join(con_largo(1, u(1, 1) + u(2, pid) + bytes(6)) + a for pid, a in zip((IMAGEN, SONIDO), atributos))
stn = con_largo(2, bytes(2) + u(1, 1, 1, 0, 0, 0, 0, 0) + bytes(5) + pistas)
trozo = b"00000M2TS" + u(2, 1) + u(1, 0) + u(4, entra, sale) + bytes(8) + u(1, 0, 0) + u(2, 0) + stn
lista = con_largo(4, bytes(2) + u(2, 1, 0) + con_largo(2, trozo))
marcas = b"".join(u(1, 0, 1) + u(2, 0) + u(4, entra + int(t * 45000)) + u(2, 0xFFFF) + u(4, 0) for t in (0, segundos / 2))
marcas = con_largo(4, u(2, 2) + marcas)
ajustes = con_largo(4, u(1, 0, 1) + u(2, 0) + bytes(8) + u(2, 0))
en = 40 + len(ajustes)
mpls = b"MPLS0200" + u(4, en, en + len(lista), 0) + bytes(20) + ajustes + lista + marcas
open(os.path.join(B, "PLAYLIST", "00000.mpls"), "wb").write(mpls)

clip = con_largo(4, bytes(2) + u(1, 1, 1) + u(4, 0, len(datos) // int(segundos + 1), paquetes) + bytes(128)
                 + con_largo(2, u(1, 0x80) + b"HDMV" + bytes(25)))
secuencia = con_largo(4, u(1, 0, 1) + u(4, 0) + u(1, 1, 0) + u(2, 0x1001) + u(4, 0, entra, sale))
programa = con_largo(4, u(1, 0, 1) + u(4, 0) + u(2, 0x100) + u(1, 2, 0)
                     + b"".join(u(2, pid) + con_largo(1, a[1:] + bytes(21 - len(a) + 1)) for pid, a in zip((IMAGEN, SONIDO), atributos)))
# Dónde empieza cada imagen completa: los once bits altos de su momento por un lado y los bajos por otro.
gruesos, finos = [], []
for t, i in claves:
    alto, bajo = t >> 19 & 0x3FFF, t >> 9 & 0x7FF
    if not gruesos or gruesos[-1][1:] != (alto, i >> 17):
        gruesos.append((len(finos), alto, i >> 17))
    finos.append((bajo, i & 0x1FFFF))
mapa = u(4, 4 + 8 * len(gruesos)) + b"".join(u(4, r << 14 | a, p << 17 | finos[r][1]) for r, a, p in gruesos) \
    + b"".join(u(4, b << 17 | p) for b, p in finos)
entrada = u(2, IMAGEN) + (1 << 34 | len(gruesos) << 18 | len(finos)).to_bytes(6, "big") + u(4, 14)
cpi = con_largo(4, u(2, 1) + bytes(1) + u(1, 1) + entrada + mapa)
a = 40 + len(clip)
b = a + len(secuencia)
c = b + len(programa)
clpi = b"HDMV0200" + u(4, a, b, c, c + len(cpi), 0) + bytes(12) + clip + secuencia + programa + cpi + con_largo(4, b"")
open(os.path.join(B, "CLIPINF", "00000.clpi"), "wb").write(clpi)

# Al meterlo, y su único título, llevan a la misma orden: ver la lista 0.
app = con_largo(4, bytes(34))
objeto = u(1, 0x40) + bytes(3) + u(2, 0)
indices = con_largo(4, objeto + bytes(6) + u(1, 0x40) + bytes(3) + u(2, 0) + bytes(6) + u(2, 1) + objeto + bytes(6))
open(os.path.join(B, "index.bdmv"), "wb").write(b"INDX0200" + u(4, 40 + len(app), 0) + bytes(24) + app + indices)
orden = u(2, 0x8000, 1) + u(4, 0x22800000, 0, 0)
objetos = con_largo(4, bytes(4) + u(2, 1) + orden)
open(os.path.join(B, "MovieObject.bdmv"), "wb").write(b"MOBJ0200" + u(4, 0) + bytes(28) + objetos)
