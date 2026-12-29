//! Lo que nota de lo que hace la persona, y cuándo se calla.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use rune::TextEdit;
use undaload_engines::store::Elemento;
use undaload_engines::tinta::{Aparato, Marca};
use undaload_idioma::Idioma;

use super::*;
use crate::apariencia::Letra;
use crate::biblioteca::{Ficha, Lectura};
use crate::modelo::Modelo;
use crate::modelo::tests::{ConGestor, Gestor};
use crate::runtime::{self, Entorno};

/// Lo que dice por entretenerse o mientras trabaja no es de nada que haya visto.
fn por_estar(dicho: &str) -> bool {
    let de_ratos = || {
        Rato::TODOS
            .into_iter()
            .flat_map(Rato::pasos)
            .any(|p| p.dice == dicho)
    };
    // Lo que tenía a medias al cambiar de idioma lo acaba en el de antes.
    dichos::FAENA.contains(&dicho) || de_ratos() || undaload_idioma::con(Idioma::Espanol, de_ratos)
}

/// La app con ella delante, y lo que va diciendo.
struct Delante {
    s: State,
    t: f64,
    calma: bool,
    dicho: Vec<(f64, String)>,
    caras: Vec<Emocion>,
}

impl Delante {
    fn nueva() -> Self {
        Self::con(State::default())
    }

    /// Ya ha saludado y ha descansado.
    fn con(s: State) -> Self {
        let mut d = Self {
            s: State {
                pantalla: Pantalla::Asistente,
                ..s
            },
            t: 1.0,
            calma: false,
            dicho: vec![],
            caras: vec![],
        };
        d.s.undine.otra_vista(true);
        d.verse(true);
        d.pasar(3.0);
        assert_eq!(d.dicho.len(), 1, "saluda, y nada más: {:?}", d.dicho);
        d.pasar(f64::from(sucesos::DESCANSA) + 6.0);
        assert_eq!(d.dicho.len(), 1, "{:?}", d.dicho);
        d.olvidar();
        d
    }

    fn olvidar(&mut self) {
        self.dicho.clear();
        self.caras.clear();
    }

    /// Está en la pantalla, o se ha ido a otra.
    fn verse(&mut self, si: bool) {
        self.s.undine.sitio.set(si.then_some([400.0, 300.0]));
        self.s.undine.oscuro.set(Some(false));
    }

    fn pasar(&mut self, segundos: f64) -> &mut Self {
        let fin = self.t + segundos;
        while self.t < fin {
            self.t += 1.0 / 30.0;
            let quieto = self.calma || self.s.tranquilo;
            let _ = vuelta(&mut self.s, self.t, true, quieto);
            let u = &self.s.undine;
            if let Some(d) = &u.dicho
                && !por_estar(&d.texto)
                && self.dicho.last().is_none_or(|(_, antes)| *antes != d.texto)
            {
                self.dicho.push((self.t, d.texto.clone()));
            }
            if let Some(h) = u.humor
                && self.caras.last() != Some(&h.emocion)
            {
                self.caras.push(h.emocion);
            }
        }
        self
    }

    /// Lo que dice en los próximos segundos.
    fn dice(&mut self, segundos: f64) -> Vec<String> {
        self.olvidar();
        self.pasar(segundos);
        self.dicho.iter().map(|(_, t)| t.clone()).collect()
    }

    fn escribe(&mut self, texto: &str) {
        self.s.borrador = TextEdit::new(texto);
    }
}

/// Una sola frase, y es de las de ese suceso. Lleva su cara.
#[track_caller]
fn cuenta(d: &mut Delante, suceso: &Suceso) {
    let r = suceso.reaccion();
    let suyas: Vec<String> = r.frases.iter().map(|f| r.decir(f)).collect();
    let dichas = d.dice(9.0);
    assert_eq!(dichas.len(), 1, "{suceso:?}: {dichas:?}");
    assert!(suyas.contains(&dichas[0]), "{suceso:?}: {dichas:?}");
    assert!(
        d.caras.iter().any(|c| r.caras.contains(c)),
        "{suceso:?}: {:?}",
        d.caras
    );
    d.pasar(f64::from(sucesos::DESCANSA));
}

#[test]
fn nota_que_cambia_el_tema_la_letra_el_idioma_y_la_red() {
    let mut d = Delante::nueva();
    d.s.undine.oscuro.set(Some(true));
    cuenta(&mut d, &Suceso::Luz(true));
    d.s.undine.oscuro.set(Some(false));
    cuenta(&mut d, &Suceso::Luz(false));
    d.s.apariencia.letra = Letra::MuyGrande;
    cuenta(&mut d, &Suceso::Letra(true));
    d.s.apariencia.letra = Letra::Menor;
    cuenta(&mut d, &Suceso::Letra(false));
    d.s.sin_red = true;
    cuenta(&mut d, &Suceso::Red(false));
    d.s.sin_red = false;
    cuenta(&mut d, &Suceso::Red(true));
    undaload_idioma::con(Idioma::Ingles, || {
        cuenta(&mut d, &Suceso::Idioma);
        let dicho = d.s.undine.dichas.back().expect("lo ha dicho");
        assert!(!dicho.contains(['¡', '¿']), "ya en inglés: {dicho}");
    });
}

