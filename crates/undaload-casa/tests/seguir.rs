//! Dos Mac de la persona se cuentan por dónde va cada cosa, y a nadie más. Por la interfaz de este Mac.

use undaload_encierro as _;

mod comun;

use std::collections::BTreeMap;

use comun::{Casa, emparejar, esperar, mios, un_rato};
use undaload_engines::mios::{Archivo, Ficha, Punto, Sitio};
use undaload_engines::store::{De, Mirada};

const SILO: &str = "serie:silo";

fn punto(obra: &str, segundo: f64) -> Punto {
    Punto {
        numero: 0,
        obra: obra.into(),
        parte: Some("1.03".into()),
        sitio: Sitio::Segundo(segundo),
        archivo: Archivo::default(),
        a_proposito: None,
        sabe: BTreeMap::new(),
    }
}

/// Ve algo hasta ahí en ese Mac.
fn ve(casa: &Casa, obra: &str, segundo: f64) {
    let ultima = casa.base.miradas().unwrap();
    let cuando = ultima.iter().map(|m| m.cuando).max().unwrap_or(0) + 1;
    let mirada = Mirada {
        obra: obra.into(),
        segundo,
        cuando,
        ..Mirada::default()
    };
    casa.base.guardar_miradas(&[mirada]).unwrap();
    let salen = casa
        .base
        .contar_a_los_mios(De::Miradas, vec![punto(obra, segundo)]);
    assert_eq!(salen.unwrap(), 1);
    casa.casa.hay_que_contar();
}

/// Por dónde iba algo en los otros, según ese Mac.
fn en_los_otros(casa: &Casa, obra: &str) -> Vec<f64> {
    let hay = casa.base.contado_por_los_mios().unwrap().llegado;
    hay.iter()
        .filter(|(_, p, _)| p.obra == obra)
        .map(|(_, p, _)| match p.sitio {
            Sitio::Segundo(s) => s,
            Sitio::Leido { .. } => f64::NAN,
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn lo_que_se_ve_en_uno_se_sabe_en_el_otro_y_al_reves() {
    let (salon, estudio) = (Casa::nueva("Salón"), Casa::nueva("Estudio"));
    ve(&salon, SILO, 750.0);
    ve(&estudio, "cine:metropolis", 60.0);
    mios(&salon, &estudio).await;
    esperar(|| en_los_otros(&estudio, SILO) == [750.0]).await;
    esperar(|| en_los_otros(&salon, "cine:metropolis") == [60.0]).await;
    ve(&salon, SILO, 900.0);
    esperar(|| en_los_otros(&estudio, SILO) == [900.0]).await;
    // Lo de cada uno sigue siendo suyo.
    assert_eq!(estudio.base.miradas().unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_uno_de_fiar_que_no_es_suyo_no_le_llega_nada_ni_se_entera() {
    let (ana, luis) = (Casa::nueva("Ana"), Casa::nueva("Luis"));
    ve(&ana, SILO, 750.0);
    emparejar(&ana, &luis).await;
    // Solo lo dice Luis: no basta.
    assert!(luis.casa.es_mio(&ana.casa.huella(), true));
    ve(&luis, "cine:metropolis", 60.0);
    un_rato().await;
    assert!(en_los_otros(&luis, SILO).is_empty());
    assert!(en_los_otros(&ana, "cine:metropolis").is_empty());
    // Y sin haber comparado los números, ni diciéndolo.
    let (eva, leo) = (Casa::nueva("Eva"), Casa::nueva("Leo"));
    eva.fiarse(&leo).await;
    assert!(!eva.casa.es_mio(&leo.casa.huella(), true));
}

#[tokio::test(flavor = "multi_thread")]
async fn al_dejar_de_ser_suyo_se_borra_en_los_dos_lo_que_llego() {
    let (salon, estudio) = (Casa::nueva("Salón"), Casa::nueva("Estudio"));
    ve(&salon, SILO, 750.0);
    ve(&estudio, SILO, 100.0);
    mios(&salon, &estudio).await;
    esperar(|| en_los_otros(&estudio, SILO) == [750.0] && en_los_otros(&salon, SILO) == [100.0])
        .await;
    assert!(salon.casa.es_mio(&estudio.casa.huella(), false));
    assert!(en_los_otros(&salon, SILO).is_empty(), "aquí, al momento");
    // El otro se entera en cuanto se hablan.
    estudio.casa.hay_que_contar();
    esperar(|| en_los_otros(&estudio, SILO).is_empty()).await;
    assert_eq!(estudio.base.miradas().unwrap()[0].segundo.round(), 100.0);
    // Y si vuelve a serlo, vuelve todo.
    assert!(salon.casa.es_mio(&estudio.casa.huella(), true));
    estudio.casa.hay_que_contar();
    esperar(|| en_los_otros(&estudio, SILO) == [750.0] && en_los_otros(&salon, SILO) == [100.0])
        .await;
}

/// Uno está apagado, se sigue viendo en el otro, y al volver lo sabe.
#[tokio::test(flavor = "multi_thread")]
async fn lo_que_pasa_con_el_otro_apagado_llega_cuando_vuelve() {
    let (salon, estudio) = (Casa::nueva("Salón"), Casa::nueva("Estudio"));
    mios(&salon, &estudio).await;
    estudio.casa.apagar();
    for n in 1..=700 {
        let obra = format!("cine:{n}");
        let sale = {
            let mirada = Mirada {
                obra: obra.clone(),
                cuando: n,
                ..Mirada::default()
            };
            salon.base.guardar_miradas(&[mirada]).unwrap();
            salon
                .base
                .contar_a_los_mios(De::Miradas, vec![punto(&obra, 60.0)])
        };
        assert_eq!(sale.unwrap(), 1);
    }
    salon.casa.hay_que_contar();
    un_rato().await;
    estudio.casa.encender_en(vec![undaload_casa::Red::propia()]);
    // Más de un envío: llegan todas, y la última también.
    esperar(|| en_los_otros(&estudio, "cine:700") == [60.0]).await;
    assert_eq!(en_los_otros(&estudio, "cine:1"), [60.0]);
}

/// Lo que se ve por el cable, entero: ni lo privado, ni lo de antes, ni su nombre.
#[tokio::test(flavor = "multi_thread")]
async fn lo_que_no_debe_salir_no_sale_ni_nombrado() {
    let (salon, estudio) = (Casa::nueva("Salón"), Casa::nueva("Estudio"));
    mios(&salon, &estudio).await;
    ve(&salon, SILO, 750.0);
    salon.base.no_sale(De::Miradas, "cine:secreta").unwrap();
    let suya = punto("cine:secreta", 60.0);
    let sale = salon.base.contar_a_los_mios(De::Miradas, vec![suya]);
    assert_eq!(sale.unwrap(), 0);
    salon.base.callar_a_los_mios("cine:secreta").unwrap();
    salon.casa.hay_que_contar();
    esperar(|| en_los_otros(&estudio, SILO) == [750.0]).await;
    let todo = salon.base.para_los_mios(0).unwrap();
    assert!(todo.iter().all(|f: &Ficha| f.obra() == SILO), "{todo:?}");
}
