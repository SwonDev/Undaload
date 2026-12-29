use std::path::Path;

use undaload_casa::vecindad::Clase as ClaseDeAparato;
use undaload_engines::EngineKind;

use super::*;
use crate::continuar::Visto;
use crate::escenas::transferencia_de;
use crate::runtime::Entorno;

const SILO: &str = "serie:silo";
const DEL_SALON: &str = "salon";

/// Un Mac con esos archivos de la persona en su Biblioteca y otro, el del salón, que también es suyo.
fn con(archivos: &[&str]) -> State {
    let mut s = State {
        entorno: Entorno::aislado(),
        ..State::default()
    };
    s.casa.recuerdo.conocidos = vec![Conocido {
        huella: DEL_SALON.into(),
        nombre: "Mac del salón".into(),
        clase: ClaseDeAparato::Ordenador,
        undaload: true,
        comprobado: true,
        donde: None,
        mio: true,
    }];
    let de_la_lista: Vec<(usize, &str)> = archivos.iter().copied().enumerate().collect();
    let silo = transferencia_de("aa", EngineKind::Rqbit, "Silo", 100.0);
    s.transferencias = vec![silo];
    crate::continuar::poner_de_muestra(&mut s, Vec::new(), &[("aa", &de_la_lista)]);
    s
}

fn ve(s: &mut State, ruta: &str, indice: usize, segundo: f64) {
    let visto = Visto {
        segundo,
        duracion: Some(3_000.0),
        de_audio: false,
        acabado: false,
    };
    let mirada = continuar::apuntar(s, "aa", indice, Path::new(ruta), visto);
    drop(envio(s, mirada.as_slice(), false, true));
}

fn del_salon(numero: u64, parte: &str, segundo: f64) -> Punto {
    Punto {
        numero,
        obra: SILO.into(),
        parte: Some(parte.into()),
        sitio: Sitio::Segundo(segundo),
        archivo: Archivo {
            duracion: Some(3_000.0),
            ..Archivo::default()
        },
        a_proposito: None,
        sabe: BTreeMap::new(),
    }
}

fn cuenta(s: &mut State, punto: Punto) {
    let contado = Contado {
        llegado: vec![(DEL_SALON.into(), punto, 5_000_000_000)],
        ..Contado::default()
    };
    recibir(s, contado);
}

fn va_por(s: &State) -> Option<f64> {
    s.continuar.miradas.get(SILO).map(|m| m.segundo)
}

const TRES: &str = "Silo S01E03 1080p.mkv";
const CUATRO: &str = "Silo S01E04 1080p.mkv";

#[test]
fn lo_que_se_dejo_en_el_otro_se_sigue_aqui_y_no_pisa_lo_de_aqui() {
    let mut s = con(&[TRES]);
    ve(&mut s, TRES, 0, 750.0);
    // Ninguno sabía del otro: vale el que va más adelante, y se puede volver.
    cuenta(&mut s, del_salon(1, "0.1.3-1.3", 1_900.0));
    assert_eq!(va_por(&s), Some(1_900.0));
    let otro = de_otro(&s, "aa", Path::new(TRES)).expect("por donde iba allí");
    assert_eq!(
        (otro.nombre.as_str(), otro.segundo),
        ("Mac del salón", 1_900.0)
    );
    assert_eq!(otro.aqui, Some(750.0));
    // Sigue siendo lo de aquí lo que hay debajo.
    devolver(&mut s);
    assert_eq!(va_por(&s), Some(750.0));
    poner(&mut s);
    // Se ve aquí, aunque sea hacia atrás: ya se conocía lo del otro, y manda lo de aquí.
    ve(&mut s, TRES, 0, 300.0);
    poner(&mut s);
    assert_eq!(va_por(&s), Some(300.0));
    assert!(de_otro(&s, "aa", Path::new(TRES)).is_none());
    // Hasta que allí se avanza sabiéndolo o sin saberlo.
    cuenta(&mut s, del_salon(2, "0.1.3-1.3", 2_000.0));
    assert_eq!(va_por(&s), Some(2_000.0));
}

