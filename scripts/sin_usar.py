#!/usr/bin/env python3
"""Funciones públicas que solo llaman las pruebas: la app promete algo que no usa, o se ha quedado sin enchufar.

    scripts/sin_usar.py --comprobar   # falla si hay alguna que no esté en la lista de abajo, o si sobra alguna

Se guía por el nombre: una que se llame igual que otra usada no sale. Lo que sale, seguro que no se usa.
"""

import re
import sys
from pathlib import Path

RAIZ = Path(__file__).resolve().parent.parent
FUNCION = re.compile(
    r"^[ \t]*pub(?:\([a-z: ]+\))?[ \t]+(?:const[ \t]+|async[ \t]+|unsafe[ \t]+|extern \"C\"[ \t]+)*fn[ \t]+(\w+)", re.M
)
PALABRA = re.compile(r"\w+")

# Con su razón. Lo que se use de verdad se quita de aquí: si no, la comprobación falla.
EN_VIVO = "la usan las pruebas en vivo, que manejan la app entera desde fuera"
FUERA = "la usan las pruebas de otro crate o de `tests/`"
A_PROPOSITO = {
    "abrir_en_vivo": EN_VIVO,
    "admitir_servidores_de_aqui": "la piden los recorridos; en la app publicada no hace nada",
    "app_aislada_con_ventana": EN_VIVO,
    "cambiar_de_app_en_vivo": EN_VIVO,
    "cerrar_entrada": FUERA,
    "con_clamscan": FUERA,
    "con_escaneo": FUERA,
    "con_llavero_en_memoria": EN_VIVO,
    "con_programa": FUERA,
    "de_ensayo": "la usa el recorrido de lo comprado, con una tienda de este Mac",
    "de_un_paquete": FUERA,
    "donde_en_vivo": EN_VIVO,
    "esta_hecho": FUERA,
    "gestor_en_vivo": EN_VIVO,
    "guardar_analisis": FUERA,
    "lo_que_puede": FUERA,
    "numero_en_vivo": EN_VIVO,
    "one_shot": FUERA,
    "panel_en_vivo": EN_VIVO,
    "quitar_con_archivos": FUERA,
    "relevar_con": FUERA,
    "respuesta_sin_lo_vetado": FUERA,
    "se_salta": FUERA,
    "simular": FUERA,
    "tapada_en_vivo": EN_VIVO,
    "verificar_archivos_en": "la usan las pruebas de varios módulos; la app llama a la que cuenta por dónde va",
}


def sin_comentarios(texto: str) -> str:
    """Conserva el código. Los textos se quedan: en ellos no hay nombres de función más que por casualidad."""
    return re.sub(r"^[ \t]*//.*$", "", texto, flags=re.M)


# Lo que no empieza así detrás de un `#[cfg(test)]` es un brazo de un `match`, un campo o una variante: acaba en su coma.
DECLARACION = re.compile(
    r"(?:pub\b|fn\b|async\b|const\b|static\b|unsafe\b|extern\b|struct\b|enum\b|union\b|trait\b|impl\b|mod\b|use\b"
    r"|type\b|macro_rules!|let\b|if\b|for\b|while\b|loop\b|match\b|#|\{)"
)


def cierra(texto: str, desde: int) -> int:
    """El final del bloque, de la declaración o del brazo que empieza en `desde`."""
    hondo = 0
    suelto = DECLARACION.match(texto, desde) is None
    i = desde
    while i < len(texto):
        c = texto[i]
        if c == '"':
            i += 1
            while i < len(texto) and texto[i] != '"':
                i += 2 if texto[i] == "\\" else 1
        elif c == "'" and re.match(r"'(\\.[^']*|[^\\'])'", texto[i:]):
            i += re.match(r"'(\\.[^']*|[^\\'])'", texto[i:]).end() - 1
        elif c in "{([":
            hondo += 1
        elif c in "})]":
            # Se cierra lo que había alrededor: era lo último y no llevaba coma.
            if hondo == 0:
                return i
            hondo -= 1
            if hondo == 0 and c == "}":
                return i + 1
        elif hondo == 0 and (c == ";" or suelto and c == ","):
            return i + 1
        i += 1
    return len(texto)