/// Lo cambiado en Ajustes lo nota al volver a verse, y lo que se quedó como estaba no es noticia.
#[test]
fn lo_cambiado_en_otra_pantalla_lo_nota_al_volver() {
    let mut d = Delante::nueva();
    d.verse(false);
    d.s.apariencia.letra = Letra::Mayor;
    d.s.sin_red = true;
    assert_eq!(d.dice(60.0), [""; 0]);
    d.s.sin_red = false;
    d.verse(true);
    cuenta(&mut d, &Suceso::Letra(true));
    assert_eq!(d.dice(8.0), [""; 0]);
}

#[test]
fn entre_una_cosa_y_otra_descansa_y_no_repite() {
    let mut d = Delante::nueva();
    d.s.sin_red = true;
    d.s.apariencia.letra = Letra::Mayor;
    d.dice(40.0);
    let [(uno, primera), (dos, segunda)] = &d.dicho[..] else {
        panic!("una detrás de otra: {:?}", d.dicho);
    };
    assert!(dos - uno > f64::from(sucesos::DESCANSA), "{uno} y {dos}");
    let red = Suceso::Red(false).reaccion();
    assert!(
        red.frases.contains(&primera.as_str()),
        "manda lo que importa"
    );
    assert_ne!(primera, segunda);
}

/// Lo que cambia y vuelve antes de que le dé tiempo a decirlo no ha pasado, y de lo mismo solo vale lo último.
#[test]
fn lo_que_va_y_viene_antes_de_decirlo_no_ha_pasado() {
    let mut cola = Cola::default();
    cola.llega(Suceso::Red(false));
    cola.llega(Suceso::Red(true));
    assert_eq!(cola.esperan(), []);
    cola.llega(Suceso::Disco("Uno".to_owned()));
    cola.llega(Suceso::Letra(true));
    cola.llega(Suceso::Disco("Dos".to_owned()));
    let dos = Suceso::Disco("Dos".to_owned());
    assert_eq!(cola.esperan(), [Suceso::Letra(true), dos.clone()]);
    assert_eq!(cola.toca(), Some(dos), "primero, lo que más pesa");
    cola.descansar();
    assert_eq!(cola.toca(), None);
    cola.pasa(sucesos::DESCANSA + 0.1);
    assert_eq!(cola.toca(), Some(Suceso::Letra(true)));
    // Un saludo vale por todos.
    cola.llega(Suceso::TrasDias(6));
    cola.llega(Suceso::TrasFallo);
    assert_eq!(cola.toca(), Some(Suceso::TrasFallo));
    assert_eq!(cola.esperan(), []);
    // Y lo que nadie ha podido oír en un buen rato ya no viene a cuento.
    cola.llega(Suceso::Auriculares);
    cola.envejece(60.0);
    assert_eq!(cola.esperan(), []);
}

#[test]
fn al_enchufar_algo_lo_ve_y_lo_que_ya_estaba_no() {
    let mut d = Delante::nueva();
    let disco = |n: &str| PathBuf::from("/Volumes").join(n);
    recibir(&mut d.s, Noticia::Enchufados(vec![disco("Copias")]));
    assert_eq!(d.dice(4.0), [""; 0], "ya estaba");
    recibir(
        &mut d.s,
        Noticia::Enchufados(vec![disco("Copias"), disco("Viaje")]),
    );
    cuenta(&mut d, &Suceso::Disco("Viaje".to_owned()));
    d.s.biblioteca.lectores = vec![Aparato {
        marca: Marca::Kindle,
        raiz: disco("Kindle"),
    }];
    recibir(
        &mut d.s,
        Noticia::Enchufados(vec![disco("Copias"), disco("Kindle")]),
    );
    cuenta(&mut d, &Suceso::Lector("Kindle"));
    let suenan = |cuales: &[&str]| {
        let una = |n: &&str| ((*n).to_owned(), (*n).to_owned());
        Noticia::Suena(cuales.iter().map(una).collect())
    };
    recibir(&mut d.s, suenan(&["Altavoces"]));
    recibir(&mut d.s, suenan(&["Altavoces", "LG HDR 4K"]));
    assert_eq!(d.dice(4.0), [""; 0], "un monitor no se pone en las orejas");
    recibir(&mut d.s, suenan(&["Altavoces", "AirPods de Ana"]));
    cuenta(&mut d, &Suceso::Auriculares);
    // Sin nadie que lo vea, no es noticia después.
    d.verse(false);
    d.pasar(1.0);
    recibir(&mut d.s, Noticia::Enchufados(vec![disco("Otro")]));
    d.verse(true);
    assert_eq!(d.dice(8.0), [""; 0]);
}

