//! El envío entero, de la lista a la vuelta, con las teles de mentira.

use std::path::Path;
use std::time::Instant;

use undaload_engines::store::{Descarga, Vista};
use undaload_engines::verificacion::Resumen;
use undaload_engines::{EngineKind, EstadoDescarga};
use undaload_reproductor::Pista;

use super::super::{Material, alternar_pausa, cerrar, ir_a, latir, poner_volumen};
use super::*;
use crate::runtime::{self, Entorno};
use crate::state::{Mensaje, Pantalla, Verificacion};
use rune::{Env, Runtime};

#[path = "../../../../undaload/tests/comun/teles.rs"]
mod teles;

use teles::{Falsa, Manera};

struct Banco {
    s: State,
    base: std::path::PathBuf,
    empieza: Instant,
}

impl Drop for Banco {
    fn drop(&mut self) {
        cerrar(&mut self.s);
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

fn pista(tipo: Tipo, codec: &str) -> Pista {
    Pista {
        id: 1,
        tipo,
        titulo: None,
        idioma: None,
        codec: Some(codec.to_owned()),
        perfil: Some("High".to_owned()),
        flujo: Some(u32::from(tipo == Tipo::Audio)),
        canales: None,
        origen: None,
        puesta: true,
        segunda: false,
        forzada: false,
        para_sordos: false,
        para_ciegos: false,
        medida: None,
    }
}

impl Banco {
    /// Viendo un MP4 ya bajado, por el segundo 600.
    fn nuevo(nombre: &str, archivo: &str, pistas: Vec<Pista>) -> Self {
        let base =
            std::env::temp_dir().join(format!("undaload-tele-{nombre}-{}", std::process::id()));
        let entorno = Entorno::en(&base.join("datos"), &base.join("bajadas")).expect("entorno");
        let ruta = base.join(archivo);
        std::fs::write(&ruta, vec![7_u8; 200_000]).expect("vídeo");
        let motores = entorno.motores();
        motores
            .store()
            .alta(&Descarga {
                infohash: "aa".into(),
                nombre: "Película".into(),
                motor: EngineKind::Directa,
                estado: EstadoDescarga::Completada,
                progreso: 100.0,
                tamano: None,
                ruta: Some(ruta.display().to_string()),
            })
            .expect("alta");
        let emision = entorno
            .asa()
            .block_on(motores.emitir("aa", 0))
            .expect("emite");
        let mut s = State {
            entorno,
            ..State::default()
        };
        s.preferencias.red_local_explicada = true;
        let mut v = Viendo::nuevo(7, "aa", 0, Path::new(archivo));
        v.mostrar(600.0, 3_600.0, 1.0);
        v.pistas = pistas;
        v.material = Some(Material {
            emision,
            enlinea: None,
            sonido_en_linea: None,
            subtitulos: Vec::new(),
            sonidos: Vec::new(),
            vista: Vista::default(),
            disco: None,
            dolby: false,
        });
        s.viendo = Some(v);
        Self {
            s,
            base,
            empieza: Instant::now(),
        }
    }

    fn pelicula(nombre: &str) -> Self {
        Self::nuevo(
            nombre,
            "Película.mp4",
            vec![pista(Tipo::Imagen, "h264"), pista(Tipo::Audio, "aac")],
        )
    }

    fn encender(&mut self, manera: Manera) -> Falsa {
        let asa = self.s.entorno.asa();
        let falsa = asa.block_on(teles::de_google("Salón", "Chromecast", manera));
        let destinos = asa.block_on(teles::destinos(Some(&falsa), None));
        self.s.entorno.destinos_de_tele = Some(destinos);
        falsa
    }

    fn v(&self) -> &Viendo {
        self.s.viendo.as_ref().expect("abierto")
    }

    fn hasta(&mut self, que: impl Fn(&State) -> bool) {
        let limite = Instant::now() + Duration::from_secs(30);
        while !que(&self.s) {
            let v = self.s.viendo.as_ref();
            assert!(
                Instant::now() < limite,
                "no llega: {:?} {:?}",
                v.and_then(|v| v.tele.as_ref()),
                self.s.aviso.as_ref().map(|a| &a.texto)
            );
            let ahora = self.empieza.elapsed().as_secs_f64();
            let mut tx = Tx::default();
            runtime::poll(&mut self.s, ahora, &mut tx);
            latir(&mut self.s, ahora, &mut tx);
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Abre la lista y elige la primera.
    fn elegir(&mut self) {
        abrir_panel_tele(&mut self.s);
        self.hasta(|s| {
            let b = s.viendo.as_ref().and_then(|v| v.busca.as_ref());
            b.is_some_and(|b| !b.hallazgo.teles.is_empty())
        });
        let busca = self.v().busca.as_ref().expect("lista");
        let tele = busca.hallazgo.teles[0].clone();
        assert!(
            self.v().tele.is_none() && !self.v().pausa,
            "hasta elegir, sigue aquí"
        );
        elegir_tele(&mut self.s, tele);
    }
}

fn alli(s: &State) -> bool {
    s.viendo.as_ref().is_some_and(Viendo::en_la_tele)
}

/// La que no trae subtítulos es justo la que los necesita: se buscan con su botón, con la S y desde el menú.
#[test]
fn a_una_pelicula_sin_subtitulos_se_le_pueden_buscar() {
    use crate::reproduccion::cine::Panel;
    use crate::reproduccion::traer;
    let con_s = |s: &mut State| {
        let s_sola = rune::KeyEvent::from(rune::Key::Text("s".into()));
        crate::reproduccion::tecla(s, &s_sola, &mut rune::Tx::default());
    };
    let mut c = Banco::pelicula("sin-subtitulos");
    let v = c.s.viendo.as_ref().expect("abierta");
    assert!(traer::hace_falta(v));
    let buscar = crate::reproduccion::mandos::MANDOS
        .iter()
        .find(|m| m.id == "cine-traer")
        .expect("está en el menú");
    assert!(buscar.en_menu && (buscar.sirve)(&c.s, v));
    con_s(&mut c.s);
    assert_eq!(c.s.cine.panel, Some(Panel::Traer));

    // Con alguno, la S va pasando por ellos y buscar sigue en su lista y en el menú.
    let mut c = Banco::pelicula("con-subtitulos");
    let v = c.s.viendo.as_mut().expect("abierta");
    v.pistas.push(pista(Tipo::Subtitulos, "subrip"));
    assert!(!traer::hace_falta(v) && traer::se_puede(v));
    con_s(&mut c.s);
    assert_eq!(c.s.cine.panel, None);
}

#[test]
fn de_la_lista_a_la_tele_y_de_vuelta_al_mismo_punto() {
    let mut b = Banco::pelicula("vuelta");
    let falsa = b.encender(Manera::default());
    let ordenes = b.s.viendo.as_mut().expect("abierto").escuchar_ordenes();
    b.elegir();
    assert_eq!(
        ordenes.borrow().last(),
        Some(&Orden::Pausa(true)),
        "aquí se calla"
    );
    b.hasta(alli);
    assert!(b.v().ahora() >= 600.0 && b.v().ahora() < 610.0);
    assert!(!b.v().panel_tele && b.v().busca.is_none(), "ya no se busca");
    assert!(b.s.preferencias.ultima_tele.starts_with("g:"));
    // Todo lo que se toca aquí pasa allí.
    ir_a(&mut b.s, 1_500.0, true);
    b.hasta(|_| falsa.mirar(|d| d.ha_hecho("SEEK")));
    alternar_pausa(&mut b.s);
    b.hasta(|_| falsa.mirar(|d| !d.en_marcha));
    let volumen = b.s.preferencias.volumen;
    poner_volumen(&mut b.s, 62.0, true);
    b.hasta(|_| falsa.mirar(|d| (d.volumen - 0.62).abs() < 0.01));
    assert_eq!(b.s.preferencias.volumen, volumen, "el de aquí no cambia");
    assert!(
        ordenes
            .borrow()
            .iter()
            .all(|o| !matches!(o, Orden::Volumen(_) | Orden::Ir { .. }))
    );
    alternar_pausa(&mut b.s);
    b.hasta(|s| s.viendo.as_ref().is_some_and(|v| v.ahora() > 1_501.0));
    volver_de_la_tele(&mut b.s);
    let ultimas: Vec<Orden> = ordenes.borrow().iter().rev().take(2).cloned().collect();
    assert_eq!(ultimas[0], Orden::Pausa(false));
    assert!(
        matches!(ultimas[1], Orden::Ir { segundo, .. } if (1_501.0..1_510.0).contains(&segundo))
    );
    b.hasta(|_| falsa.mirar(|d| d.ha_hecho("STOP")));
}

#[test]
fn si_la_tele_se_apaga_se_queda_aqui_quieto_y_lo_cuenta() {
    let mut b = Banco::pelicula("apagada");
    let falsa = b.encender(Manera {
        se_apaga: Some(2_000),
        ..Manera::default()
    });
    b.elegir();
    b.hasta(alli);
    b.hasta(|s| s.viendo.as_ref().is_some_and(|v| v.corte.is_some()));
    let v = b.v();
    assert!(v.tele.is_none() && v.pausa);
    assert!((600.0..620.0).contains(&v.ahora()), "por donde iba");
    let que = v.corte.as_ref().expect("lo cuenta").que.clone();
    assert_eq!(que, "La tele del salón ha dejado de contestar");
    seguir_aqui(&mut b.s);
    assert!(!b.v().pausa && b.v().corte.is_none());
    drop(falsa);
}

#[test]
fn con_malware_se_quita_tambien_de_la_tele() {
    let mut b = Banco::pelicula("malware");
    let falsa = b.encender(Manera::default());
    b.elegir();
    b.hasta(alli);
    let malo = Verificacion::Hecha(Resumen {
        aislados: vec!["Película.mp4".into()],
        ..Resumen::default()
    });
    runtime::aplicar(&mut b.s, Evento::Verificacion("aa".into(), malo));
    assert!(b.s.viendo.is_none());
    b.hasta(|_| falsa.mirar(|d| d.ha_hecho("STOP") && !d.en_marcha));
}

#[test]
fn ponlo_en_la_tele_no_hace_falta_senalarla() {
    let mut b = Banco::pelicula("hablando");
    let falsa = b.encender(Manera::default());
    b.s.mensajes
        .push(Mensaje::nuevo(Rol::Usuario, "ponlo en la tele del salón"));
    b.s.mensajes.push(Mensaje::nuevo(Rol::Usuario, "sí"));
    dicho_al_asistente(&mut b.s);
    let pedida = b.s.tele_dicha.take();
    assert!(
        pedida
            .as_deref()
            .is_some_and(|p| p.contains("tele del salón"))
    );
    b.s.viendo.as_mut().expect("abierto").pedida = pedida;
    abrir_panel_tele(&mut b.s);
    b.hasta(alli);
    assert!(falsa.mirar(|d| d.ha_hecho("LOAD")));
}

#[test]
fn la_musica_tambien_y_en_un_altavoz_no_se_ofrece_un_video() {
    let mut b = Banco::nuevo("musica", "Tema.mp3", vec![pista(Tipo::Audio, "mp3")]);
    let falsa = b.encender(Manera::default());
    b.elegir();
    b.hasta(alli);
    falsa.mirar(|d| {
        assert!(d.puestas[0].contains("audio/mpeg"));
        assert_eq!(d.pedidas[0].1, 200);
    });
    let mut b = Banco::pelicula("altavoz");
    abrir_panel_tele(&mut b.s);
    let numero = b.v().busca.as_ref().expect("lista").numero;
    let altavoz = Tele::de_muestra("x", "Cocina", "Nest Mini", Clase::Altavoz);
    let h = Hallazgo {
        teles: vec![altavoz],
        ..Hallazgo::default()
    };
    recibir_teles(&mut b.s, numero, h);
    assert!(
        b.v()
            .busca
            .as_ref()
            .expect("lista")
            .hallazgo
            .teles
            .is_empty()
    );
}

#[test]
fn lo_que_ya_ha_acabado_se_ve_alli_desde_el_principio() {
    let mut b = Banco::pelicula("acabado");
    let falsa = b.encender(Manera::default());
    let v = b.s.viendo.as_mut().expect("abierto");
    (v.tiempo, v.acabado) = (3_600.0, true);
    b.elegir();
    b.hasta(alli);
    assert!(b.v().ahora() < 10.0 && !b.v().acabado);
    assert!(falsa.mirar(|d| d.en_marcha));
}

#[test]
fn lo_de_adultos_no_dice_como_se_llama_en_la_tele() {
    for adulta in [false, true] {
        let mut b = Banco::pelicula(if adulta { "adulta" } else { "corriente" });
        if adulta {
            crate::continuar::marcar_adulta(&mut b.s, "aa");
        }
        let falsa = b.encender(Manera::default());
        b.elegir();
        b.hasta(alli);
        let dice = falsa.mirar(|d| d.puestas[0].clone());
        assert_eq!(dice.contains("Película"), !adulta, "{dice}");
    }
}

#[test]
fn cerrar_la_lista_sin_elegir_no_toca_nada() {
    let mut b = Banco::pelicula("cerrar");
    let falsa = b.encender(Manera::default());
    abrir_panel_tele(&mut b.s);
    super::super::cerrar_panel_tele(&mut b.s);
    let v = b.v();
    assert!(v.busca.is_none() && v.tele.is_none() && !v.pausa && !v.panel_tele);
    assert!(falsa.mirar(|d| d.ordenes.is_empty()));
}

#[test]
fn el_capitulo_siguiente_sigue_en_la_misma_tele() {
    use undaload_engines::detalle::Archivo;
    let mut b = Banco::pelicula("siguiente");
    let falsa = b.encender(Manera::default());
    b.elegir();
    b.hasta(alli);
    let archivo = |indice, nombre: &str| Archivo {
        indice,
        ruta: b.base.join(nombre),
        tamano: 10,
        bajado: 10,
        elegido: true,
        prioritario: false,
        recuperable: None,
    };
    let archivos = vec![
        archivo(0, "Serie.S01E01.mp4"),
        archivo(1, "Serie.S01E02.mp4"),
    ];
    let v = b.s.viendo.as_mut().expect("abierto");
    v.siguiente = super::super::seguir::siguiente_de(0, &archivos);
    v.archivos = archivos;
    super::super::ver_siguiente(&mut b.s);
    assert_eq!(b.v().indice, 1);
    b.hasta(|s| s.viendo.as_ref().is_some_and(|v| v.material.is_some()));
    let numero = b.v().numero;
    let pistas = vec![pista(Tipo::Imagen, "h264"), pista(Tipo::Audio, "aac")];
    let suceso = undaload_reproductor::Suceso::Pistas(pistas);
    super::super::recibir_suceso(&mut b.s, numero, suceso);
    assert!(b.v().busca.is_none(), "no se vuelve a preguntar dónde");
    b.hasta(alli);
    assert_eq!(falsa.mirar(|d| d.puestas.len()), 2);
}

/// La app entera con lo del banco puesto, para llegar a la tele con sus botones.
struct EnVentana(Runtime<State>);

impl EnVentana {
    fn con(b: &mut Banco) -> Self {
        let mut rt = crate::app_aislada().headless_runtime((1120.0, 740.0), Env::default());
        rt.state = std::mem::take(&mut b.s);
        rt.frame(0.02);
        Self(rt)
    }

    fn hasta(&mut self, que: impl Fn(&State) -> bool) {
        let limite = Instant::now() + Duration::from_secs(30);
        while !que(&self.0.state) {
            assert!(
                Instant::now() < limite,
                "no llega: {:?}",
                self.0.state.viendo.as_ref().map(|v| &v.tele)
            );
            self.0.frame(0.02);
            std::thread::sleep(Duration::from_millis(10));
        }
        self.0.frame(0.02);
    }

    fn pulsar(&mut self, clave: &str) {
        assert!(self.hay(clave), "no está «{clave}»");
        self.0.click(clave);
        self.0.frame(0.02);
    }

    fn hay(&self, clave: &str) -> bool {
        let se_ve = |e: &rune::ElementInfo| !e.exiting && e.key.as_deref() == Some(clave);
        self.0.elements().iter().any(se_ve)
    }

    /// Con su botón, a la primera tele de la lista.
    fn a_la_tele(&mut self) {
        self.pulsar("boton-tele");
        let halladas = |s: &State| {
            let b = s.viendo.as_ref()?.busca.as_ref()?;
            Some(b.hallazgo.teles.first()?.id.clone())
        };
        self.hasta(|s| halladas(s).is_some());
        let id = halladas(&self.0.state).expect("la del banco");
        self.pulsar(&format!("tele-{id}"));
        self.hasta(alli);
    }
}

/// Lo que se ve en la tele no se corta por mirar otra cosa: queda en la barra de abajo, y desde ella se pausa, se vuelve y
/// se deja de ver.
#[test]
fn lo_de_la_tele_sigue_al_cambiar_de_seccion() {
    use crate::reproduccion::en_la_ventana;
    let mut b = Banco::pelicula("secciones");
    let falsa = b.encender(Manera::default());
    let mut v = EnVentana::con(&mut b);
    v.a_la_tele();
    assert!(en_la_ventana(&v.0.state).is_some() && !v.hay("barra-tele"));
    for pantalla in [
        Pantalla::Biblioteca,
        Pantalla::Ajustes,
        Pantalla::Descargas,
        Pantalla::Compartir,
        Pantalla::Fuentes,
        Pantalla::Asistente,
        Pantalla::Buscar,
    ] {
        v.0.update(move |s, _| s.ir_a(pantalla));
        v.0.frame(0.02);
        assert!(alli(&v.0.state), "{pantalla:?}: se ha cortado");
        assert!(en_la_ventana(&v.0.state).is_none(), "{pantalla:?}: tapa");
        assert!(v.hay("barra-tele"), "{pantalla:?}: no queda a la vista");
    }
    assert!(falsa.mirar(|d| d.en_marcha && !d.ha_hecho("STOP")));
    v.pulsar("pausa-tele");
    v.hasta(|_| falsa.mirar(|d| !d.en_marcha));
    v.hasta(|s| s.viendo.as_ref().is_some_and(|v| v.pausa));
    v.pulsar("pausa-tele");
    v.hasta(|_| falsa.mirar(|d| d.en_marcha));
    v.pulsar("abrir-tele");
    assert!(en_la_ventana(&v.0.state).is_some_and(Viendo::en_la_tele));
    assert!(!v.hay("barra-tele"));
    v.0.update(|s, _| s.ir_a(Pantalla::Biblioteca));
    v.0.frame(0.02);
    v.pulsar("cerrar-tele");
    assert!(v.0.state.viendo.is_none() && !v.hay("barra-tele"));
    v.hasta(|_| falsa.mirar(|d| d.ha_hecho("STOP")));
}

/// Si la tele se apaga mientras se mira otra cosa, no salta el reproductor encima: lo cuenta la barra, y desde ella se ve.
#[test]
fn si_se_apaga_con_la_barra_lo_cuenta_ella() {
    use crate::reproduccion::en_la_ventana;
    let mut b = Banco::pelicula("barra-apagada");
    let falsa = b.encender(Manera {
        se_apaga: Some(2_000),
        ..Manera::default()
    });
    let mut v = EnVentana::con(&mut b);
    v.a_la_tele();
    v.0.update(|s, _| s.ir_a(Pantalla::Biblioteca));
    v.hasta(|s| s.viendo.as_ref().is_some_and(|v| v.corte.is_some()));
    assert!(en_la_ventana(&v.0.state).is_none() && v.hay("barra-tele"));
    let dice = |t: &str| {
        let hay = v.0.elements();
        hay.iter()
            .any(|e| e.text.as_deref().is_some_and(|x| x.contains(t)))
    };
    assert!(dice("ha dejado de contestar"));
    // Aquí no hay imagen: para seguir hay que verlo.
    assert!(!v.hay("pausa-tele"));
    v.pulsar("abrir-tele");
    assert!(en_la_ventana(&v.0.state).is_some_and(|v| v.corte.is_some()));
    v.0.update(|s, _| cerrar(s));
    drop(falsa);
}