# Los módulos con su propio archivo, y dónde está si se dice.
CON_ARCHIVO = re.compile(r'(?:#\[path = "([^"]+)"\]\s*)?(?:pub(?:\([a-z]+\))?\s+)?mod\s+(\w+)\s*;')


# Los que se han puesto con su ruta: tienen los suyos al lado, como un `mod.rs`.
CON_RUTA: set[Path] = set()


def archivos_de(ruta: Path, texto: str) -> set[Path]:
    """Dónde pueden estar los módulos que declara `texto`, que es de `ruta`."""
    al_lado = ruta.name in ("lib.rs", "main.rs", "mod.rs") or ruta in CON_RUTA
    carpeta = ruta.parent if al_lado else ruta.with_suffix("")
    # Uno escrito dentro de otro va en su carpeta.
    if (dentro := re.match(r"(?:pub(?:\([a-z]+\))?\s+)?mod\s+(\w+)\s*\{", texto)) is not None:
        carpeta /= dentro[1]
    suyos: set[Path] = set()
    for donde, nombre in CON_ARCHIVO.findall(texto):
        if donde:
            CON_RUTA.add(ruta.parent / donde)
        suyos |= {ruta.parent / donde} if donde else {carpeta / f"{nombre}.rs", carpeta / nombre}
    return suyos


def separar(ruta: Path) -> tuple[str, set[Path]]:
    """El código que va en la app y los módulos que son solo de las pruebas."""
    texto = sin_comentarios(ruta.read_text(encoding="utf-8"))
    de_pruebas: set[Path] = set()
    while (marca := re.search(r"#\[cfg\(test\)\]\s*", texto)) is not None:
        fin = cierra(texto, marca.end())
        de_pruebas |= archivos_de(ruta, texto[marca.end() : fin])
        texto = texto[: marca.start()] + texto[fin:]
    return texto, de_pruebas


def main() -> int:
    codigo: dict[Path, str] = {}
    fuera: set[Path] = set()
    for ruta in sorted(RAIZ.glob("crates/*/src/**/*.rs")):
        codigo[ruta], suyos = separar(ruta)
        fuera |= suyos
    # Lo que cuelga de un módulo de pruebas también lo es, esté donde esté.
    vistos: set[Path] = set()
    while por_ver := [r for r in codigo if r in fuera and r not in vistos]:
        for ruta in por_ver:
            vistos.add(ruta)
            fuera |= archivos_de(ruta, codigo[ruta])
    codigo = {r: t for r, t in codigo.items() if not any(f == r or f in r.parents for f in fuera)}
    veces: dict[str, int] = {}
    for texto in codigo.values():
        for palabra in PALABRA.findall(texto):
            veces[palabra] = veces.get(palabra, 0) + 1
    definidas: dict[str, list[str]] = {}
    for ruta, texto in codigo.items():
        for nombre in FUNCION.findall(texto):
            definidas.setdefault(nombre, []).append(str(ruta.relative_to(RAIZ)))
    sueltas = {n: donde for n, donde in definidas.items() if veces[n] == len(donde) and n != "main"}
    nuevas = sorted(set(sueltas) - set(A_PROPOSITO))
    sobran = sorted(set(A_PROPOSITO) - set(sueltas))
    for nombre in nuevas:
        print(f"{nombre}: no la llama la app ({', '.join(sueltas[nombre])})")
    for nombre in sobran:
        print(f"{nombre}: ya se usa o ya no está; quítala de la lista de scripts/sin_usar.py")
    return 1 if nuevas or sobran else 0


if __name__ == "__main__":
    sys.exit(main())
