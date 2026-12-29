#!/usr/bin/env python3
"""Regenera crates/undaload-brain/datos/modelos.json: qué se descarga para el asistente.

Los tamaños y las huellas salen de la API de Hugging Face (`lfs.oid`) en una revisión fijada, y el
reparto de cada cuantización (expertos, tabla y resto), de la cabecera de sus propios archivos. No se
baja ningún peso: solo los primeros megas de cada uno.

    scripts/modelos.py              regenera el archivo
    scripts/modelos.py --comprobar  falla si lo publicado en esas revisiones ya no coincide
"""

import hashlib
import json
import struct
import sys
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from functools import cache
from pathlib import Path

DESTINO = Path(__file__).resolve().parent.parent / "crates/undaload-brain/datos/modelos.json"
# El que se baja: los ocho tamaños de ISTA, sin censura. Su tabla de palabras va aparte y es la misma para todos los tamaños.
ABIRAY = ("Abiray/Qwen4-35B-A3B-GSQ-RCO-Uncensored-abliterated-GGUF", "8146eb9103ec713fe1b0d34d8d3e93a90283e2ff")
TABLA = "ngram/Qwen4-35B-A3B-ngram-IQ4_NL.gguf"
# Otras de la misma tabla que valen si ya están en el Mac: con más bits.
ISTA = ("ISTA-DASLab/Qwen4-35B-A3B-GSQ-RCO-GGUF", "5b8788d17dd22efd7ba0b78c05ac2d02ce35a121")
TAMBIEN = ["ngram/Qwen4-35B-A3B-ngram-BF16.gguf", "ngram/Qwen4-35B-A3B-ngram-Q8_0.gguf"]
# De reserva, por si un día quitan el otro: la misma compresión, sin censura de otro autor, y le vale la misma tabla.
SC117 = ("SC117/Qwen4-35B-A3B-abliterated-GSQ-RCO-GGUF", "6e9fe5b00021fe8b28d062e8467598b855819dc0")
# El de antes: lo último a lo que se cae, y para quien ya lo tenga.
ATOMIC = ("AtomicChat/Qwen4-35B-A3B-Uncensored-GGUF", "49f35b4c7e2180028143ce868754e005f9912439")
# El de los Mac donde no va el grande: un solo archivo.
PEQUENO = ("barozp/Nanbeige4.3-3B-Uncensored-GGUF", "94df8cf09d5d5f693c495c63ab5191dd0724bbba")
PEQUENO_ARCHIVO = ("Nanbeige4.3-3B-Q4_K_M", "Nanbeige4.3-3B-Uncensored-Q4_K_M.gguf")
# El que se bajaba hasta la 0.66.1, que su autor cerró: a quien lo tenga le sigue valiendo.
PEQUENO_DE_ANTES = {"bytes": 2574808416, "sha256": "897d21c879530e175e24612be6865bb6be1482ff79c1f5ae12a45797495c1267"}
# Otros sitios con archivos de la misma huella, por si los quitan del suyo. El nombre puede ser otro.
ESPEJOS = [
    ("RanYunQing/Qwen4-35B-A3B-Uncensored-GGUF", "103b1535d2fa4955009bd320c5c9477213f2a278"),
    ("AtomicChat/Qwen4-35B-A3B-Uncensored-Unlooped-GGUF", "508c90c063883af276abe2906519491f701cc242"),
    ("Lordjayder/Qwen4-35B-A3B-GSQ-RCO-Uncensored-abliterated-GGUF", "240c111734d7eb0027e791b995768fcdcaa63c9b"),
    ("Hilario94/Qwen4-35B-A3B-abliterated-GSQ-RCO-GGUF", "819f607b9a4dc4f59bdadcd1d0f3264e4bac6214"),
    ("Maxens404/Qwen4-35B-A3B-abliterated-GSQ-RCO-GGUF", "2a647f015bf7cce897464fccee94a54b8f059ee0"),
    ("OSMIA/OSM-IA-Nanbeige4.3-3B-Uncensored-GGUF", "5e083e5ab7fd6b0b1e4642a011fb2e5f98687f03"),
]
# Lo mismo con el borrador: su carpeta en cada sitio.
ESPEJOS_BORRADOR = [
    ("CanadaApollo6/Qwen4-35B-A3B-Dflash2", "7f35bcc175de7a660f01f55d0d74a81d924c8d3d", ""),
    ("AtomicChat/Qwen4-35B-A3B-Uncensored-GSQ-RCO-GGUF", "04808b9a4fb979cf9c23417b72b8725854fadd4b", "dflash2/"),
]
BORRADOR = ("RadixArk/Qwen4-35B-A3B-Dflash2", "162f0a55c9d0649a91eaf7d4514df15f6c5c95c8")
# De menos a más.
CUANTIZACIONES = [
    (ATOMIC, "AD-IQ2_XXS"), (ATOMIC, "AD-IQ2_XS"), (SC117, "SC117-IQ2_S"), (ABIRAY, "IQ2_S"), (ABIRAY, "Q3_K_XXS"),
    (ABIRAY, "Q2_K_XL"), (SC117, "SC117-IQ3_XXS"), (ABIRAY, "IQ3_XXS"), (ABIRAY, "Q3_K"), (ABIRAY, "IQ3_S"),
    (ABIRAY, "Q3_K_XL"), (ATOMIC, "AD-IQ3_S"), (ABIRAY, "Q4_K_S"), (ATOMIC, "AD-IQ4_XS"), (ATOMIC, "AD-Q4_K_M"),
    (ATOMIC, "AD-Q5_K_M"), (ATOMIC, "AD-Q6_K"), (ATOMIC, "Q8_0"),
]
TROZO = 4 << 20
FORMATOS = {0: "B", 1: "b", 2: "H", 3: "h", 4: "I", 5: "i", 6: "f", 7: "?", 10: "Q", 11: "q", 12: "d"}


