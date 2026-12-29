"""Quienes comparten en el banco: libtorrent 2.1 sin DHT, sin uTP y sin buscar a nadie por su cuenta.

Lee un JSON con `pares`: [{puerto, torrents, carpeta, parte?, semilla?, llamar?}]. `parte` es la fracción
de las piezas que tiene. Con `llamar`, es quien comparte el que se conecta, una y otra vez, a ese puerto. Escribe `listo`, empieza a llamar cuando
lee una línea y termina cuando se cierra su entrada.
"""

import json
import random
import sys
import threading
import time

import libtorrent as lt


# Sin decir nada, el de fábrica de libtorrent: admite de las dos maneras y, si le dejan elegir, en claro.
CIFRADO = {
    None: {},
    "en claro": {"in_enc_policy": 2, "out_enc_policy": 2},
    "cifrado": {"in_enc_policy": 0, "out_enc_policy": 0, "allowed_enc_level": 2},
}


def sesion(puerto, llama, cifrado):
    return lt.session({
        **CIFRADO[cifrado],
        # Quien llama no escucha: diría su puerto en el saludo y le contestarían por fuera del puente.
        "listen_interfaces": "" if llama else f"127.0.0.1:{puerto}",
        "enable_dht": False,
        "enable_lsd": False,
        "enable_upnp": False,
        "enable_natpmp": False,
        "enable_incoming_utp": False,
        "enable_outgoing_utp": False,
        "enable_outgoing_tcp": llama,
        # De volver a llamar se encarga `llamar`.
        "min_reconnect_time": 3600,
        "allow_multiple_connections_per_ip": True,
        "connections_limit": 2000,
        # Que el freno sea la red del banco y no la educación de quien comparte.
        "unchoke_slots_limit": -1,
        "max_allowed_in_request_queue": 5000,
        "send_buffer_watermark": 8 << 20,
        "send_buffer_watermark_factor": 200,
        "send_buffer_low_watermark": 1 << 20,
        "aio_threads": 8,
        "alert_mask": 0,
    })


def llamar(todos):
    """Llama a quien baja y vuelve a hacerlo si se corta."""
    llamados = [False] * len(todos)
    while True:
        for i, (s, p, h, par) in enumerate(todos):
            if h.status().num_peers:
                continue
            if llamados[i]:
                # En el saludo aprende el puerto de verdad y llamaría por fuera del puente: se olvida.
                s.remove_torrent(h)
                h = s.add_torrent(p)
                todos[i] = (s, p, h, par)
            h.connect_peer(("127.0.0.1", par["llamar"]))
            llamados[i] = True
        time.sleep(0.2)


def main():
    pedido = json.load(open(sys.argv[1]))
    sesiones, todos = [], []
    for par in pedido["pares"]:
        s = sesion(par["puerto"], bool(par.get("llamar")), pedido.get("cifrado"))
        sesiones.append(s)
        for ruta in par["torrents"]:
            p = lt.add_torrent_params()
            p.ti = lt.torrent_info(ruta)
            p.trackers = []
            p.save_path = par["carpeta"]
            p.flags = lt.torrent_flags.default_dont_download if par.get("parte") else lt.torrent_flags.seed_mode
            p.flags &= ~lt.torrent_flags.auto_managed
            p.flags &= ~lt.torrent_flags.paused
            if par.get("parte"):
                azar = random.Random(par.get("semilla", 1))
                p.have_pieces = [azar.random() < par["parte"] for _ in range(p.ti.num_pieces())]
            h = s.add_torrent(p)
            todos.append((s, p, h, par))
    while any(h.status().state in (lt.torrent_status.checking_files, lt.torrent_status.checking_resume_data) for _, _, h, _ in todos):
        time.sleep(0.02)
    for _, _, h, _ in todos:
        st = h.status()
        assert not st.errc.value(), st.errc.message()
        assert st.num_pieces > 0, "no tiene nada"
    print("listo", flush=True)
    if sys.stdin.readline() and any(par.get("llamar") for *_, par in todos):
        threading.Thread(target=llamar, args=(todos,), daemon=True).start()
    sys.stdin.read()


main()
