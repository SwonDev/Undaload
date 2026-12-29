#!/usr/bin/env python3
"""Rehace la lista de títulos que se sugieren al escribir: películas, series, juegos y libros conocidos, de Wikidata (CC0).
También cómics, música y juegos libres, que solo sirven para corregir lo que está mal escrito.

    python3 scripts/titulos.py [crates/undaload-sources/datos/titulos.tsv.gz]

Entran los que tienen página en bastantes Wikipedias, y no entra nada pornográfico ni erótico. Pregunta nueve veces a
QLever, el buscador de Wikidata de la Universidad de Friburgo. Cada línea: clase, año, nombre en español, en inglés y en
chino; los dos últimos, solo si son otros. La primera dice de cuándo es. Van de más a menos conocidos.
"""
import csv, datetime, gzip, io, re, sys, time, urllib.error, urllib.parse, urllib.request

SITIO = "https://qlever.dev/api/wikidata"
PREFIJOS = """PREFIX wd: <http://www.wikidata.org/entity/> PREFIX wdt: <http://www.wikidata.org/prop/direct/>
PREFIX wikibase: <http://wikiba.se/ontology#> PREFIX rdfs: <http://www.w3.org/2000/01/rdf-schema#> """
# Qué es, por su clase, y en cuántas Wikipedias tiene que estar. De animación, cortos y para la tele, también. Los cortos y
# las novelas tienen página en menos.
CLASES = [
    ("p", "Q11424 Q202866 Q29168811 Q506240 Q20650540", 15),
    ("p", "Q24862 Q17517379", 8),
    ("s", "Q5398426 Q1259759 Q581714 Q63952888", 10),
    ("j", "Q7889", 10),
    ("l", "Q7725634 Q8261 Q47461344 Q49084 Q25379 Q149537", 12),
    # Estos no se sugieren.
    ("c", "Q1004 Q14406742 Q21198342 Q1760610 Q213369 Q838795 Q3297186 Q2831984", 6),
    ("m", "Q7366 Q134556 Q482994 Q208569 Q105543609 Q207628 Q9734 Q1344 Q2743 Q2188189", 14),
]
# Los juegos libres tienen página en pocas. Con licencia apuntada basta.
LIBRES = ("g", "Q7889", 3, "?x wdt:P275 ?libre .")
SE_SUGIEREN = "psjl"
# Cine y juegos pornográficos o eróticos, «hentai», «ecchi», «eroge» y «sexploitation», con todas sus clases de debajo.
FUERA = "Q185529 Q291 Q599558 Q172067 Q219559 Q1046788 Q3362070 Q2292320 Q2000136"
IDIOMAS = {"es": ["es"], "en": ["en"], "mul": ["mul"], "zh": ["zh-hans", "zh-cn", "zh"]}


def preguntar(consulta):
    datos = urllib.parse.urlencode({"query": PREFIJOS + consulta}).encode()
    cabeceras = {"User-Agent": "Undaload/0.1 (desktop application)", "Accept": "text/tab-separated-values"}
    pedido = urllib.request.Request(SITIO, data=datos, headers=cabeceras)
    while True:
        try:
            with urllib.request.urlopen(pedido, timeout=120) as r:
                filas = csv.reader(io.StringIO(r.read().decode()), delimiter="\t", quoting=csv.QUOTE_NONE)
            break
        except urllib.error.HTTPError as e:
            # Da unos minutos de consulta por hora. Cuando se acaban, dice cuánto hay que esperar.
            if e.code != 429:
                raise
            time.sleep(int(e.headers.get("Retry-After", 60)) + 30)
    next(filas)
    return list(filas)


def nombre(celda):
    suyo = re.match(r'^"(.*)"@[\w-]+$', celda, re.S)
    return " ".join(suyo[1].replace('\\"', '"').split()) if suyo else ""


def de_clase(tipos, minimo, ademas=""):
    tipos = " ".join("wd:" + t for t in tipos.split())
    nombres = " ".join(
        f'OPTIONAL {{ ?x rdfs:label ?{k}{i} . FILTER(LANG(?{k}{i}) = "{idioma}") }}'
        for k, suyos in IDIOMAS.items() for i, idioma in enumerate(suyos))
    pide = " ".join(f"(SAMPLE(?{k}{i}) AS ?n{k}{i})" for k, suyos in IDIOMAS.items() for i in range(len(suyos)))
    return preguntar(f"""SELECT ?x ?s (MIN(?f) AS ?a) {pide} WHERE {{ VALUES ?t {{ {tipos} }} ?x wdt:P31 ?t . {ademas}
        ?x wikibase:sitelinks ?s . FILTER(?s >= {minimo}) {nombres} OPTIONAL {{ ?x wdt:P577|wdt:P580 ?f }} }} GROUP BY ?x ?s""")


def main():
    destino = sys.argv[1] if len(sys.argv) > 1 else "crates/undaload-sources/datos/titulos.tsv.gz"
    fuera = " ".join("wd:" + t for t in FUERA.split())
    fuera = {f[0] for f in preguntar(f"SELECT DISTINCT ?x WHERE {{ VALUES ?p {{ {fuera} }} ?x (wdt:P136|wdt:P31)/wdt:P279* ?p }}")}
    salen, vistos = [], set()
    for clase, *cuales in [*CLASES, LIBRES]:
        for x, s, a, es, en, mul, *zh in de_clase(*cuales):
            es, en, mul = nombre(es), nombre(en), nombre(mul)
            zh = next(filter(None, map(nombre, zh)), "")
            es, en = es or mul or en, en or mul
            if x in fuera or x in vistos or not es:
                continue
            vistos.add(x)
            ano = a[:4] if re.match(r"^\d{4}-", a) else ""
            salen.append((clase not in SE_SUGIEREN, -int(s), clase, ano, es, en if en != es else "", zh if zh not in (es, en) else ""))
    salen.sort()
    lineas = [f"# Wikidata, CC0-1.0, {datetime.date.today().isoformat()}"]
    lineas += ["\t".join(s[2:]).rstrip("\t") for s in salen]
    with open(destino, "wb") as f:
        # Sin fecha dentro: con los mismos datos sale el mismo archivo.
        f.write(gzip.compress(("\n".join(lineas) + "\n").encode(), 9, mtime=0))
    print(len(salen), "títulos;", len(fuera), "apartados;", sum(map(len, lineas)), "letras")


if __name__ == "__main__":
    main()
