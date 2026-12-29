//! Lo que hace el taller con el disco, la base y el Llavero, sin salir a la red.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use rune::credentials::Credentials;
use tokio_util::sync::CancellationToken;
use undaload_compartir::filtro::{Cuidado, Persona};
use undaload_compartir::invitacion::{Quien, Usos};
use undaload_compartir::visita::{Avance, Encargo, Fin};
use undaload_engines::manager::CambioDeSitio;
use undaload_engines::store::carpetas::{Con, Red};

use super::taller::{Eleccion, Foto, Marcha, Piezas, Suya, Taller};
use super::{Abierta, Cuadro, Plazo, Suceso, claves};
use crate::base_rota::EnDisco;
use crate::recorridos::compartir::quien_llega;
use crate::runtime::{Entorno, Evento};
use crate::state::{Dialogo, Pantalla, State};

struct Casa {
    base: PathBuf,
    llavero: Credentials,
    entorno: Entorno,
    taller: Taller,
    /// Solo llega una foto cuando algo cambia: la última sigue valiendo.
    ultima: std::cell::RefCell<Foto>,
}

impl Drop for Casa {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

impl Casa {
    fn nueva(para: &str) -> Self {
        Self::con(para, Entorno::aislado())
    }

    fn con(para: &str, entorno: Entorno) -> Self {
        let base =
            std::env::temp_dir().join(format!("undaload-carpetas-{para}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("suya")).unwrap();
        let base = base.canonicalize().unwrap();
        let llavero = Credentials::memory();
        let taller = Taller::nuevo(Piezas {
            motores: entorno.motores(),
            llavero: llavero.clone(),
            buzon: entorno.buzon(),
            pulso: entorno.pulso(),
            por_repetir: Arc::default(),
            asa: entorno.asa(),
            datos: base.join("datos"),
            persona: Persona::nueva("Ana Núñez", "anunez"),
            con_tor: false,
            donde: undaload_sources::tor_atado::cualquiera(),
        });
        Self {
            base,
            llavero,
            entorno,
            taller,
            ultima: std::cell::RefCell::default(),
        }
    }

    fn poner(&self, r: &str, datos: &[u8]) {
        let ruta = self.base.join("suya").join(r);
        std::fs::create_dir_all(ruta.parent().unwrap()).unwrap();
        std::fs::write(ruta, datos).unwrap();
    }

    fn espera<T>(&self, que: impl Future<Output = T>) -> T {
        self.entorno.asa().block_on(que)
    }

    fn compartir(&self, elegido: Eleccion) -> Result<(i64, Option<(i64, String)>), String> {
        self.espera(async {
            let examen = self
                .taller
                .examinar(self.base.join("suya"), CancellationToken::new())
                .await?;
            self.taller.compartir(&examen, elegido).await
        })
    }

    /// Espera a que la foto diga algo.
    fn hasta(&self, que: &str, vale: impl Fn(&Foto) -> bool) -> Foto {
        let mut ultima = self.ultima.borrow_mut();
        for _ in 0..400 {
            while let Some(evento) = self.entorno.siguiente_evento() {
                if let Evento::Carpetas(foto) = evento {
                    *ultima = *foto;
                }
            }
            if vale(&ultima) {
                return ultima.clone();
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        panic!("no llega a «{que}»: {ultima:?}");
    }
}

fn en_privado() -> Eleccion {
    Eleccion {
        con: Con::Invitados,
        red: Red::LaVpn,
        ed2k: false,
        lo_nuevo: true,
        sin_lugar: true,
    }
}

fn unica(f: &Foto) -> Option<&Suya> {
    match &f.suyas[..] {
        [una] => Some(una),
        _ => None,
    }
}

fn salen(n: usize) -> impl Fn(&Foto) -> bool {
    move |f| unica(f).is_some_and(|c| c.salen == n)
}

#[test]
fn de_principio_a_fin_y_al_quitarla_no_queda_nada() {
    let casa = Casa::nueva("fin");
    casa.poner("a.txt", b"hola");
    casa.poner(".env", b"CLAVE=1");
    let (id, primera) = casa.compartir(en_privado()).unwrap();
    let (invitacion, enlace) = primera.unwrap();
    assert!(enlace.starts_with("undaload:carpeta/"));
    let foto = casa.hasta("un archivo", salen(1));
    let c = unica(&foto).unwrap();
    assert_eq!(
        (c.ficha.nombre.as_str(), c.mirada.0.apartados.cuantos()),
        ("suya", 1)
    );
    assert_eq!(c.invitaciones.len(), 1);
    let store = casa.entorno.motores().store().clone();
    assert!(
        claves::leer(&casa.llavero, id)
            .unwrap()
            .invitacion(invitacion)
            .is_some()
    );

    // Lo nuevo sale solo; lo que se borra deja de salir.
    casa.poner("b.txt", b"nuevo");
    casa.hasta("dos", salen(2));
    std::fs::remove_file(casa.base.join("suya/a.txt")).unwrap();
    casa.hasta("uno otra vez", salen(1));

    // Otra invitación, y se retira: su clave se borra y ya no se puede volver a enseñar.
    let (otra, _) = casa
        .espera(casa.taller.invitar(id, "Marta".into(), None, Usos::Muchos))
        .unwrap();
    casa.espera(casa.taller.retirar(id, otra)).unwrap();
    assert!(casa.espera(casa.taller.enlace(id, otra)).is_err());
    assert_eq!(
        casa.espera(casa.taller.enlace(id, invitacion)).unwrap(),
        enlace
    );

    casa.espera(casa.taller.quitar(id)).unwrap();
    casa.hasta("ninguna", |f| f.suyas.is_empty());
    assert!(
        claves::leer(&casa.llavero, id).is_err(),
        "sus claves se van con ella"
    );
    assert!(store.carpetas().unwrap().is_empty() && store.invitaciones().unwrap().is_empty());
    assert!(casa.base.join("suya/b.txt").exists(), "lo suyo no se toca");
}

#[test]
fn si_quedan_restos_de_tor_no_se_da_por_olvidada() {
    let casa = Casa::nueva("restos");
    casa.poner("a.txt", b"hola");
    let (id, _) = casa.compartir(en_privado()).unwrap();
    let store = casa.entorno.motores().store().clone();
    let apodo = store.carpetas().unwrap()[0].apodo.clone();
    // Una carpeta donde Tor pone un archivo: no se deja borrar como tal.
    let resto = casa
        .base
        .join("datos/carpetas/tor/estado/hss")
        .join(format!("{apodo}.lock"));
    std::fs::create_dir_all(resto.join("x")).unwrap();
    let dice = casa.espera(casa.taller.quitar(id)).unwrap_err();
    assert!(dice.contains("«suya» ya no se comparte"), "{dice}");
    assert!(
        claves::leer(&casa.llavero, id).is_err(),
        "nadie puede entrar"
    );
    let foto = casa.hasta("sigue, y parada", |f| {
        unica(f).is_some_and(|c| c.ficha.parada)
    });
    assert_eq!(unica(&foto).unwrap().ficha.id, id);
    std::fs::remove_dir_all(&resto).unwrap();
    casa.espera(casa.taller.quitar(id)).unwrap();
    casa.hasta("ninguna", |f| f.suyas.is_empty());
}

#[test]
fn si_se_apaga_lo_nuevo_espera_permiso() {
    let casa = Casa::nueva("permiso");
    casa.poner("a.txt", b"1");
    let elegido = Eleccion {
        lo_nuevo: false,
        ..en_privado()
    };
    let (id, _) = casa.compartir(elegido).unwrap();
    casa.hasta("uno", salen(1));
    casa.poner("b.txt", b"2");
    casa.hasta("uno espera", |f| {
        unica(f).is_some_and(|c| c.esperan == 1 && c.salen == 1)
    });
    casa.taller.dejar_salir_lo_de_ahora(id).unwrap();
    casa.hasta("salen los dos", salen(2));
}

#[test]
fn si_la_carpeta_desaparece_se_dice_y_al_volver_sigue() {
    let casa = Casa::nueva("vuelve");
    casa.poner("a.txt", b"1");
    casa.compartir(en_privado()).unwrap();
    casa.hasta("uno", salen(1));
    let marcha = |m: Marcha| move |f: &Foto| unica(f).is_some_and(|c| c.marcha == m);
    std::fs::rename(casa.base.join("suya"), casa.base.join("lejos")).unwrap();
    casa.hasta("no está", marcha(Marcha::NoEsta));
    // Un enlace a otra en su sitio no la sustituye.
    std::os::unix::fs::symlink(casa.base.join("lejos"), casa.base.join("suya")).unwrap();
    std::thread::sleep(Duration::from_secs(5));
    casa.hasta("sigue sin estar", marcha(Marcha::NoEsta));
    std::fs::remove_file(casa.base.join("suya")).unwrap();
    std::fs::rename(casa.base.join("lejos"), casa.base.join("suya")).unwrap();
    casa.hasta("vuelve", marcha(Marcha::Anunciando));
}

#[test]
fn con_cualquiera_y_sin_vpn_no_sale_nada() {
    let casa = Casa::nueva("sinvpn");
    casa.poner("a.txt", b"1");
    let elegido = Eleccion {
        con: Con::Cualquiera,
        red: Red::Vpn("utun-que-no-hay".into()),
        ..en_privado()
    };
    let (_, primera) = casa.compartir(elegido).unwrap();
    assert!(primera.is_none(), "sin invitaciones");
    // Este entorno no tiene sesión de torrents: lo que se mira es que no se va por otro lado.
    let foto = casa.hasta("no sale", |f| {
        unica(f).is_some_and(|c| matches!(c.marcha, Marcha::SinVpn | Marcha::Fallo(_)))
    });
    assert!(unica(&foto).unwrap().torrents.is_empty());
}

/// Con los torrents por el proxy nadie puede llegar: se dice así, y no como si se hubiera caído una VPN.
#[test]
fn con_los_torrents_por_el_proxy_se_dice_por_que_no_sale() {
    let casa = Casa::nueva("porproxy");
    casa.poner("a.txt", b"1");
    let por = Some("proxy-de-la-app-de-prueba".to_owned());
    casa.entorno.motores().fijar_red(por.clone(), por);
    let elegido = Eleccion {
        con: Con::Cualquiera,
        red: Red::Normal,
        ..en_privado()
    };
    casa.compartir(elegido).unwrap();
    let foto = casa.hasta("se dice", |f| {
        unica(f)
            .is_some_and(|c| matches!(&c.marcha, Marcha::Fallo(m) if m.contains("por el proxy")))
    });
    assert!(unica(&foto).unwrap().torrents.is_empty());
}

#[test]
fn lo_que_se_adelanta_y_no_puede_ser_se_corrige() {
    let casa = Casa::nueva("repetir");
    casa.poner("a.txt", b"1");
    casa.compartir(en_privado()).unwrap();
    casa.hasta("un archivo", salen(1));
    // La pantalla ya ha puesto otra cosa por su cuenta; nada ha cambiado aquí.
    *casa.ultima.borrow_mut() = Foto::default();
    casa.taller.repetir();
    casa.hasta("lo de antes", salen(1));
}

#[test]
fn dos_que_se_cruzan_no_se_comparten() {
    let casa = Casa::nueva("cruce");
    casa.poner("dentro/a.txt", b"1");
    casa.compartir(en_privado()).unwrap();
    let otra = casa.compartir(en_privado()).unwrap_err();
    assert!(otra.contains("ya se comparte"), "{otra}");
    let fin = casa.espera(async {
        let examen = casa
            .taller
            .examinar(casa.base.join("suya/dentro"), CancellationToken::new())
            .await?;
        casa.taller.compartir(&examen, en_privado()).await
    });
    assert!(fin.unwrap_err().contains("Se cruza"));
}

fn con_cuadro(c: Cuadro) -> State {
    State {
        dialogo: Some(Dialogo::Carpetas(c)),
        ..State::default()
    }
}

fn examinada(casa: &Casa, cuidado: Cuidado, elegido: Eleccion) -> Cuadro {
    let mut examen = casa
        .espera(
            casa.taller
                .examinar(casa.base.join("suya"), CancellationToken::new()),
        )
        .unwrap();
    examen.cuidado = cuidado;
    Cuadro::Elegir {
        examen: Box::new(examen),
        elegido,
        seguro: false,
        a_la_vista: false,
        ver_apartados: false,
        haciendo: false,
    }
}

#[test]
fn no_se_comparte_sin_decir_que_si_a_lo_delicado() {
    let casa = Casa::nueva("falta");
    let vacia = examinada(&casa, Cuidado::Ninguno, en_privado());
    assert!(super::que_falta(&vacia).unwrap().contains("nada"));
    casa.poner("a.txt", b"1");
    assert_eq!(
        super::que_falta(&examinada(&casa, Cuidado::Ninguno, en_privado())),
        None
    );
    let entera = examinada(
        &casa,
        Cuidado::DeTodo("Es tu Escritorio entero"),
        en_privado(),
    );
    assert!(super::que_falta(&entera).is_some());
    let publica = Eleccion {
        con: Con::Cualquiera,
        ..en_privado()
    };
    assert_eq!(
        super::que_falta(&examinada(&casa, Cuidado::Ninguno, publica.clone())),
        None
    );
    let normal = Eleccion {
        red: Red::Normal,
        ..publica
    };
    assert!(
        super::que_falta(&examinada(&casa, Cuidado::Ninguno, normal))
            .unwrap()
            .contains("dirección")
    );
    // Y pulsar igualmente no hace nada.
    let mut s = con_cuadro(entera);
    super::compartir(&mut s);
    assert!(matches!(
        &s.dialogo,
        Some(Dialogo::Carpetas(Cuadro::Elegir {
            haciendo: false,
            ..
        }))
    ));
}

#[test]
fn una_invitacion_abierta_o_pegada_pregunta_antes_de_conectar() {
    let enlace = undaload_compartir::invitacion::Invitacion::nueva(
        [1; 32],
        undaload_compartir::invitacion::Secreto([2; 32]),
    )
    .enlace();
    for abrir in [
        crate::runtime::abrir_enlace as fn(&mut State, &str),
        crate::runtime::pegar,
        crate::runtime::pegar_pedido,
    ] {
        let mut s = State::default();
        abrir(&mut s, &enlace);
        let Some(Dialogo::Carpetas(Cuadro::Abrir {
            texto, haciendo, ..
        })) = &s.dialogo
        else {
            panic!("{:?}", s.dialogo);
        };
        assert!(texto.text == enlace && !haciendo);
        assert!(s.carpetas.vacia());
    }
    let mut s = State::default();
    super::abrir_invitacion(&mut s, &enlace[..40]);
    super::entrar(&mut s);
    let Some(Dialogo::Carpetas(Cuadro::Abrir {
        fallo, haciendo, ..
    })) = &s.dialogo
    else {
        panic!("sigue abierto");
    };
    assert!(fallo.is_some() && !haciendo);
}

#[test]
fn compartir_una_carpeta_desde_donde_sea_va_a_lo_privado() {
    let casa = Casa::nueva("desde");
    casa.poner("a.txt", b"1");
    let ruta = casa.base.join("suya");
    for abrir in [
        (|s, r| crate::runtime::recibir_para_compartir(s, &[r])) as fn(&mut State, PathBuf),
        (|s, r| crate::servicios::compartir(s, &[r])) as fn(&mut State, PathBuf),
    ] {
        let mut s = State::default();
        s.carpetas.taller = Some(casa.taller.clone());
        abrir(&mut s, ruta.clone());
        assert!(
            matches!(&s.dialogo, Some(Dialogo::Carpetas(Cuadro::Mirando(r))) if *r == ruta),
            "{:?}",
            s.dialogo
        );
        let examen = casa.espera(casa.taller.examinar(ruta.clone(), CancellationToken::new()));
        super::recibir(&mut s, Suceso::Examinada(1, examen.map(Box::new)));
        let Some(Dialogo::Carpetas(Cuadro::Elegir { elegido, .. })) = &s.dialogo else {
            panic!("{:?}", s.dialogo);
        };
        assert_eq!((elegido.con, elegido.sin_lugar), (Con::Invitados, true));
    }
    // Lo que se miró para un cuadro ya cerrado no abre nada.
    let mut s = State::default();
    let examen = casa.espera(casa.taller.examinar(ruta, CancellationToken::new()));
    super::recibir(&mut s, Suceso::Examinada(0, examen.map(Box::new)));
    assert!(s.dialogo.is_none());
}

#[test]
fn al_compartirla_se_abre_su_invitacion() {
    let casa = Casa::nueva("abre");
    casa.poner("a.txt", b"1");
    let mut c = examinada(&casa, Cuidado::Ninguno, en_privado());
    if let Cuadro::Elegir { haciendo, .. } = &mut c {
        *haciendo = true;
    }
    let mut s = con_cuadro(c);
    super::recibir(
        &mut s,
        Suceso::Compartida(Ok((4, Some((9, "undaload:carpeta/x".into()))))),
    );
    assert_eq!(s.undine.hecho(crate::vista::undine::Cosa::Compartido), 1);
    assert_eq!(
        (s.pantalla, s.carpetas.abierta),
        (Pantalla::Compartir, Some(Abierta::Suya(4)))
    );
    assert!(
        s.carpetas.invitados_delante,
        "nace con su primera invitación"
    );
    assert!(matches!(
        &s.dialogo,
        Some(Dialogo::Carpetas(Cuadro::Invitacion { invitacion: 9, .. }))
    ));
    // Si la carpeta abierta deja de estar, su ficha se cierra.
    super::recibir_foto(&mut s, Foto::default());
    assert_eq!(s.carpetas.abierta, None);
    assert_eq!(Plazo::Siempre.hasta(), None);
    assert!(Plazo::default().hasta() > Some(undaload_compartir::invitacion::ahora()));
}

#[test]
fn un_archivo_para_una_persona_no_ensena_nada_de_su_carpeta() {
    let casa = Casa::nueva("mandar");
    casa.poner("foto de Ana Núñez.jpg", b"foto");
    casa.poner("nomina.pdf", b"privada");
    casa.poner(".env", b"CLAVE=1");
    let mandar = |r: &str| {
        let ruta = casa.base.join("suya").join(r);
        casa.espera(
            casa.taller
                .mandar(ruta, "Nuria".into(), Some(u64::MAX >> 1)),
        )
    };
    let (id, invitacion, enlace) = mandar("foto de Ana Núñez.jpg").unwrap();
    assert!(enlace.starts_with("undaload:carpeta/"));
    let foto = casa.hasta("solo ese", salen(1));
    let c = unica(&foto).unwrap();
    assert_eq!(c.ficha.solo.as_deref(), Some("foto de Ana Núñez.jpg"));
    assert_eq!(c.mirada.0.apartados.cuantos(), 0, "ni se cuenta lo demás");
    assert!(!c.ficha.nombre.contains("Ana"), "{}", c.ficha.nombre);
    assert_eq!(c.invitaciones[0].0.usos, Usos::Uno(None));
    // Ni una clave, ni una carpeta, ni lo que no está.
    std::fs::create_dir_all(casa.base.join("suya/dentro")).unwrap();
    for no in [".env", "dentro", "no-esta.txt"] {
        assert!(mandar(no).is_err(), "{no}");
    }
    // La carpeta entera se puede compartir aparte, y otro archivo también se puede mandar.
    assert!(mandar("nomina.pdf").is_ok() && casa.compartir(en_privado()).is_ok());
    casa.espera(casa.taller.retirar(id, invitacion)).unwrap();
    assert!(casa.espera(casa.taller.enlace(id, invitacion)).is_err());
}

/// La app la lleva a otro sitio, como desde la Biblioteca o el Finder de dentro.
fn llevar(casa: &Casa, de: &str, carpeta: &str, nombre: &str) {
    let cambio = CambioDeSitio {
        de: casa.base.join(de),
        carpeta: casa.base.join(carpeta),
        nombre: nombre.into(),
    };
    let motores = casa.entorno.motores();
    casa.espera(motores.cambiar_de_sitio("Mover", vec![cambio], |_, _| {}))
        .unwrap();
}

/// Lo que baja quien tiene el enlace, por una sola conexión.
fn bajar(casa: &Casa, enlace: &str, avance: &Arc<Avance>) -> impl Future<Output = Fin> + use<> {
    let (visita, otra) = (quien_llega(enlace), casa.base.join("otra"));
    let avance = Arc::clone(avance);
    async move {
        let hay = visita.mirar().await.expect("entra");
        let encargo = Encargo {
            archivos: hay.archivos,
            destino: otra.join("recibe"),
            apuntes: otra.join("apuntes"),
            carriles: 1,
            ritmo: Arc::default(),
            corte: CancellationToken::new(),
            avance,
            al_llegar: Arc::new(|_| Ok(())),
        };
        let bajando = tokio::time::timeout(Duration::from_secs(60), visita.bajar(encargo));
        bajando.await.expect("a tiempo").expect("baja")
    }
}

fn se_ofrece(f: &Foto) -> bool {
    unica(f).is_some_and(|c| c.marcha == Marcha::Anunciando)
}

#[test]
fn al_moverla_quien_esta_dentro_ni_se_entera() {
    let casa = Casa::nueva("mueve");
    let grande: Vec<u8> = (0..12_000_000_u32).map(|n| (n / 5) as u8).collect();
    casa.poner("a/peli.bin", &grande);
    casa.poner("b.txt", b"hola");
    let (_, primera) = casa.compartir(en_privado()).unwrap();
    let enlace = primera.unwrap().1;
    casa.hasta("se ofrece", se_ofrece);
    let ritmo = casa.entorno.motores().ritmo_de_subida();
    ritmo.fijar(std::num::NonZeroU32::new(8 << 20));
    let avance = Arc::new(Avance::default());
    let bajando = casa.entorno.asa().spawn(bajar(&casa, &enlace, &avance));
    while avance.bytes.load(Ordering::Relaxed) == 0 {
        std::thread::sleep(Duration::from_millis(5));
    }
    // Dos veces, y la segunda con otro nombre.
    llevar(&casa, "suya", "alli", "suya");
    llevar(&casa, "alli/suya", "alli/dentro", "Verano");
    assert!(avance.bytes.load(Ordering::Relaxed) < 12_000_000, "a mitad");
    ritmo.fijar(None);
    let fin = casa.espera(bajando).unwrap();
    assert_eq!((fin.llegados.len(), fin.cambiados), (2, vec![]));
    let llegada = std::fs::read(casa.base.join("otra/recibe/a/peli.bin")).unwrap();
    assert!(llegada == grande);
    assert!(!casa.base.join("suya").exists());

    // Y se sigue mirando donde está ahora.
    std::fs::write(casa.base.join("alli/dentro/Verano/c.txt"), b"nuevo").unwrap();
    let foto = casa.hasta("sale lo nuevo", salen(3));
    let ficha = &unica(&foto).unwrap().ficha;
    assert_eq!(ficha.ruta, casa.base.join("alli/dentro/Verano"));
    assert_eq!(ficha.nombre, "suya", "para los demás se llama igual");
}

/// Se movió desde fuera y se dejó de dar. Al decir dónde está vuelve sola, con el enlace de siempre.
#[test]
fn la_que_no_se_encontraba_vuelve_sola_al_decir_donde_esta() {
    let casa = Casa::nueva("buscada");
    casa.poner("a.txt", b"hola");
    let (_, primera) = casa.compartir(en_privado()).unwrap();
    let enlace = primera.unwrap().1;
    casa.hasta("se ofrece", se_ofrece);
    let (vieja, nueva) = (casa.base.join("suya"), casa.base.join("lejos/suya"));
    std::fs::create_dir_all(casa.base.join("lejos")).unwrap();
    std::fs::rename(&vieja, &nueva).unwrap();
    casa.hasta("no está", |f| {
        unica(f).is_some_and(|c| c.marcha == Marcha::NoEsta)
    });
    casa.entorno
        .motores()
        .pasar_carpeta(&vieja, &nueva)
        .unwrap();
    casa.hasta("vuelve", se_ofrece);
    let fin = casa.espera(bajar(&casa, &enlace, &Arc::default()));
    assert_eq!((fin.llegados.len(), fin.cambiados), (1, vec![]));
}

/// Un archivo suelto, con otro nombre y en otra carpeta.
#[test]
fn un_archivo_mandado_sigue_saliendo_donde_este() {
    let casa = Casa::nueva("suelto-mueve");
    casa.poner("a.txt", b"hola");
    casa.poner("otro.txt", b"no sale");
    let mandado = casa
        .taller
        .mandar(casa.base.join("suya/a.txt"), "Marta".into(), None);
    let (_, _, enlace) = casa.espera(mandado).unwrap();
    casa.hasta("se ofrece", se_ofrece);
    llevar(&casa, "suya/a.txt", "alli", "b.txt");
    casa.hasta("sale donde está", |f| {
        let suya = unica(f).filter(|_| se_ofrece(f));
        suya.is_some_and(|c| {
            c.ficha.solo.as_deref() == Some("b.txt")
                && c.mirada.0.salen.iter().any(|v| v.real == "b.txt")
        })
    });
    let fin = casa.espera(bajar(&casa, &enlace, &Arc::default()));
    assert_eq!((fin.llegados.len(), fin.cambiados), (1, vec![]));
}

/// Era de un solo uso y ya es de alguien. Si no consta, al abrir otra vez la app la podría coger cualquiera.
#[test]
fn si_no_se_puede_guardar_de_quien_es_una_de_un_solo_uso_se_vuelve_a_intentar() {
    let datos = EnDisco::nuevo("invitacion-sin-apuntar");
    let casa = Casa::con("sin-apuntar", datos.entorno());
    casa.poner("a.txt", b"hola");
    let mandado = casa
        .taller
        .mandar(casa.base.join("suya/a.txt"), "Marta".into(), None);
    let (_, _, enlace) = casa.espera(mandado).unwrap();
    casa.hasta("se ofrece", se_ofrece);
    datos.sin_dejar("UPDATE ON carpetas_invitacion");
    let fin = casa.espera(bajar(&casa, &enlace, &Arc::default()));
    assert_eq!(fin.llegados.len(), 1);
    casa.hasta("se ve que se lo lleva", |f| {
        unica(f).is_some_and(|c| c.sube > 0)
    });
    let suya = || {
        let motores = casa.entorno.motores();
        motores.store().invitaciones().unwrap().remove(0)
    };
    assert_eq!((suya().usos, suya().bytes), (Usos::Uno(None), 0));
    datos.dejar();
    for _ in 0..200 {
        if suya().bytes > 0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let i = suya();
    assert_eq!((i.usos, i.enteros), (Usos::Uno(Some(Quien::default())), 1));
    assert!(i.bytes >= 4 && i.visto.is_some(), "{i:?}");
}

/// Al elegirla se miró dónde estaba. Si acaba en un sitio que no se comparte nunca, deja de salir y se dice.
#[test]
fn si_acaba_donde_no_se_comparte_deja_de_salir() {
    let casa = Casa::nueva("oculta");
    casa.poner("a.txt", b"hola");
    casa.compartir(en_privado()).unwrap();
    casa.hasta("se ofrece", se_ofrece);
    llevar(&casa, "suya", ".ssh", "suya");
    casa.hasta("se dice", |f| {
        unica(f).is_some_and(
            |c| matches!(&c.marcha, Marcha::Fallo(m) if m.starts_with("Donde está ahora")),
        )
    });
    llevar(&casa, ".ssh/suya", "alli", "suya");
    casa.hasta("y al sacarla de allí, vuelve", se_ofrece);
}

/// Una carpeta sale por la VPN que se le dijo, tenga el número que tenga, y por ninguna otra.
#[test]
fn una_carpeta_reconoce_su_vpn_aunque_cambie_de_numero() {
    use super::taller::{por_cual, sena_de};
    let casa = |i| crate::la_vpn::de_muestra(i, "Casa");
    let otra = |i| crate::la_vpn::de_muestra(i, "Trabajo");
    let suya = Red::Vpn(sena_de(&casa("utun4")));
    let sale = |red: &Red, hay| por_cual(red, hay).map(|t| t.interfaz);
    assert_eq!(
        sale(&suya, vec![casa("utun7"), otra("utun4")]),
        Ok("utun7".into())
    );
    assert_eq!(sale(&suya, vec![otra("utun4")]), Err(Marcha::SinVpn));
    assert_eq!(sale(&suya, vec![]), Err(Marcha::SinVpn));
    // El número suelto de antes no dice cuál es.
    let de_antes = Red::Vpn("utun4".into());
    assert_eq!(
        sale(&de_antes, vec![otra("utun4")]),
        Err(Marcha::ElegirVpn(vec![otra("utun4")]))
    );
    assert_eq!(sale(&Red::LaVpn, vec![otra("utun4")]), Ok("utun4".into()));
    let dos = vec![casa("utun4"), otra("utun5")];
    assert_eq!(sale(&Red::LaVpn, dos.clone()), Err(Marcha::ElegirVpn(dos)));
}