def pedir(url, rango=None):
    cabeceras = {"User-Agent": "curl"}
    if rango:
        cabeceras["Range"] = f"bytes={rango[0]}-{rango[1]}"
    for queda in (3, 2, 1, 0):
        try:
            with urllib.request.urlopen(urllib.request.Request(url, headers=cabeceras), timeout=30) as r:
                return r.read()
        except TimeoutError:
            if not queda:
                raise


def archivos(repo, revision):
    lista = json.loads(pedir(f"https://huggingface.co/api/models/{repo}/tree/{revision}?recursive=true"))
    return {a["path"]: a for a in lista if a["type"] == "file"}


def dia_de(repo, revision):
    """De qué día es una revisión: es su versión en la lista de piezas."""
    ficha = json.loads(pedir(f"https://huggingface.co/api/models/{repo}/revision/{revision}"))
    return ficha["lastModified"][:10].replace("-", ".")


def espejos():
    """De cada huella, dónde más está."""
    donde = {}
    for repo, revision in ESPEJOS:
        for nombre, archivo in archivos(repo, revision).items():
            if "lfs" in archivo:
                url = f"https://huggingface.co/{repo}/resolve/{revision}/{nombre}"
                # Uno por sitio: el mismo archivo puede estar allí con varios nombres.
                donde.setdefault(archivo["lfs"]["oid"], {}).setdefault(repo, url)
    return donde


def espejos_del_borrador(piezas):
    """Los sitios que tienen los mismos archivos. El que no va por LFS se compara entero."""
    for repo, revision, carpeta in ESPEJOS_BORRADOR:
        publicados = archivos(repo, revision)
        for pieza in piezas:
            suyo = publicados[carpeta + pieza["archivo"]]
            url = f"https://huggingface.co/{repo}/resolve/{revision}/{carpeta}{pieza['archivo']}"
            huella = suyo["lfs"]["oid"] if "lfs" in suyo else hashlib.sha256(pedir(url)).hexdigest()
            if (suyo["size"], huella) != (pieza["bytes"], pieza["sha256"]):
                raise SystemExit(f"No es el mismo archivo: {url}")
            pieza.setdefault("espejos", []).append(url)