#[test]
fn mientras_se_escribe_pone_cara_y_no_habla() {
    let mut d = Delante::nueva();
    d.s.sin_red = true;
    d.escribe("una de piratas");
    assert_eq!(d.dice(10.0), [""; 0], "escribiendo no se le habla");
    assert_eq!(d.caras, [Emocion::Pirata]);
    d.escribe("una de piratas y luego una comedia");
    d.escribe("una comedia de risa");
    d.dice(4.0);
    assert_eq!(d.caras, [Emocion::Risa]);
    d.escribe("");
    d.dice(2.0);
    assert_eq!(d.caras, [Emocion::Sorpresa], "lo ha borrado todo");
}

#[test]
fn de_lo_que_se_escribe_en_privado_o_es_de_adultos_no_se_le_nota_nada() {
    let mut d = Delante::nueva();
    d.escribe("Hardcore Porn Compilation XXX");
    d.dice(6.0);
    assert_eq!(d.caras, []);
    d.s.preferencias.privada = true;
    d.escribe("una de piratas");
    d.dice(6.0);
    assert_eq!(d.caras, []);
}

#[test]
fn mira_venir_lo_que_se_arrastra_segun_lo_que_sea() {
    let mut d = Delante::nueva();
    let ruta = |n: &str| PathBuf::from("/Users/ana/Downloads").join(n);
    for (nombre, cara) in [
        ("Metropolis.mkv", Emocion::Cine),
        ("ubuntu.torrent", Emocion::Atenta),
        ("Quijote.epub", Emocion::Lectura),
        ("Cuatro estaciones.flac", Emocion::Musica),
        ("playa.jpg", Emocion::Arte),
        ("Blender.dmg", Emocion::Lista),
        ("cosas.zip", Emocion::Misterio),
        ("Carpeta", Emocion::Viaje),
        ("dato.xyzw", Emocion::Atenta),
    ] {
        d.olvidar();
        arrastrar(&mut d.s, true, Some(&[ruta(nombre)]));
        d.s.arrastrando = true;
        viene_por(&mut d.s, 900.0, 60.0);
        assert_eq!(d.dice(2.0), [""; 0], "{nombre}: mira y calla");
        assert_eq!(d.caras, [cara], "{nombre}");
        assert!(d.s.undine.va[MIRA][0] > 0.3, "{nombre}: lo sigue");
        // Quien lo recoge dice antes que ya no se arrastra nada.
        d.s.arrastrando = false;
        arrastrar(&mut d.s, false, None);
        let suelta = Suceso::Suelta(Arrastrado::de(&[ruta(nombre)])).reaccion();
        let dichas = d.dice(1.0);
        assert!(suelta.frases.contains(&dichas[0].as_str()), "{dichas:?}");
        assert!(d.s.undine.viene.is_none() && d.s.undine.arrastre.is_none());
        d.pasar(20.0);
    }
    // Dos cosas distintas son varias; se van por donde han venido.
    let varias = [ruta("a.mkv"), ruta("b.epub")];
    assert_eq!(Arrastrado::de(&varias), Arrastrado::Varios);
    arrastrar(&mut d.s, true, Some(&varias));
    d.s.arrastrando = true;
    d.pasar(1.0);
    arrastrar(&mut d.s, false, None);
    d.s.arrastrando = false;
    let dichas = d.dice(1.0);
    let se_va = Suceso::SeVa.reaccion();
    assert!(se_va.frases.contains(&dichas[0].as_str()), "{dichas:?}");
}

#[test]
fn lo_que_se_arrastra_no_le_dice_nada_si_es_de_adultos_o_no_se_la_ve() {
    let adulto = [PathBuf::from("/a/Hardcore Porn Compilation XXX.mkv")];
    let normal = [PathBuf::from("/a/Metropolis.mkv")];
    for (rutas, se_ve, calma) in [
        (&adulto, true, false),
        (&normal, false, false),
        (&normal, true, true),
    ] {
        let mut d = Delante::nueva();
        d.verse(se_ve);
        d.s.tranquilo = calma;
        d.pasar(8.0);
        d.olvidar();
        d.s.undine.dicho = None;
        arrastrar(&mut d.s, true, Some(rutas));
        assert!(d.s.undine.arrastre.is_none() && d.s.undine.humor.is_none());
        arrastrar(&mut d.s, false, None);
        assert!(d.s.undine.dicho.is_none());
    }
}

#[test]
fn al_volver_lo_cuenta_de_una_vez() {
    let mut d = Delante::nueva();
    let fuera = |d: &mut Delante, que: &[(Cosa, usize)]| {
        d.verse(false);
        d.pasar(2.0);
        let mut r = Recuento::default();
        for (cosa, n) in que {
            apuntar(&mut d.s, *cosa, *n, None);
            r.suma(*cosa, *n, None);
        }
        d.verse(true);
        r
    };
    for que in [
        &[(Cosa::Borrado, 3)][..],
        &[(Cosa::Visto, 1)],
        &[(Cosa::Leido, 1)],
        &[(Cosa::Ordenado, 1)],
        &[(Cosa::Compartido, 1)],
        &[(Cosa::Borrado, 2), (Cosa::Deshecho, 1)],
        &[(Cosa::Visto, 1), (Cosa::Borrado, 4)],
        &[(Cosa::Visto, 1), (Cosa::Leido, 1), (Cosa::Compartido, 1)],
    ] {
        let r = fuera(&mut d, que);
        cuenta(&mut d, &Suceso::Vuelve(r));
    }
    // Delante de ella no hace falta contárselo, y sin haber hecho nada no hay nada que decir.
    apuntar(&mut d.s, Cosa::Borrado, 2, None);
    fuera(&mut d, &[]);
    assert_eq!(d.dice(8.0), [""; 0]);
}