#[test]
fn sin_nada_visto_aqui_tambien_sale_y_solo_si_el_archivo_esta() {
    let mut s = con(&[TRES]);
    cuenta(&mut s, del_salon(1, "0.1.4-1.4", 600.0));
    assert_eq!(va_por(&s), None, "ese episodio no está aquí");
    let mut s = con(&[TRES, CUATRO]);
    cuenta(&mut s, del_salon(1, "0.1.4-1.4", 600.0));
    let m = &s.continuar.miradas[SILO];
    assert_eq!((m.ruta.as_str(), m.indice), (CUATRO, 1));
    assert_eq!(
        de_otro(&s, "aa", Path::new(CUATRO)).and_then(|o| o.aqui),
        None
    );
    assert!(de_otro(&s, "aa", Path::new(TRES)).is_none(), "es otro");
}

#[test]
fn de_otro_montaje_no_se_lleva_el_segundo_y_si_que_se_acabo() {
    let mut s = con(&[TRES]);
    ve(&mut s, TRES, 0, 750.0);
    let largo = |segundo, a_proposito| Punto {
        archivo: Archivo {
            duracion: Some(3_600.0),
            ..Archivo::default()
        },
        a_proposito,
        ..del_salon(1, "0.1.3-1.3", segundo)
    };
    cuenta(&mut s, largo(1_900.0, None));
    assert_eq!(va_por(&s), Some(750.0));
    cuenta(&mut s, largo(3_600.0, Some(AProposito::Acabado)));
    assert!(continuar::acabada(&s.continuar.miradas[SILO]));
    assert!(
        de_otro(&s, "aa", Path::new(TRES)).is_none(),
        "se abre como siempre"
    );
    let otro = DeOtro {
        nombre: String::new(),
        segundo: 1.0,
        duracion: Some(3_000.0),
        aqui: None,
        comprobado: false,
    };
    assert!(otro.cuadra_con(3_025.0) && !otro.cuadra_con(3_040.0));
}

#[test]
fn lo_que_se_marca_como_no_visto_no_vuelve_y_al_dejar_de_ser_suyo_se_va_lo_suyo() {
    let mut s = con(&[TRES]);
    ve(&mut s, TRES, 0, 750.0);
    cuenta(&mut s, del_salon(1, "0.1.3-1.3", 1_900.0));
    drop(al_olvidar(&mut s, SILO));
    s.continuar.miradas.remove(SILO);
    poner(&mut s);
    assert_eq!(va_por(&s), None);

    let mut s = con(&[TRES]);
    ve(&mut s, TRES, 0, 750.0);
    cuenta(&mut s, del_salon(1, "0.1.3-1.3", 1_900.0));
    s.casa.recuerdo.conocidos[0].mio = false;
    recibir(&mut s, Contado::default());
    assert_eq!(va_por(&s), Some(750.0));
}

#[test]
fn no_se_cuenta_lo_de_adultos_ni_lo_que_en_otro_mac_no_se_reconoceria() {
    let mut s = con(&[TRES]);
    let mirada = |obra: &str, ruta: &str, adulta| Mirada {
        obra: obra.into(),
        ruta: ruta.into(),
        segundo: 600.0,
        duracion: Some(3_000.0),
        adulta,
        ..Mirada::default()
    };
    let buena = mirada(SILO, TRES, false);
    let sale = |s: &mut State, m: Mirada| envio(s, &[m], false, true).puntos;
    let puntos = sale(&mut s, buena.clone());
    assert_eq!(puntos[0].parte.as_deref(), Some("0.1.3-1.3"));
    let escrito = serde_json::to_string(&puntos).expect("escribe");
    assert!(
        !escrito.contains("mkv") && !escrito.contains("aa"),
        "{escrito}"
    );
    for mala in [
        mirada(SILO, TRES, true),
        mirada("cine:parodia xxx:2020", "Parodia XXX (2020).mkv", false),
        mirada("descarga:aa", "Vacaciones.mkv", false),
        mirada("linea:https://ejemplo.org/v", "", false),
    ] {
        assert!(sale(&mut s, mala.clone()).is_empty(), "{mala:?}");
    }
    // Sin ningún otro que sea suyo, nada.
    s.casa.recuerdo.conocidos[0].mio = false;
    assert!(sale(&mut s, buena).is_empty());
}
