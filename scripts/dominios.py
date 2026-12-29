#!/usr/bin/env python3
"""Rehace la lista de dominios públicos: bajo cuáles registra cualquiera el suyo («org.uk», «github.io»). MPL-2.0.

    python3 scripts/dominios.py [crates/undaload-sources/datos/dominios.txt.gz]

Es la de publicsuffix.org, entera y sin cambiar ninguna regla: sin comentarios, con cada nombre como va por la red («xn--…») y por
orden, que se busca por mitades. La primera línea dice de cuándo es: se pone igual en `scripts/licencias.py`, y una prueba lo mira.
"""
import gzip, sys, urllib.request

SITIO = "https://publicsuffix.org/list/public_suffix_list.dat"


def por_la_red(regla):
    trozo = lambda t: t if t.isascii() else "xn--" + t.lower().encode("punycode").decode()
    return ".".join(trozo(t) for t in regla.split("."))


pedido = urllib.request.Request(SITIO, headers={"User-Agent": "Undaload/0.1 (desktop application)"})
with urllib.request.urlopen(pedido, timeout=60) as r:
    lineas = [linea.strip() for linea in r.read().decode().splitlines()]
fecha = next(linea for linea in lineas if linea.startswith("// VERSION:")).split()[2][:10]
reglas = sorted({por_la_red(linea.split()[0]) for linea in lineas if linea and not linea.startswith("//")})
if len(reglas) < 9_000 or not {"com", "org.uk", "github.io", "*.ck", "!www.ck"} <= set(reglas):
    sys.exit("No parece la lista entera: no se toca la que hay")
salida = sys.argv[1] if len(sys.argv) > 1 else "crates/undaload-sources/datos/dominios.txt.gz"
with open(salida, "wb") as f:
    f.write(gzip.compress(("\n".join([f"# {fecha}", *reglas]) + "\n").encode(), 9, mtime=0))
print(f"{salida}: {len(reglas)} reglas del {fecha}")
