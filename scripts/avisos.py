#!/usr/bin/env python3
"""Los avisos de todo lo ajeno, en un solo texto: lo que va dentro de la app, con su licencia entera, y lo que se
descarga aparte. Es lo mismo que enseña Ajustes › Licencias. Escribe en la salida."""
import gzip
import json
from pathlib import Path

RAIZ = Path(__file__).resolve().parent.parent


def leer(nombre):
    return json.loads(gzip.decompress((RAIZ / "licencias" / nombre).read_bytes()))


raya = "=" * 100
print("Undaload: avisos y licencias de terceros\n")
print("El código de Undaload va con la licencia MIT, al final de este texto. Lo que sigue es de otras personas.\n")
print(f"{raya}\n1. VA DENTRO DE LA APP\n{raya}")
for entrada in leer("lista.json.gz"):
    print(f"\n{raya}\n{entrada['nombre']} ({entrada['id']})\n")
    for p in entrada["piezas"]:
        autores = f", de {', '.join(p['autores'])}" if p["autores"] else ""
        print(f"  - {p['nombre']} {p['version']}{autores}{' · ' + p['web'] if p['web'] else ''}")
    print(f"\n{entrada['texto'].strip()}")
aparte = leer("aparte.json.gz")
print(f"\n{raya}\n2. NO VA DENTRO: LO DESCARGA CADA MAC DE SU SITIO OFICIAL\n{raya}\n")
for nombre, suyas in sorted(aparte["de"].items()):
    print(f"  - {nombre}: {', '.join(suyas)}")
for clave, texto in sorted(aparte["textos"].items()):
    print(f"\n{raya}\n{clave}\n\n{texto.strip()}")
print(f"\n{raya}\n3. UNDALOAD\n{raya}\n\n{(RAIZ / 'LICENSE').read_text('utf-8').strip()}")