class Cabecera:
    """Lee un GGUF por trozos, solo hasta donde empiezan los pesos."""

    def __init__(self, url):
        self.url, self.datos, self.pos = url, b"", 0

    def leer(self, n):
        while len(self.datos) < self.pos + n:
            desde = len(self.datos)
            self.datos += pedir(self.url, (desde, desde + TROZO - 1))
        self.pos += n
        return self.datos[self.pos - n:self.pos]

    def numero(self, formato):
        return struct.unpack("<" + formato, self.leer(struct.calcsize("<" + formato)))[0]

    def texto(self):
        return self.leer(self.numero("Q")).decode("utf-8", "replace")

    def valor(self, tipo):
        if tipo == 8:
            return self.texto()
        if tipo == 9:
            de, cuantos = self.numero("I"), self.numero("Q")
            for _ in range(cuantos):
                self.valor(de)
            return cuantos
        return self.numero(FORMATOS[tipo])

    def tensores(self, tamano):
        """Nombre y bytes de cada tensor, y los metadatos."""
        if self.leer(4) != b"GGUF":
            raise SystemExit(f"No es un GGUF: {self.url}")
        self.numero("I")
        tensores, claves = self.numero("Q"), self.numero("Q")
        metadatos = {}
        for _ in range(claves):
            clave = self.texto()
            metadatos[clave] = self.valor(self.numero("I"))
        lista = []
        for _ in range(tensores):
            nombre = self.texto()
            for _ in range(self.numero("I")):
                self.numero("Q")
            self.numero("I")
            lista.append((self.numero("Q"), nombre))
        inicio = (self.pos + 31) // 32 * 32
        lista.sort()
        finales = [desde for desde, _ in lista[1:]] + [tamano - inicio]
        return [(nombre, fin - desde) for (desde, nombre), fin in zip(lista, finales)], metadatos


@cache
def tensores_de(url, tamano):
    return Cabecera(url).tensores(tamano)


def cuantizacion(de, sigla, publicados):
    raiz = {
        ABIRAY: f"Qwen4-35B-A3B-Uncensored-GSQ-RCO-{sigla}",
        ATOMIC: f"Qwen4-35B-A3B-Uncensored-{sigla}",
        SC117: f"Qwen4-35B-A3B-GSQ-RCO-{sigla.removeprefix('SC117-')}-abliterated",
    }[de]
    trozos, reparto = [], {"expertos": 0, "expertos_mtp": 0, "tabla": 0, "resto": 0}
    for i in (1, 2):
        nombre = f"{raiz}-{i:05}-of-00002.gguf"
        # Los motores buscan la tabla al lado, con el nombre del modelo.
        aparte = de != ATOMIC and i == 2
        (suyo, version), sitio = (ABIRAY, TABLA) if aparte else (de, nombre)
        archivo = publicados[suyo][sitio]
        url = f"https://huggingface.co/{suyo}/resolve/{version}/{sitio}"
        trozo = {"archivo": nombre, "bytes": archivo["size"], "sha256": archivo["lfs"]["oid"]}
        if aparte:
            otras = [publicados[ISTA[0]][otra] for otra in TAMBIEN]
            trozo |= {
                "sitio": url,
                "tambien": [{"bytes": o["size"], "sha256": o["lfs"]["oid"]} for o in otras],
            }
        trozos.append(trozo)
        tensores, metadatos = tensores_de(url, archivo["size"])
        # El último bloque es el que se usa solo para adelantar palabras (MTP).
        if i == 1:
            ultimo = metadatos["qwen4exp.block_count"] - 1
        for tensor, ocupa in tensores:
            if "per_layer_token_embd" in tensor:
                reparto["tabla"] += ocupa
            elif "_exps" not in tensor:
                reparto["resto"] += ocupa
            elif tensor.startswith(f"blk.{ultimo}."):
                reparto["expertos_mtp"] += ocupa
            else:
                reparto["expertos"] += ocupa
    return {**origen(de), "sigla": sigla, "reserva": de != ABIRAY, "trozos": trozos, **reparto}


