#!/usr/bin/env python3
"""Mide cuánto se parece cada significado de las miniaturas a un título cualquiera, y lo apunta a su lado.

    scripts/significados.py http://127.0.0.1:PUERTO    # un llama-server con el EmbeddingGemma 2 de la app

«Una familia» se parece un poco a todo y «Budismo», a casi nada: lo que cuenta es cuánto pasa un título de lo
corriente de cada uno. Hay que repetirlo si cambian las frases de `datos/significados.txt` o el modelo.
Los títulos son obras muy conocidas según Wikidata (CC0).
"""
import json
import math
import pathlib
import sys
import urllib.request

DATOS = pathlib.Path(__file__).resolve().parent.parent / "crates/undaload-estampas/datos"


def vectores(donde, textos):
    todos = []
    for i in range(0, len(textos), 64):
        cuerpo = json.dumps({"model": "embeddinggemma-2", "input": textos[i:i + 64]}).encode()
        peticion = urllib.request.Request(f"{donde}/v1/embeddings", cuerpo, {"Content-Type": "application/json"})
        with urllib.request.urlopen(peticion, timeout=60) as respuesta:
            datos = sorted(json.load(respuesta)["data"], key=lambda d: d["index"])
        for d in datos:
            largo = math.sqrt(sum(x * x for x in d["embedding"])) or 1.0
            todos.append([x / largo for x in d["embedding"]])
    return todos


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    donde = sys.argv[1].rstrip("/")
    ruta = DATOS / "significados.txt"
    lineas = ruta.read_text(encoding="utf-8").splitlines()
    suyas = [(i, *l.split(": ", 1)) for i, l in enumerate(lineas) if l and not l.startswith("#")]
    titulos = [l.split("\t")[0] for l in (DATOS / "famosos.tsv").read_text(encoding="utf-8").splitlines()][::3]
    frases = vectores(donde, [f"task: search result | query: {que}" for _, _, que in suyas])
    obras = vectores(donde, [f"title: none | text: {t}" for t in titulos])
    for (i, quien, que), f in zip(suyas, frases):
        media = sum(sum(a * b for a, b in zip(f, o)) for o in obras) / len(obras)
        lineas[i] = f"{quien.split()[0]} {media:.3f}: {que}"
    ruta.write_text("\n".join(lineas) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
