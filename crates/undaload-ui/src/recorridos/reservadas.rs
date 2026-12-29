//! Lo privado y lo de adultos, entre por donde entre: queda marcado en cuanto el motor lo acepta, no se nombra en el
//! widget ni en los atajos, y sigue marcado al reabrir con la búsqueda privada ya apagada.

use serde_json::json;
use tokio::sync::oneshot;
use undaload_casa::pagina::Pide;

use super::internet::Servidor;
use super::seguir::{EL_CANAL, rss, torrent};
use super::{Persona, casa, con_ajustes, datos, en_el_llavero, escribir, internet, mac, recorrido};
use crate::altas::resultado_de;
use crate::canales::Canal;
use crate::casa::Suceso;
use crate::casa::movil::Pregunta;
use crate::continuar;
use crate::explorar::bajar::{self, Fase};
use crate::fuera::{self, Orden, Respuesta, canal::Pedido};
use crate::runtime::{self, Evento, aplicar};
use crate::state::{Resultado, State};

/// Lo que llevan todos los nombres: donde salga, se ha escapado.
const SECRETO: &str = "Secreto";

/// Un resultado con su `.torrent`, como el que se pulsa en la lista.
pub(super) fn resultado(nombre: &str, categoria: &str) -> Resultado {
    let url = format!("https://sitio.prueba/{nombre}.torrent");
    internet::poner(&url, torrent(nombre, 50 << 20));
    let pedido = json!({ "Resultado": {
        "titulo": nombre, "fuente": undaload_sources::SourceKind::OTRA_DE_MUESTRA.id(), "categoria": categoria, "infohash": null, "magnet": null,
        "torrent": url, "directa": null, "pagina": null, "privado": false, "carpeta": null,
    }});
    let pedido = serde_json::from_value(pedido).expect("pedido");
    resultado_de(pedido).expect("resultado").0
}

/// Lo manda la extensión del navegador, con el sí ya dado. Mientras no se suelte lo que devuelve, espera respuesta.
#[must_use]
fn por_la_extension(s: &mut State, enlaces: Vec<String>) -> oneshot::Receiver<Respuesta> {
    let (vuelta, espera) = oneshot::channel();
    let orden = Orden::Anadir {
        enlaces,
        confirmado: true,
    };
    fuera::recibir(s, Pedido { orden, vuelta });
    espera
}

/// Lo pega alguien en la página del móvil. Desde ahí no se admite una web que no cifra.
fn por_el_movil(s: &mut State, carpeta: &str) {
    let url = format!("https://sitio.prueba/{carpeta}MovilSecreto.torrent");
    internet::poner(&url, torrent("MovilSecreto", 50 << 20));
    let (contesta, _) = oneshot::channel();
    let pide = Pide::Enlace { texto: url };
    let pregunta = Pregunta::Hacer(pide, contesta);
    aplicar(s, Evento::DeCasa(Suceso::DelMovil(pregunta)));
}

pub(super) fn id_de(s: &State, nombre: &str) -> Option<String> {
    let filas = s.filas();
    let suya = filas.iter().find(|f| f.nombre.contains(nombre));
    suya.map(|f| f.id.clone())
}

/// Lo que se le da a macOS para que lo enseñe en un aviso.
fn no_se_ha_avisado_con_su_nombre() {
    let avisos = mac::avisos();
    let suyo = avisos
        .iter()
        .find(|a| a.titulo.contains(SECRETO) || a.cuerpo.contains(SECRETO));
    assert!(suyo.is_none(), "lo dice un aviso: {suyo:?}");
}

/// Lo que lee el widget.
fn fuera_se_lee() -> String {
    std::fs::read_to_string(datos().join("fuera/estado.json")).unwrap_or_default()
}

/// Cuando han entrado todas: ninguna se puede nombrar fuera, y mientras entraban tampoco se ha nombrado.
fn entran_sin_nombrarse(p: &mut Persona, todas: &[&str]) {
    p.hasta("entran todas", |s| {
        let escrito = fuera_se_lee();
        assert!(!escrito.contains(SECRETO), "se ha escapado: {escrito}");
        s.altas.values().all(|a| a.fallo.is_some()) && todas.iter().all(|n| id_de(s, n).is_some())
    });
    let s = p.s();
    for f in s.filas() {
        assert!(!fuera::se_puede_decir(s, &f), "se nombraría «{}»", f.nombre);
    }
    no_se_ha_avisado_con_su_nombre();
}

