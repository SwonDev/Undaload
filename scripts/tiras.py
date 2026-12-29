#!/usr/bin/env python3
"""Tiras de fotogramas de los momentos: `scripts/tiras.py SALIDA`.

Pinta cada momento sin abrir ventana, en claro y oscuro, a 1120 y 390, y deja una imagen por caso.
"""
import os, re, subprocess, sys, tempfile
from collections import defaultdict
from pathlib import Path

from PIL import Image

RAIZ = Path(__file__).resolve().parent.parent
COLUMNAS, CUANTOS = 4, 12


def main() -> None:
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    salida = Path(sys.argv[1])
    salida.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="undaload-tiras-") as sueltos:
        subprocess.run(
            ["cargo", "test", "-p", "undaload-ui", "--lib", "momentos::pruebas::tiras", "--", "--ignored"],
            cwd=RAIZ,
            env=os.environ | {"UNDALOAD_TIRAS": sueltos},
            check=True,
        )
        casos = defaultdict(list)
        for f in sorted(Path(sueltos).glob("*.ppm")):
            casos[re.sub(r"-\d+$", "", f.stem)].append(f)
        for caso, fotogramas in casos.items():
            n = min(CUANTOS, len(fotogramas))
            # Repartidos de principio a fin: el último es el de después.
            elegidos = [fotogramas[i * (len(fotogramas) - 1) // max(1, n - 1)] for i in range(n)]
            piezas = [Image.open(f) for f in elegidos]
            ancho = 480 if piezas[0].width > 600 else 240
            alto = round(piezas[0].height * ancho / piezas[0].width)
            filas = -(-len(piezas) // COLUMNAS)
            tira = Image.new("RGB", (COLUMNAS * (ancho + 6) - 6, filas * (alto + 6) - 6), "#777")
            for i, p in enumerate(piezas):
                p = p.resize((ancho, alto), Image.LANCZOS)
                tira.paste(p, (i % COLUMNAS * (ancho + 6), i // COLUMNAS * (alto + 6)))
            tira.save(salida / f"{caso}.png")
    print(f"{len(casos)} tiras en {salida}")


main()
