//! Añadir fuentes solo hablando, con Internet de verdad: se dicen, se añaden las que van, se busca en ellas y se baja algo.
//! `UNDALOAD_FUENTES=lista.tsv cargo test -p undaload-ui agente::pruebas::fuentes -- --ignored --nocapture`

use undaload_engines::directa::Sondeo;
use undaload_sources::hit::SearchHit;
use undaload_sources::propio::{Buscador, EnSuPagina};

use super::*;
use crate::webs;

/// De más no se baja: con saber que es un archivo basta.
const CABE: u64 = 40 * 1024 * 1024;
const PLAZO: Duration = Duration::from_secs(180);

/// El sitio de una dirección, sin lo de delante: «ejemplo.org».
fn sitio(url: &str) -> String {
    let sin = url.split_once("://").map_or(url, |(_, r)| r);
    let sin = sin.split(['/', ':']).next().unwrap_or_default();
    sin.trim_start_matches("www.").to_lowercase()
}

fn es_la_de(web: &Buscador, direccion: &str) -> bool {
    let dichas = [
        web.dicha.as_deref(),
        web.servidor.as_deref(),
        Some(&*web.plantilla),
    ];
    dichas
        .into_iter()
        .flatten()
        .any(|d| sitio(d) == sitio(direccion))
}