/// Tras reabrir, el widget cuenta que hay algo abierto y no dice qué.
fn siguen_sin_nombrarse(todas: &[&str]) {
    let _ = std::fs::remove_file(datos().join("fuera/estado.json"));
    let mut p = Persona::abre();
    entran_sin_nombrarse(&mut p, todas);
    p.hasta("se cuenta fuera", |_| {
        fuera_se_lee().contains("\"abierta\":true")
    });
    p.hasta("lo terminado sale en la Biblioteca", |s| {
        let mut fichas = s.biblioteca.fichas.iter();
        fichas.any(|f| f.llano.contains("secreto"))
    });
    assert!(!fuera_se_lee().contains(SECRETO));
    no_se_ha_avisado_con_su_nombre();
}

/// Sigue un canal que se baja solo, y al volver a abrir trae algo nuevo.
fn abre_con_un_canal_que_trae(nuevo: &str) -> Persona {
    con_ajustes(|p| {
        p.canales = vec![Canal {
            id: "c1".into(),
            nombre: "Mi canal".into(),
            bajar: true,
            ..Canal::default()
        }];
    });
    en_el_llavero("c1", EL_CANAL);
    internet::poner(EL_CANAL, rss(&["Vieja"]));
    let mut p = Persona::abre();
    p.hasta("se lee el canal", |s| s.motivos_seguido.contains_key("c1"));
    p.cierra();
    internet::poner(EL_CANAL, rss(&["Vieja", nuevo]));
    Persona::abre()
}

recorrido!(
    /// Con la búsqueda privada puesta: el botón, un enlace pegado, un `.torrent` soltado, la carpeta vigilada, la
    /// extensión, el móvil, un canal que se sigue y un modelo, que entra sin pasar por un alta.
    lo_pedido_en_privado_no_se_nombra_fuera,
    || {
        internet::con_tor();
        let datos_de = b"uno cualquiera";
        let nombres = ["Enlace", "Extension", "Otra", "Modelo"];
        let nombres = nombres.map(|n| format!("{n}Secreto.bin"));
        let servidos: Vec<(&str, &[u8])> = nombres
            .iter()
            .map(|n| (n.as_str(), &datos_de[..]))
            .collect();
        let servidor = Servidor::nuevo(&servidos);
        let [enlace, extension, otra, modelo] = nombres.each_ref().map(|n| servidor.url(n));
        let vigilada = casa().join("Vigilada");
        std::fs::create_dir_all(&vigilada).expect("carpeta");
        let modelo = json!({
            "titulo": "ModeloSecreto", "sitio": "hugging-face", "id": "m/m", "revision": null, "opcion": "Q4",
            "partes": [{ "url": modelo, "tamano": datos_de.len(), "sha256": null, "git": null,
                "lugar": casa().join("modelos/ModeloSecreto.gguf"), "grande": true }],
            "programa": "carpeta", "raiz": casa().join("modelos"), "espera": casa().join("espera"),
        });
        let modelo = serde_json::from_value(modelo).expect("modelo");
        con_ajustes(|p| {
            p.privada = true;
            p.vigilar = true;
            p.vigilada = vigilada.clone();
        });
        let mut p = abre_con_un_canal_que_trae("CanalSecreto");
        let suelto = casa().join("Desktop/ArchivoSecreto.torrent");
        escribir(&suelto, &torrent("ArchivoSecreto", 50 << 20));
        p.suelta_en("abrir-anadir", &[&suelto]);
        p.baja(&enlace);
        escribir(
            &vigilada.join("nuevo.torrent"),
            &torrent("VigiladoSecreto", 50 << 20),
        );
        let boton = resultado("BotonSecreto", "movies");
        p.rt.update(move |s, _| {
            runtime::descargar(s, &boton);
            // Espera en su cuadro, que dice por dónde va, y se sigue desde él.
            por_el_movil(s, "");
            runtime::anadir(s);
            // Como al volver a pedir uno que falló: es el mismo camino que la primera vez.
            let mut suya = bajar::Bajada::nueva(modelo);
            suya.fase = Fase::Fallo(String::new());
            s.explorar.bajadas.insert("m".into(), suya);
            bajar::otra_vez(s, "m");
        });
        let mut esperan = Vec::new();
        p.rt.update(|s, _| esperan.push(por_la_extension(s, vec![extension, otra])));
        assert!(
            p.s().dialogo.is_none(),
            "lo de una web va por Tor: no hay nada que decidir"
        );
        // Un torrent no puede ir por Tor, y el cuadro lo dice antes de que salga.
        let torrente = "https://sitio.prueba/TorrenteSecreto.torrent";
        internet::poner(torrente, torrent("TorrenteSecreto", 50 << 20));
        p.rt.update(|s, _| esperan.push(por_la_extension(s, vec![torrente.to_owned()])));
        p.hasta("espera en su cuadro", |s| {
            matches!(s.dialogo, Some(crate::state::Dialogo::Anadir { .. }))
        });
        p.rt.update(|s, _| runtime::anadir(s));
        let todas = [
            "BotonSecreto",
            "EnlaceSecreto",
            "ArchivoSecreto",
            "VigiladoSecreto",
            "ExtensionSecreto",
            "OtraSecreto",
            "TorrenteSecreto",
            "MovilSecreto",
            "CanalSecreto",
            "ModeloSecreto",
        ];
        entran_sin_nombrarse(&mut p, &todas);
        drop(esperan);
        p.cierra();

        // El modelo ya colocado sale de la lista: era de paso.
        con_ajustes(|p| p.privada = false);
        siguen_sin_nombrarse(&todas[..9]);
    }
);