def origen(de):
    """De dónde sale y en qué carpeta se guarda: la que le pondría la persona al bajarlo por su cuenta."""
    repo, revision = de
    return {"repo": repo, "revision": revision, "carpeta": repo.split("/")[1]}


def pequeno():
    (repo, revision), (sigla, nombre) = PEQUENO, PEQUENO_ARCHIVO
    archivo = archivos(repo, revision)[nombre]
    url = f"https://huggingface.co/{repo}/resolve/{revision}/{nombre}"
    tensores, _ = Cabecera(url).tensores(archivo["size"])
    trozo = {"archivo": nombre, "bytes": archivo["size"], "sha256": archivo["lfs"]["oid"],
             "tambien": [PEQUENO_DE_ANTES]}
    resto = sum(ocupa for _, ocupa in tensores)
    una = {**origen(PEQUENO), "sigla": sigla, "reserva": False, "trozos": [trozo],
           "expertos": 0, "expertos_mtp": 0, "tabla": 0, "resto": resto}
    return {"nombre": "Nanbeige4.3 3B", "cuantizaciones": [una]}


def generar():
    publicados = {de[0]: archivos(*de) for de in (ABIRAY, SC117, ATOMIC, ISTA)}
    with ThreadPoolExecutor(8) as hilos:
        lista = list(hilos.map(lambda una: cuantizacion(*una, publicados), CUANTIZACIONES))
    borrador = archivos(*BORRADOR)
    config = borrador["config.json"]
    # Lo que no va por LFS no trae SHA-256: se calcula con el archivo, que son 2 KB.
    contenido = pedir(f"https://huggingface.co/{BORRADOR[0]}/resolve/{BORRADOR[1]}/config.json")
    if len(contenido) != config["size"]:
        raise SystemExit("config.json no mide lo publicado")
    piezas = [
        {"archivo": "config.json", "bytes": len(contenido),
         "sha256": hashlib.sha256(contenido).hexdigest()},
        {"archivo": "model.safetensors", "bytes": borrador["model.safetensors"]["size"],
         "sha256": borrador["model.safetensors"]["lfs"]["oid"]},
    ]
    espejos_del_borrador(piezas)
    datos = {
        "pesos": {"nombre": "Qwen4 35B", "version": dia_de(*ABIRAY), "cuantizaciones": lista},
        "borrador": {"repo": BORRADOR[0], "revision": BORRADOR[1], "version": dia_de(*BORRADOR),
                     "piezas": piezas},
        "pequeno": pequeno(),
    }
    donde = espejos()
    for modelo in (datos["pesos"], datos["pequeno"]):
        for una in modelo["cuantizaciones"]:
            for trozo in una["trozos"]:
                sitios = donde.get(trozo["sha256"], {})
                trozo["espejos"] = [url for repo, url in sitios.items() if repo != una["repo"]]
    return json.dumps(datos, ensure_ascii=False, indent=2) + "\n"


def main():
    nuevo = generar()
    if "--comprobar" in sys.argv[1:]:
        if not DESTINO.is_file() or DESTINO.read_text(encoding="utf-8") != nuevo:
            raise SystemExit("modelos.json no coincide con lo publicado: scripts/modelos.py")
        print("modelos.json coincide con lo publicado")
        return
    DESTINO.parent.mkdir(parents=True, exist_ok=True)
    DESTINO.write_text(nuevo, encoding="utf-8")
    print(f"Escrito {DESTINO}")


if __name__ == "__main__":
    main()