#[test]
fn lo_que_se_ha_visto_se_nombra_y_lo_que_se_deshace_no_se_cuenta_dos_veces() {
    let mut r = Recuento::default();
    r.suma(Cosa::Visto, 1, Some("Metrópolis".to_owned()));
    let suya = Suceso::Vuelve(r.clone()).reaccion();
    assert!(suya.decir(suya.frases[0]).contains("«Metrópolis»"));
    r.suma(Cosa::Borrado, 3, None);
    r.suma(Cosa::Deshecho, 1, None);
    r.suma(Cosa::Borrado, 1, None);
    r.sin_lo_visto();
    let suya = Suceso::Vuelve(r).reaccion();
    assert_eq!(suya.accion, Some(Accion::Papelera));
    assert_eq!(suya.n, "1");
}

/// Un título con llaves no se confunde con un hueco.
#[test]
fn un_titulo_raro_no_descoloca_la_frase() {
    let r = Suceso::SerieAcabada("El {n} de {a}".to_owned()).reaccion();
    assert_eq!(
        r.decir("Último capítulo de «{t}». ¿Y ahora qué?"),
        "Último capítulo de «El {n} de {a}». ¿Y ahora qué?"
    );
}

/// Cada uno de estos la deja sin decir nada, aunque tenga algo esperando.
#[test]
fn se_calla_cuando_toca() {
    type Callar = fn(&mut Delante);
    let silencios: [(&str, Callar); 7] = [
        ("espera un permiso", |d| {
            let mut otra = State::default();
            let suya = crate::escenas::ESCENAS
                .iter()
                .find(|e| e.0 == "asistente-tarea-permiso");
            (suya.expect("la escena").1)(&mut otra);
            d.s.agente = otra.agente;
            assert!(crate::agente::espera_permiso(&d.s));
        }),
        ("piensa", |d| d.s.pensando = true),
        ("se escribe", |d| d.escribe("lo de ayer")),
        ("hay un cuadro", |d| {
            d.s.dialogo = Some(crate::state::Dialogo::Estreno);
        }),
        ("con los efectos quitados", |d| d.calma = true),
        ("en modo tranquilo", |d| d.s.tranquilo = true),
        ("sin ella", |d| d.s.preferencias.undine = false),
    ];
    for (que, callar) in silencios {
        let mut d = Delante::nueva();
        callar(&mut d);
        d.s.sin_red = true;
        d.s.apariencia.letra = Letra::Mayor;
        assert_eq!(d.dice(30.0), [""; 0], "{que}");
    }
}

/// Con el modo tranquilo se le nota en la cara y no dice nada; al quitarlo, sí. Lo que pasó mientras no lo cuenta después.
#[test]
fn al_ponerle_el_modo_tranquilo_se_calma_sin_hablar() {
    let mut d = Delante::nueva();
    d.s.tranquilo = true;
    assert_eq!(d.dice(3.0), [""; 0]);
    assert_eq!(d.caras, [Emocion::Calma]);
    d.s.sin_red = true;
    assert_eq!(d.dice(30.0), [""; 0]);
    d.s.tranquilo = false;
    cuenta(&mut d, &Suceso::Tranquilo(false));
    assert_eq!(d.dice(6.0), [""; 0], "de la red ya no habla");
}

#[test]
fn en_privado_no_apunta_ni_nombra_nada() {
    let mut d = Delante::nueva();
    d.verse(false);
    d.pasar(1.0);
    d.s.preferencias.privada = true;
    apuntar(&mut d.s, Cosa::Visto, 1, Some("Metrópolis".to_owned()));
    apuntar(&mut d.s, Cosa::Borrado, 2, None);
    d.verse(true);
    assert_eq!(d.dice(10.0), [""; 0]);
    let vista = Path::new("/cine/Metropolis (1927).mkv");
    assert_eq!(costumbres::titulo_de(&d.s, "aa", vista), None);
    d.s.preferencias.privada = false;
    assert!(costumbres::titulo_de(&d.s, "aa", vista).is_some());
}

/// Ponerlo después tampoco deja que salga lo que ya iba a nombrar, y lo que se enchufa en privado no se dice.
#[test]
fn en_privado_no_sale_ningun_nombre_que_ya_esperaba() {
    let mut d = Delante::nueva();
    let disco = |n: &str| PathBuf::from("/Volumes").join(n);
    recibir(&mut d.s, Noticia::Enchufados(vec![]));
    d.verse(false);
    d.pasar(1.0);
    apuntar(&mut d.s, Cosa::Visto, 1, Some("Metrópolis".to_owned()));
    d.verse(true);
    d.pasar(0.2);
    assert_eq!(d.s.undine.cola.esperan().len(), 1);
    d.s.preferencias.privada = true;
    d.s.undine
        .cola
        .llega(Suceso::SerieAcabada("Silo".to_owned()));
    recibir(&mut d.s, Noticia::Enchufados(vec![disco("Viaje")]));
    assert_eq!(d.dice(9.0), [""; 0]);
}