recorrido!(
    /// Se pide en privado y, antes de que el motor conteste, se apaga la búsqueda privada.
    lo_pedido_en_privado_lo_sigue_siendo_aunque_se_apague,
    || {
        internet::con_tor();
        con_ajustes(|p| p.privada = true);
        let mut p = Persona::abre();
        let boton = resultado("BotonSecreto", "movies");
        p.rt.update(move |s, _| {
            runtime::descargar(s, &boton);
            runtime::preferir(s, |p| p.privada = false);
        });
        entran_sin_nombrarse(&mut p, &["BotonSecreto"]);
        p.cierra();
        let mut p = Persona::abre();
        entran_sin_nombrarse(&mut p, &["BotonSecreto"]);
    }
);

recorrido!(
    /// Sin búsqueda privada, algo de adultos con un nombre que no lo dice: lo sabe su clase o la dirección de la que
    /// sale, y se pierde si no pasa a la descarga.
    lo_de_adultos_no_se_nombra_fuera_aunque_su_nombre_no_lo_diga,
    || {
        let nombres = ["Enlace", "Extension", "Otra"];
        let nombres = nombres.map(|n| format!("videos/porno/{n}Secreto.bin"));
        let servidos: Vec<(&str, &[u8])> =
            nombres.iter().map(|n| (n.as_str(), &b"uno"[..])).collect();
        let servidor = Servidor::nuevo(&servidos);
        let [enlace, extension, otra] = nombres.each_ref().map(|n| servidor.url(n));
        let mut p = abre_con_un_canal_que_trae("videos/porno/CanalSecreto");
        let suelto = casa().join("Desktop/videos porno/ArchivoSecreto.torrent");
        escribir(&suelto, &torrent("ArchivoSecreto", 50 << 20));
        p.suelta_en("abrir-anadir", &[&suelto]);
        p.baja(&enlace);
        let boton = resultado("BotonSecreto", "adult");
        p.rt.update(move |s, _| {
            runtime::descargar(s, &boton);
            por_el_movil(s, "videos/porno/");
        });
        let mut espera = None;
        p.rt.update(|s, _| espera = Some(por_la_extension(s, vec![extension, otra])));
        let todas = [
            "BotonSecreto",
            "EnlaceSecreto",
            "ArchivoSecreto",
            "ExtensionSecreto",
            "OtraSecreto",
            "MovilSecreto",
            "CanalSecreto",
        ];
        entran_sin_nombrarse(&mut p, &todas);
        for nombre in todas {
            let id = id_de(p.s(), nombre).expect("ha entrado");
            assert!(continuar::se_pidio_de_adultos(p.s(), &id), "{nombre}");
        }
        // Lo pedido desde un resultado tiene su recibo, como cualquier otra cosa.
        let boton = id_de(p.s(), "BotonSecreto").expect("ha entrado");
        let recibo = p.s().entorno.motores().store().recibo(&boton);
        assert!(recibo.expect("se lee").is_some());
        drop(espera);
        p.cierra();
        siguen_sin_nombrarse(&todas);
    }
);