/// Baja el primero que se pueda de esos y dice qué ha llegado.
fn bajar(b: &Banco, hits: &[SearchHit]) -> Result<String, String> {
    let (infra, motores) = (b.s.entorno.infra.clone(), b.s.entorno.motores());
    let rt = &b.s.entorno.runtime;
    let mut motivo = "sin resultados".to_owned();
    for h in hits.iter().take(5) {
        let url = if let Some(u) = &h.descarga_directa {
            u.clone()
        } else if h.magnet.is_some() || h.torrent_url.is_some() {
            return Ok("torrent, sin bajar".to_owned());
        } else {
            let pagina = h.source_url.clone().unwrap_or_default();
            match rt.block_on(webs::en_su_pagina(&pagina, &h.title, &infra)) {
                Ok(EnSuPagina::Archivo(u)) => u,
                Ok(_) => return Ok("torrent, sin bajar".to_owned()),
                Err(no) => {
                    motivo = no;
                    continue;
                }
            }
        };
        let pesa = match rt.block_on(motores.mirar_archivo(&url)) {
            Ok(Sondeo::Archivo(a)) => a.tamano,
            Ok(otra) => {
                motivo = format!("no es un archivo: {otra:?}");
                continue;
            }
            Err(e) => {
                motivo = e.to_string();
                continue;
            }
        };
        if pesa.is_some_and(|p| p > CABE) {
            return Ok(format!(
                "es un archivo de {} MB, sin bajar",
                pesa.unwrap_or_default() >> 20
            ));
        }
        let carpeta = b.base.join(format!("bajado-{}", sitio(&url)));
        let _ = std::fs::create_dir_all(&carpeta);
        let alta = rt.block_on(async {
            motores.agregar_directa_de(&url, Some(carpeta.clone()), None, None, None)
        });
        if let Err(e) = alta {
            motivo = e.to_string();
            continue;
        }
        let limite = Instant::now() + Duration::from_secs(60);
        while Instant::now() < limite {
            let hay = std::fs::read_dir(&carpeta).into_iter().flatten().flatten();
            let listo = hay
                .filter(|e| !e.file_name().to_string_lossy().ends_with(".parcial"))
                .find_map(|e| Some((e.file_name(), e.metadata().ok()?.len())));
            if let Some((nombre, largo)) = listo.filter(|(_, l)| *l > 0) {
                return Ok(format!(
                    "bajado «{}», {largo} bytes",
                    nombre.to_string_lossy()
                ));
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        "no ha acabado en un minuto".clone_into(&mut motivo);
    }
    Err(motivo)
}

#[test]
#[ignore = "usa la red y baja archivos pequeños"]
fn en_vivo_se_anaden_hablando_y_se_baja_de_ellas() {
    let lista = std::env::var("UNDALOAD_FUENTES").expect("falta UNDALOAD_FUENTES");
    let lista = std::fs::read_to_string(lista).expect("se lee");
    let lista: Vec<(&str, &str)> = lista.lines().filter_map(|l| l.split_once('\t')).collect();
    let (mut anadidas, mut dan, mut bajan) = (0, 0, 0);
    for diez in lista.chunks(10) {
        let donde: Vec<&str> = diez.iter().map(|(d, _)| *d).collect();
        let pide = serde_json::json!({"que": "anadir", "donde": donde}).to_string();
        let pasos: &'static [_] =
            Box::leak(Box::new([("fuentes", &*Box::leak(pide.into_boxed_str()))]));
        let mut b = Banco::nuevo("fuentes-vivo", "", obediente(pasos));
        if let Some(blood) = std::env::var_os("UNDALOAD_BLOOD") {
            let camino = undaload_engines::camino::Camino::abrir(b.s.entorno.salida.clone(), None);
            let camino = b.s.entorno.runtime.block_on(camino).expect("camino");
            let por = Arc::new(crate::agente::ojos::por(&camino));
            // Dura lo que la prueba.
            std::mem::forget(camino);
            con_blood(&mut b.s, blood.into(), por);
        }
        b.pedir(&format!("añade estas fuentes: {}", donde.join(" ")));
        let limite = Instant::now() + PLAZO;
        while Instant::now() < limite && b.s.agente.trabajos.last().is_none_or(Trabajo::en_marcha) {
            assert!(!espera_permiso(&b.s), "las ha escrito ella: no se pregunta");
            b.vuelta();
        }
        let suyas = b.s.mensajes.iter().rev().find_map(|m| m.fuentes.clone());
        for (n, (direccion, palabra)) in diez.iter().enumerate() {
            let web =
                b.s.preferencias
                    .webs
                    .iter()
                    .find(|w| es_la_de(w, direccion))
                    .cloned();
            let Some(web) = web else {
                let paso = suyas
                    .as_ref()
                    .and_then(|s| s.fuentes.get(n))
                    .map(|f| format!("{:?}", f.paso));
                let paso: String = paso.unwrap_or_default().chars().take(220).collect();
                println!("NO\t{direccion}\t{paso}");
                continue;
            };
            anadidas += 1;
            let texto = undaload_sources::rank::consulta_para_fuentes(palabra, None);
            webs::preparar_ojos(&b.s);
            let infra = b.s.entorno.infra.clone();
            let rt = &b.s.entorno.runtime;
            let fin = rt.block_on(webs::consultar(
                vec![web.clone()],
                texto,
                None,
                infra,
                |_, _| {},
                None,
            ));
            let hits: Vec<SearchHit> = match fin {
                Ok(lote) => lote.resultados.into_iter().map(|r| r.hit).collect(),
                Err(no) => {
                    println!("AÑADIDA\t{direccion}\t{}\tno contesta: {no}", web.nombre);
                    continue;
                }
            };
            dan += usize::from(!hits.is_empty());
            let baja = bajar(&b, &hits);
            bajan += usize::from(baja.is_ok());
            println!(
                "{}\t{direccion}\t{}\t{}\t{} resultados\t{}",
                if baja.is_ok() { "BAJA" } else { "AÑADIDA" },
                web.nombre,
                web.plantilla,
                hits.len(),
                baja.unwrap_or_else(|no| format!("no se baja: {no}"))
            );
        }
        // Lo que contestan las webs no le llega al modelo. La que se llama como su dirección la ha dicho ella.
        let oido = b.oido();
        for h in
            b.s.preferencias
                .webs
                .iter()
                .filter(|w| w.nombre.chars().count() > 12 && !w.nombre.contains('.'))
        {
            assert!(!oido.contains(&*h.nombre), "le ha llegado «{}»", h.nombre);
        }
    }
    println!(
        "{} dichas · {anadidas} añadidas · {dan} dan resultados · {bajan} se bajan",
        lista.len()
    );
}