/// Si se va y vuelve antes de que lo cuente, se junta.
#[test]
fn dos_ausencias_seguidas_se_cuentan_juntas() {
    let mut cola = Cola::default();
    let mut antes = Recuento::default();
    antes.suma(Cosa::Visto, 1, Some("Metrópolis".to_owned()));
    let mut despues = Recuento::default();
    despues.suma(Cosa::Borrado, 2, None);
    cola.llega(Suceso::Vuelve(antes.clone()));
    cola.llega(Suceso::Vuelve(despues));
    antes.suma(Cosa::Borrado, 2, None);
    assert_eq!(cola.esperan(), [Suceso::Vuelve(antes)]);
}

/// Nada de lo que nota aquí cambia lo que se ve de ella en el móvil: ni la cara ni, claro, la frase.
#[test]
fn en_el_movil_no_se_nota_lo_que_pasa_en_el_mac() {
    use super::tira::{Momento, Nota, toca};
    let mut d = Delante::nueva();
    let mut m = Momento::default();
    assert_eq!(toca(&d.s, &mut m, Nota::Todo).as_deref(), Some("quieta"));
    d.escribe("una de piratas");
    d.pasar(1.0);
    assert_eq!(d.s.undine.humor.map(|h| h.emocion), Some(Emocion::Pirata));
    assert_eq!(toca(&d.s, &mut m, Nota::Todo).as_deref(), Some("quieta"));
    d.escribe("");
    d.verse(false);
    d.pasar(6.0);
    apuntar(&mut d.s, Cosa::Leido, 1, Some("Diario de Ana".to_owned()));
    d.verse(true);
    let dichas = d.dice(4.0);
    assert!(dichas[0].contains("Diario de Ana"), "{dichas:?}");
    assert_eq!(toca(&d.s, &mut m, Nota::Todo).as_deref(), Some("quieta"));
}

const DIA: i64 = 86_400;

fn con_biblioteca(elementos: Vec<Elemento>) -> State {
    let mut s = State::default();
    let raices = [PathBuf::from("/yo/Undaload")];
    let fichas = elementos
        .into_iter()
        .map(|e| {
            let l = Lectura::de(&e.ruta, e.paquete, &raices);
            Ficha::nueva(e, l)
        })
        .collect();
    s.biblioteca.poner_fichas(Arc::new(fichas));
    s
}

fn bajado(id: i64, nombre: &str, hace: i64) -> Elemento {
    Elemento {
        id,
        ruta: Path::new("/yo/Undaload").join(nombre),
        en_carpeta: true,
        bajado: true,
        // Ya se miró, y está limpio.
        acceso: 1,
        anadido: crate::consultor::ahora() - hace * DIA,
        ..Elemento::default()
    }
}

fn se_le_ocurre(s: &State, c: &mut costumbres::Costumbres) -> Option<Ocurrencia> {
    ocurrencias::una(s, crate::consultor::ahora(), 0, c, &mut |_| 0)
}

#[test]
fn recuerda_lo_que_se_bajo_hace_un_mes_y_no_se_ha_abierto_una_vez() {
    let s = con_biblioteca(vec![
        bajado(1, "Nosferatu (1922).mkv", 2),
        bajado(2, "Metropolis (1927).mkv", 31),
        bajado(3, "Haxan (1922).mkv", 900),
    ]);
    let mut c = costumbres::Costumbres::default();
    let o = se_le_ocurre(&s, &mut c).expect("la del mes pasado");
    assert!(o.texto.contains("Metropolis"), "{}", o.texto);
    assert!(matches!(o.accion, Some(Accion::Abrir(2, _))), "se pulsa");
    assert!(o.de.is_some_and(|d| !d.contains("Metropolis")));
    assert_eq!(se_le_ocurre(&s, &mut c), None, "una vez dicha, dicha está");
}

#[test]
fn de_lo_de_adultos_de_lo_dudoso_y_en_privado_no_se_le_ocurre_nada() {
    let sin_mirar = Elemento {
        acceso: 0,
        ..bajado(2, "Metropolis (1927).mkv", 31)
    };
    let falta = Elemento {
        falta: true,
        ..bajado(3, "Haxan (1922).mkv", 31)
    };
    let mut s = con_biblioteca(vec![
        bajado(1, "Hardcore Porn Compilation XXX.mkv", 31),
        sin_mirar,
        falta,
    ]);
    let mut nada = costumbres::Costumbres::default();
    assert_eq!(se_le_ocurre(&s, &mut nada), None);
    s = con_biblioteca(vec![bajado(1, "Metropolis (1927).mkv", 31)]);
    s.preferencias.privada = true;
    assert_eq!(se_le_ocurre(&s, &mut nada), None);
}

