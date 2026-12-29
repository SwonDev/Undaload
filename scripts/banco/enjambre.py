"""Quienes bajan de un solo origen y se lo pasan entre ellos: libtorrent 2.1, sin DHT ni uTP.

Lee un JSON con `torrent`, `origen` (puerto), `carpeta`, `cuantos` y `subida` (B/s de cada uno). Escribe
`listo`, empieza al leer una línea, y escribe `hecho MS_DEL_PRIMERO MS_DEL_ÚLTIMO` cuando todos lo tienen.
"""

import json
import sys
import time
from pathlib import Path

import libtorrent as lt


def main():
    p = json.load(open(sys.argv[1]))
    todos = []
    for i in range(p["cuantos"]):
        s = lt.session({
            "listen_interfaces": "127.0.0.1:0", "enable_dht": False, "enable_lsd": False, "enable_upnp": False,
            "enable_natpmp": False, "enable_incoming_utp": False, "enable_outgoing_utp": False,
            "allow_multiple_connections_per_ip": True, "unchoke_slots_limit": -1, "upload_rate_limit": p["subida"],
            "alert_mask": 0})
        # A los de la red de casa libtorrent no les aplica el límite: que ninguno cuente como de ella.
        s.set_peer_class_filter(lt.ip_filter())
        carpeta = Path(p["carpeta"]) / str(i)
        carpeta.mkdir(parents=True)
        t = lt.add_torrent_params()
        t.ti = lt.torrent_info(p["torrent"])
        t.trackers = []
        t.save_path = str(carpeta)
        t.flags &= ~lt.torrent_flags.auto_managed
        t.flags &= ~lt.torrent_flags.paused
        todos.append((s, s.add_torrent(t)))
    puertos = [s.listen_port() for s, _ in todos]
    print("listo", flush=True)
    sys.stdin.readline()
    inicio = time.monotonic()
    for i, (_, h) in enumerate(todos):
        h.connect_peer(("127.0.0.1", p["origen"]))
        for q in puertos[:i]:
            h.connect_peer(("127.0.0.1", q))
    fin = {}
    while len(fin) < len(todos):
        for i, (_, h) in enumerate(todos):
            if i not in fin and h.status().is_seeding:
                fin[i] = time.monotonic() - inicio
        time.sleep(0.02)
    print("hecho", int(min(fin.values()) * 1000), int(max(fin.values()) * 1000), flush=True)
    sys.stdin.read()


main()
