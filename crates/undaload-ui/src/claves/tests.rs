use rune::credentials::Credentials;
use undaload_navega::dicho::{Orden, Por};

use super::*;
use crate::runtime::Entorno;

const SECRETA: &str = "Pez-Azul-7731";
const SUYA: &str = "https://biblioteca.example";
const ROUTER: Ipv4Addr = Ipv4Addr::new(10, 255, 77, 1);

fn vacio() -> (State, Credentials) {
    let llavero = Credentials::memory();
    let s = State {
        entorno: Entorno::aislado().con_llavero(llavero.clone()),
        ..State::default()
    };
    (s, llavero)
}

/// Lo que haya en el buzón, y lo que tarde un momento en llegar.
fn recoger(s: &mut State, hasta: impl Fn(&State) -> bool) {
    let limite = Instant::now() + Duration::from_secs(20);
    while !hasta(s) {
        assert!(Instant::now() < limite, "no llega");
        crate::runtime::poll(s, 0.0, &mut rune::Tx::default());
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn escribir(s: &mut State, donde: &str, usuario: &str, clave: &str) {
    let Some(Dialogo::Clave(c)) = &mut s.dialogo else {
        panic!("sin cuadro");
    };
    c.donde = TextEdit::new(donde);
    c.usuario = TextEdit::new(usuario);
    c.clave = TextEdit::new(clave).secure();
}

fn en_el_llavero(l: &Credentials, g: &Guardada) -> Option<Credencial> {
    let hay = l.read_account(LLAVERO, &g.en_el_llavero()).expect("abre")?;
    serde_json::from_slice(hay.secret()).ok()
}

#[test]
fn se_guarda_en_el_llavero_una_por_web_y_se_borra_de_los_dos_sitios() {
    let (mut s, llavero) = vacio();
    abrir(&mut s, false);
    escribir(&mut s, "biblioteca.example/entrar?x=1", " ana ", SECRETA);
    guardar(&mut s);
    recoger(&mut s, |s| s.dialogo.is_none());
    let primera = s.preferencias.claves[0].clone();
    assert_eq!(
        primera.para,
        Para::Web {
            origen: SUYA.into()
        }
    );
    let con = en_el_llavero(&llavero, &primera).expect("está");
    assert_eq!((con.usuario.as_str(), con.clave.as_str()), ("ana", SECRETA));
    // En los ajustes solo queda para qué es.
    let ajustes = serde_json::to_string(&s.preferencias).expect("se escriben");
    assert!(ajustes.contains(SUYA) && !ajustes.contains(SECRETA));
    assert!(!ajustes.contains("\"ana\""), "ni quién es");

    abrir(&mut s, false);
    escribir(&mut s, SUYA, "ana", "otra-9");
    guardar(&mut s);
    recoger(&mut s, |s| s.dialogo.is_none());
    assert_eq!(s.preferencias.claves.len(), 1, "una por web");
    let segunda = s.preferencias.claves[0].clone();
    assert_eq!(
        en_el_llavero(&llavero, &segunda).expect("está").clave,
        "otra-9"
    );
    recoger(&mut s, |_| en_el_llavero(&llavero, &primera).is_none());

    quitar(&mut s, &segunda.id);
    assert!(s.preferencias.claves.is_empty());
    recoger(&mut s, |_| en_el_llavero(&llavero, &segunda).is_none());
}

#[test]
fn sin_cifrar_o_vacia_no_se_guarda_y_se_dice() {
    for (donde, clave) in [
        ("http://biblioteca.example", SECRETA),
        ("no es una web", SECRETA),
        ("https://biblioteca.example@malo.example", SECRETA),
        (SUYA, ""),
    ] {
        let (mut s, _) = vacio();
        abrir(&mut s, false);
        escribir(&mut s, donde, "", clave);
        guardar(&mut s);
        let Some(Dialogo::Clave(c)) = &s.dialogo else {
            panic!("se ha cerrado: {donde}");
        };
        assert!(c.fallo.is_some() && !c.guardando, "{donde}");
        let visto = format!("{:?}", c.fallo);
        assert!(!visto.contains(SECRETA), "{visto}");
    }
}

/// La clave de un router es para ese aparato: con la misma dirección en otra wifi, o con Touch ID diciendo que no, no sale.
/// Verla pide siempre permiso, y si no se puede se dice por qué. Que ella diga que no, no hace falta contárselo.
#[test]
fn si_no_se_puede_ver_se_dice() {
    for (dice, avisa) in [
        (Dice::SinForma, Some("comprobar quién eres")),
        (Dice::Es, Some("tu clave del Llavero")),
        (Dice::No, None),
    ] {
        let (mut s, _) = vacio();
        s.preferencias.claves = vec![Guardada {
            id: "r1".into(),
            para: Para::Web {
                origen: SUYA.into(),
            },
        }];
        let llamado = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (sabe, contestado) = (llamado.clone(), dice.clone());
        s.candado.portero = std::sync::Arc::new(move |_, contesta| {
            sabe.store(true, Ordering::Relaxed);
            contesta(contestado.clone());
        });
        ver(&mut s, "r1");
        assert!(llamado.load(Ordering::Relaxed), "sin preguntar");
        let dicho = |s: &State| {
            s.aviso
                .as_ref()
                .map_or_else(String::new, |a| a.texto.clone())
        };
        match avisa {
            Some(que) => recoger(&mut s, |s| dicho(s).contains(que)),
            None => {
                crate::runtime::poll(&mut s, 0.0, &mut rune::Tx::default());
                assert!(dicho(&s).is_empty(), "{}", dicho(&s));
            }
        }
        assert!(s.dialogo.is_none(), "{dice:?}");
    }
}

#[test]
fn la_del_router_solo_se_le_da_a_ese_router_y_con_permiso() {
    for (huella, dice, llega) in [
        ("casa", None, true),
        ("casa", Some(Dice::Es), true),
        ("casa", Some(Dice::No), false),
        ("bar", None, false),
        ("", None, false),
    ] {
        let (mut s, llavero) = vacio();
        let mut ordenes = puente::de_mentira(&mut s, Por::Normal);
        let suya = Guardada {
            id: "r1".into(),
            para: Para::Router {
                ip: ROUTER,
                huella: "casa".into(),
            },
        };
        let con = Credencial {
            usuario: String::new(),
            clave: SECRETA.into(),
        };
        llavero
            .write_account(
                LLAVERO,
                &suya.en_el_llavero(),
                &serde_json::to_vec(&con).expect("se escribe"),
            )
            .expect("se guarda");
        s.preferencias.claves = vec![suya];
        s.preferencias.claves_con_touch = dice.is_some();
        if let Some(dice) = dice.clone() {
            s.candado.portero = std::sync::Arc::new(move |_, contesta| contesta(dice.clone()));
        }
        s.puertos = Some(puente::sin_abrir());
        puente::abrir_router(&mut s);
        puente::en_su_red(&mut s, huella);
        while ordenes.try_recv().is_ok() {}
        para_el_router(&mut s, ROUTER, huella);
        let dada = std::cell::RefCell::new(None);
        let ordenes = std::cell::RefCell::new(ordenes);
        recoger(&mut s, |_| {
            if let Ok(Orden::ClaveRouter(c)) = ordenes.borrow_mut().try_recv() {
                *dada.borrow_mut() = Some(c);
            }
            dada.borrow().is_some()
        });
        let dada = dada.into_inner().flatten().map(|c| c.clave);
        assert_eq!(dada.as_deref() == Some(SECRETA), llega, "{huella} {dice:?}");
    }
}

#[test]
fn la_que_se_dice_vale_para_el_router_y_solo_un_rato() {
    // Como la quita la app antes de que la lea nadie.
    let tapada =
        |t: &str| undaload_brain::claves::apartar(t, false).unwrap_or_else(|| t.to_owned());
    for (dicho, vale) in [
        (
            "La clave del router es Pez-Azul-7731. Ábreme los puertos",
            true,
        ),
        (
            "la clave del router es Pez-Azul-7731, entra y ábrelos",
            true,
        ),
        ("mi clave del router: «Pez-Azul-7731»", true),
        ("La clave de mi correo es Pez-Azul-7731", false),
        (
            "La del router es Pez-Azul-7731 y la otra Pez-Azul-7731",
            false,
        ),
        ("abre los puertos del router", false),
    ] {
        let (mut s, _) = vacio();
        oir(&mut s, dicho, &tapada(dicho));
        let suya = s.claves.la_dicha().map(|c| c.clave.as_str());
        assert_eq!(suya, vale.then_some(SECRETA), "{dicho}");
        assert!(
            !format!("{:?}", s.claves).contains(SECRETA),
            "ni al depurar"
        );
        // Lo siguiente que diga ya es otra cosa.
        oir(&mut s, "¿qué tal?", "¿qué tal?");
        assert!(!s.claves.hay_dicha());
    }
    let dicho = "La clave del router es Pez-Azul-7731";
    let (mut s, _) = vacio();
    s.casa.movil.habla = true;
    oir(&mut s, dicho, &tapada(dicho));
    assert!(!s.claves.hay_dicha(), "desde un móvil, no");
    s.casa.movil.habla = false;
    oir(&mut s, dicho, &tapada(dicho));
    es_para(&mut s, 2);
    olvidar_la_de(&mut s, 1);
    assert!(s.claves.hay_dicha(), "ha acabado otra");
    olvidar_la_de(&mut s, 2);
    assert!(!s.claves.hay_dicha());
}
