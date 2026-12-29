//! Con la búsqueda privada puesta: quién no deja buscar por Tor, una descarga que va por él y una que no cifra.

use super::*;

fn privada(s: &mut State) {
    s.preferencias.privada = true;
    s.tor = undaload_sources::EstadoTor::Lista;
}

pub(super) fn rechazan(s: &mut State) {
    resultados(s);
    privada(s);
    if let Some(b) = &mut s.busqueda {
        b.privada = true;
        let suyas = [SourceKind::DatosGob];
        b.fuentes.retain(|(k, _)| !suyas.contains(k));
        b.fuentes
            .extend(suyas.map(|k| (k, Respuesta::Fallo(crate::rechaza_tor::RECHAZA.into()))));
    }
}

pub(super) fn descarga(s: &mut State) {
    enlace_caducado(s);
    privada(s);
    s.motivos.clear();
    s.caducadas.clear();
    if let Some(suya) = s.transferencias.iter_mut().find(|t| t.infohash == "d1") {
        suya.estado = EstadoDescarga::Descargando;
    }
    s.van_por_tor.insert("d1".into());
    s.descarga_abierta = Some("d1".into());
}

pub(super) fn sin_cifrar(s: &mut State) {
    descargas(s);
    privada(s);
    s.altas.insert(
        "z".into(),
        crate::state::Alta {
            titulo: "faros-de-galicia.zip".into(),
            fallo: Some((*crate::paginas::NO_CIFRA_POR_TOR).to_owned()),
            pedido: Some(crate::altas::Pedido::Enlace {
                texto: "http://faro.example/faros-de-galicia.zip".into(),
                carpeta: None,
                calidad: None,
                modo: crate::modo::Modo::default(),
            }),
            ..crate::state::Alta::default()
        },
    );
}