/// Lo que se dice en los tres idiomas, con sus mismos huecos.
#[test]
fn todo_lo_que_dice_esta_en_los_tres_idiomas() {
    let suyas: [&[&str]; 13] = [
        &dichos::PRIMERA,
        &dichos::OLVIDADA,
        &dichos::CAPITULO,
        &dichos::MANANA,
        &dichos::CABE,
        &dichos::REPETIDA,
        &dichos::SIGUIENTE,
        &dichos::CASI,
        &dichos::LEYENDO,
        &dichos::HACE_UN_ANO,
        &dichos::SIN_ESTRENAR,
        &dichos::PAPELERA,
        &dichos::LLEGADA,
    ];
    let huecos = |t: &str| ["{t}", "{n}", "{a}", "{b}", "{d}"].map(|h| t.contains(h));
    for frase in sucesos::TODAS.iter().chain(&suyas).copied().flatten() {
        assert!(frase.chars().count() <= 44, "«{frase}» es muy larga");
        for idioma in [Idioma::Ingles, Idioma::Chino] {
            let dicha = undaload_idioma::con(idioma, || undaload_idioma::rotulo(frase));
            assert_ne!(&*dicha, *frase, "«{frase}» no está en {}", idioma.id());
            assert_eq!(huecos(&dicha), huecos(frase), "{dicha}");
        }
    }
    let de_ratos = |idioma| {
        undaload_idioma::con(idioma, || {
            Rato::TODOS
                .into_iter()
                .flat_map(Rato::pasos)
                .map(|p| p.dice)
                .collect::<Vec<_>>()
        })
    };
    let en_espanol = de_ratos(Idioma::Espanol);
    for idioma in [Idioma::Ingles, Idioma::Chino] {
        for (suya, espanol) in de_ratos(idioma).iter().zip(&en_espanol) {
            assert!(
                // Un bostezo o un estornudo son iguales en inglés.
                idioma == Idioma::Ingles && !espanol.trim().contains(' ')
                    || *espanol == "A… a…"
                    || espanol.is_empty()
                    || suya != espanol,
                "«{espanol}» en {}",
                idioma.id()
            );
        }
    }
}

/// Ningún suceso se queda sin cara ni sin frase, y su hueco siempre se llena.
#[test]
fn cada_suceso_tiene_su_cara_y_sus_frases() {
    let que = || "Metrópolis".to_owned();
    for suceso in [
        Suceso::TrasFallo,
        Suceso::TrasActualizar,
        Suceso::TrasDias(9),
        Suceso::Aniversario(1),
        Suceso::Aniversario(3),
        Suceso::Red(true),
        Suceso::SerieAcabada(que()),
        Suceso::TerceraPelicula,
        Suceso::Obras(100),
        Suceso::Madrugadas,
        Suceso::Lector("Kobo"),
        Suceso::Disco(que()),
        Suceso::Auriculares,
        Suceso::Suelta(Arrastrado::Torrent),
        Suceso::SeVa,
    ] {
        let mut d = Delante::nueva();
        d.s.undine.cola.llega(suceso.clone());
        let r = suceso.reaccion();
        assert!(r.frases.iter().all(|f| !r.decir(f).contains('{')));
        assert!(
            r.caras.iter().all(|e| e.aire().adorno != Adorno::Nada),
            "{suceso:?}: con algo que lleve"
        );
        cuenta(&mut d, &suceso);
    }
}

/// Ella con un gestor de modelos de mentira, en un puerto de este Mac.
struct ConModelo {
    d: Delante,
    gestor: Arc<Gestor>,
    mac: ConGestor,
    base: PathBuf,
    /// Lleva el hilo del gestor.
    _hilos: State,
}

