#!/usr/bin/env python3
"""Junta la página en un solo archivo, con la huella de su guion y de su estilo en la política de seguridad. arma.py [DESTINO]"""
import base64, hashlib, subprocess, sys, tempfile
from pathlib import Path

AQUI = Path(__file__).resolve().parent
ICONO = AQUI.parent.parent.parent / "assets/icono-puntos.png"


def huella(texto):
    return "sha256-" + base64.b64encode(hashlib.sha256(texto.encode()).digest()).decode()


def icono():
    with tempfile.TemporaryDirectory() as t:
        chico = Path(t) / "i.png"
        orden = ["/usr/bin/sips", "-z", "84", "84", str(ICONO), "--out", str(chico)]
        subprocess.run(orden, check=True, stdout=subprocess.DEVNULL)
        return base64.b64encode(chico.read_bytes()).decode()


def armar():
    guion, estilo = ("\n" + (AQUI / n).read_text() for n in ("pagina.js", "estilo.css"))
    pagina = (AQUI / "index.html").read_text()
    pagina = pagina.replace("'GUION'", f"'{huella(guion)}'").replace("'ESTILO'", f"'{huella(estilo)}'").replace("ICONO", icono())
    return pagina.replace("/*pagina.js*/", guion).replace("/*estilo.css*/", estilo)


if __name__ == "__main__":
    destino = Path(sys.argv[1]) if len(sys.argv) > 1 else AQUI / "armada.html"
    destino.parent.mkdir(parents=True, exist_ok=True)
    destino.write_text(armar())
    print(destino, destino.stat().st_size, "bytes")