impl Drop for ConModelo {
    fn drop(&mut self) {
        self.gestor.tarda.store(false, Ordering::Release);
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

impl ConModelo {
    fn nuevo(que: &str, dice: &str) -> Self {
        let base =
            std::env::temp_dir().join(format!("undaload-chispa-{que}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let gestor = Arc::new(Gestor::default());
        gestor.cargado.store(true, Ordering::Release);
        dice.clone_into(&mut gestor.dice.lock().unwrap());
        let hilos = State::default();
        let url = gestor.servir(&hilos.entorno.asa());
        let mac = ConGestor::nuevo(&base.join("modelos"), &url);
        let s = State {
            entorno: Entorno::en(&base.join("datos"), &base.join("bajadas"))
                .expect("entorno")
                .sin_componentes()
                .sin_internet()
                .con_modelo(mac.propio.clone()),
            ..State::default()
        };
        let mut d = Delante::con(s);
        d.s.modelo = Modelo::Listo;
        mac.propio.se_acaba_de_usar();
        Self {
            d,
            gestor,
            mac,
            base,
            _hilos: hilos,
        }
    }

    /// Vuelve de haber visto algo: tiene una frase suya que decir.
    fn vuelve(&mut self) {
        self.d.olvidar();
        self.d.verse(false);
        self.d.pasar(0.5);
        let titulo = Some("Metrópolis".to_owned());
        apuntar(&mut self.d.s, Cosa::Visto, 1, titulo);
        self.d.verse(true);
    }

    /// Deja pasar el tiempo de verdad hasta que dice algo.
    fn dice(&mut self) -> String {
        let limite = Instant::now() + Duration::from_secs(20);
        while self.d.dicho.is_empty() {
            assert!(Instant::now() < limite, "no dice nada");
            while let Some(e) = self.d.s.entorno.siguiente_evento() {
                runtime::aplicar(&mut self.d.s, e);
            }
            // Una vuelta, y lo que dura: su plazo es de tiempo de verdad.
            self.d.pasar(1.0 / 60.0);
            std::thread::sleep(Duration::from_millis(30));
        }
        self.d.dicho[0].1.clone()
    }

    fn chats(&self) -> u32 {
        self.gestor.chats.load(Ordering::Acquire)
    }
}

fn es_de_siempre(dicho: &str) -> bool {
    let mut r = Recuento::default();
    r.suma(Cosa::Visto, 1, Some("Metrópolis".to_owned()));
    let r = Suceso::Vuelve(r).reaccion();
    r.frases.iter().any(|f| r.decir(f) == dicho)
}

#[test]
fn con_el_modelo_cargado_lo_dice_a_su_manera_y_no_mas_de_una_vez_cada_dos_minutos() {
    let mut m = ConModelo::nuevo(
        "bien",
        r#"{"emocion": "asombro", "frase": "¡Menudos rascacielos, «{t}»!"}"#,
    );
    m.vuelve();
    assert_eq!(m.dice(), "¡Menudos rascacielos, «Metrópolis»!");
    assert_eq!(m.d.caras, [Emocion::Asombro]);
    assert_eq!(m.chats(), 1);
    m.d.pasar(30.0);
    m.vuelve();
    assert!(es_de_siempre(&m.dice()));
    assert_eq!(m.chats(), 1, "hasta dentro de dos minutos, nada");
}

#[test]
fn si_el_modelo_no_esta_cargado_o_lleva_rato_sin_usarse_ni_se_le_pregunta() {
    let bien = r#"{"emocion": "asombro", "frase": "¡Menudos rascacielos, «{t}»!"}"#;
    let mut m = ConModelo::nuevo("sin-cargar", bien);
    m.gestor.cargado.store(false, Ordering::Release);
    m.vuelve();
    assert!(es_de_siempre(&m.dice()));
    assert_eq!(m.chats(), 0, "preguntarle lo habría cargado");
    let mut m = ConModelo::nuevo("ocupado", bien);
    m.gestor.de_otros.store(1, Ordering::Release);
    m.vuelve();
    assert!(es_de_siempre(&m.dice()));
    assert_eq!(m.chats(), 0, "está con otra app");
    let mut m = ConModelo::nuevo("elegido", bien);
    m.d.s.asistente.motor_elegido = true;
    m.vuelve();
    assert!(es_de_siempre(&m.dice()));
    assert_eq!(m.chats(), 0, "puede ser de otro equipo");
}

#[test]
fn si_el_modelo_tarda_o_dice_algo_que_no_vale_no_se_nota() {
    let mut m = ConModelo::nuevo("mal", r#"{"emocion": "cine", "frase": "Pulsa aquí ya"}"#);
    m.vuelve();
    assert!(es_de_siempre(&m.dice()));
    assert_eq!(m.chats(), 1);
    let mut m = ConModelo::nuevo("tarda", "da igual");
    m.gestor.tarda.store(true, Ordering::Release);
    m.vuelve();
    let desde = Instant::now();
    assert!(es_de_siempre(&m.dice()));
    // Antes ha esperado a que se la vea bien: lo que se cuenta es que no se queda esperando al modelo.
    assert!(desde.elapsed() < Duration::from_secs(8));
}

#[test]
fn en_cuanto_se_le_pregunta_algo_el_modelo_queda_libre() {
    let mut m = ConModelo::nuevo("cede", "da igual");
    m.gestor.tarda.store(true, Ordering::Release);
    m.vuelve();
    let limite = Instant::now() + Duration::from_secs(10);
    while m.chats() == 0 {
        assert!(Instant::now() < limite, "no llega a preguntar");
        m.d.pasar(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(m.d.s.undine.chispa.ocupa());
    ceder(&mut m.d.s);
    assert!(!m.d.s.undine.chispa.ocupa());
    // Y al ponerse a escribir también, aunque no haya preguntado aún.
    drop(m);
    let mut m = ConModelo::nuevo("cede-escribiendo", "da igual");
    m.gestor.tarda.store(true, Ordering::Release);
    m.vuelve();
    while !m.d.s.undine.chispa.ocupa() {
        m.d.pasar(1.0 / 60.0);
    }
    m.d.escribe("una de piratas");
    m.d.pasar(0.1);
    assert!(!m.d.s.undine.chispa.ocupa());
    assert!(m.mac.propio.usado_hace(Duration::from_secs(60)));
}

/// Hoy, a esa hora de aquí.
fn hoy_a_las(hora: i64) -> i64 {
    let ahora = crate::consultor::ahora();
    let (_, reloj) = crate::formato::dia_y_hora(ahora);
    let (h, m) = reloj.split_once(':').expect("una hora");
    let van = h.parse::<i64>().unwrap() * 60 + m.parse::<i64>().unwrap();
    ahora - ahora % 60 + (hora * 60 - van) * 60
}

#[test]
fn de_noche_propone_la_que_cabe_entera_y_una_por_noche() {
    use crate::biblioteca::obras::{Averiguada, Saber};
    use undaload_sources::fichas::detalle::Detalle;
    let mut s = con_biblioteca(vec![
        bajado(1, "Metropolis (1927).mkv", 2),
        bajado(2, "Nosferatu (1922).mkv", 3),
    ]);
    let mut saber = Saber::default();
    for (id, minutos) in [(1, 153), (2, 94)] {
        let obra = s.biblioteca.ficha(id).and_then(|f| f.obra.clone());
        let detalle = Detalle {
            minutos: Some(minutos),
            ..Detalle::default()
        };
        let clave = obra.expect("se sabe cuál es").clave.clone();
        saber
            .averiguadas
            .insert(clave, Averiguada::Una(Arc::new(detalle)));
    }
    s.biblioteca.saber = Arc::new(saber);
    let mut c = costumbres::Costumbres::default();
    let mut a_las = |hora| ocurrencias::una(&s, hoy_a_las(hora), 0, &mut c, &mut |_| 0);
    assert_eq!(a_las(16), None, "por la tarde no");
    let o = a_las(22).expect("la corta");
    assert!(o.texto.contains("Nosferatu"), "{}", o.texto);
    assert!(o.texto.contains("1 h 34 min"), "{}", o.texto);
    assert!(matches!(o.accion, Some(Accion::Abrir(2, _))));
    assert_eq!(a_las(20), None, "una por noche");
}

#[test]
fn ve_lo_repetido_lo_que_se_esta_leyendo_y_lo_que_no_se_ha_mirado() {
    use crate::biblioteca::repetidos::Paso;
    use undaload_engines::biblioteca::duplicados::{Copia, Iguales};
    use undaload_engines::store::Marca as PorDonde;
    let libro = Elemento {
        tamano: 7,
        modificado: 9,
        ..bajado(1, "Quijote.epub", 2)
    };
    let ruta = libro.ruta.clone();
    let mut s = con_biblioteca(vec![
        libro,
        bajado(2, "Metropolis (1927).mkv", 2),
        bajado(3, "copia/Metropolis (1927).mkv", 2),
    ]);
    let por_donde = PorDonde {
        parte: 3,
        de: 10,
        donde: String::new(),
    };
    s.visor
        .marcas
        .insert(crate::visor::clave_de(&ruta, 7, 9), por_donde);
    let copia = |id| Copia {
        id,
        familia: id.unsigned_abs(),
        suyo: 1,
    };
    s.biblioteca.repetidos.paso = Paso::Listo(vec![Iguales {
        tamano: 1,
        elementos: vec![copia(2), copia(3)],
    }]);
    for id in ["a", "b", "c"] {
        s.sin_ver.apuntar(id.to_owned());
    }
    let mut c = costumbres::Costumbres::default();
    let mut dichas = vec![];
    while let Some(o) = se_le_ocurre(&s, &mut c) {
        dichas.push((o.texto, o.accion.expect("se pulsa")));
        assert!(dichas.len() < 10, "no acaba: {dichas:?}");
    }
    let hay = |que: &str, accion: fn(&Accion) -> bool| {
        dichas.iter().any(|(t, a)| t.contains(que) && accion(a))
    };
    assert!(hay("Quijote", |a| matches!(a, Accion::Abrir(1, _))));
    assert!(hay("2 copias", |a| *a == Accion::Repetidos), "{dichas:?}");
    assert!(hay("3 cosas", |a| *a == Accion::Descargas), "{dichas:?}");
    assert_eq!(dichas.len(), 3, "{dichas:?}");
}

/// La primera de todas tiene su frase; a quien ya tenía descargas no se le cuenta como primera.
#[test]
fn la_primera_descarga_se_celebra_y_las_demas_se_cuentan() {
    let mut m = Memoria::default();
    let mut c = costumbres::Costumbres::default();
    let mut s = State::default();
    let mut mira = |s: &State| m.pensar(s, 5.0, crate::consultor::ahora(), &mut c, &mut |_| 0);
    mira(&s);
    s.transferencias = vec![crate::escenas::bajada("una", "Metrópolis (1927)", 100.0)];
    let o = mira(&s).expect("ha llegado");
    assert!(o.texto.starts_with("¡La primera!"), "{}", o.texto);
    assert_eq!(o.emocion, Emocion::Fiesta);
}

#[test]
fn varias_que_llegan_mientras_no_se_la_ve_se_cuentan_juntas() {
    let mut d = Delante::nueva();
    d.verse(false);
    d.pasar(1.0);
    d.s.transferencias = ["una", "dos", "tres"]
        .map(|id| crate::escenas::bajada(id, &format!("Faros {id}"), 100.0))
        .to_vec();
    d.verse(true);
    let mut r = Recuento::default();
    r.suma(Cosa::Bajado, 3, None);
    cuenta(&mut d, &Suceso::Vuelve(r));
    assert_eq!(d.dice(4.0), [""; 0], "y ya no una a una");
}
