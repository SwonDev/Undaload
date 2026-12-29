//! Con interfaces de mentira: de este Mac no se mira ni se toca nada.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Instant;

use undaload_navega::dicho::Por;

use super::*;
use crate::conexion;

/// Un Mac con las VPN que se le digan.
#[derive(Default)]
pub(crate) struct DeMentira(Mutex<Option<Vec<Tunel>>>);

impl DeMentira {
    pub(crate) fn con(hay: Vec<Tunel>) -> Arc<Self> {
        Arc::new(Self(Mutex::new(Some(hay))))
    }

    fn poner(&self, hay: Option<Vec<Tunel>>) {
        *self.0.lock().expect("mentira") = hay;
    }
}

impl Mirador for DeMentira {
    fn hay(&self) -> Option<Vec<Tunel>> {
        self.0.lock().expect("mentira").clone()
    }

    fn direccion(&self, interfaz: &str) -> Option<Ipv4Addr> {
        let hay = self.0.lock().expect("mentira");
        hay.iter().flatten().find(|t| t.interfaz == interfaz)?.ip
    }
}

fn una(interfaz: &str, nombre: &str) -> Tunel {
    de_muestra(interfaz, nombre)
}

fn sin_sena(interfaz: &str) -> Tunel {
    Tunel {
        ip: Some([10, 9, 0, 1].into()),
        ..interfaz.into()
    }
}

fn con_programa(interfaz: &str, sena: &str) -> Tunel {
    Tunel {
        nombre: Some("Tunnelblick".into()),
        sena: Some(sena.into()),
        ..sin_sena(interfaz)
    }
}

fn elegida(t: &Tunel) -> Preferencias {
    let mut p = Preferencias::default();
    poner(&mut p, t);
    p
}

/// La app con sus motores y datos en una carpeta aparte.
struct Banco {
    base: PathBuf,
    s: State,
    mac: Arc<DeMentira>,
}

impl Banco {
    fn nuevo(nombre: &str, hay: Vec<Tunel>) -> Self {
        let base =
            std::env::temp_dir().join(format!("undaload-vpn-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let mac = DeMentira::con(hay);
        let entorno = runtime::Entorno::en(&base.join("datos"), &base.join("bajadas"));
        let mut s = State {
            entorno: entorno.expect("entorno"),
            ..State::default()
        };
        s.entorno.mirador = Some(mac.clone());
        s.preferencias.ed2k = false;
        let mut banco = Self { base, s, mac };
        mirar(&mut banco.s);
        banco.asentar();
        banco
    }

    /// Atiende lo que llega hasta que no queda nada por mirar.
    fn asentar(&mut self) {
        let limite = Instant::now() + Duration::from_secs(20);
        loop {
            runtime::poll(&mut self.s, 0.0, &mut rune::Tx::default());
            if !self.s.la_vpn.mirando {
                return;
            }
            assert!(Instant::now() < limite, "no contesta");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn hay(&mut self, hay: Vec<Tunel>) {
        self.mac.poner(Some(hay));
        movida(&mut self.s);
    }

    /// Todo lo que sale va por `interfaz`, y por ninguna otra.
    fn todo_por(&self, interfaz: &str) {
        let s = &self.s;
        let suya = Some(interfaz);
        assert_eq!(s.preferencias.interfaz, interfaz);
        let motores = s.entorno.motores();
        // Los torrents, con su DHT y sus rastreadores.
        assert_eq!(motores.interfaz_vpn().as_deref(), suya, "torrents");
        // Las directas y todo lo que no es torrent.
        assert_eq!(motores.salida_de_la_app().as_deref(), suya, "directas");
        // Las búsquedas, las imágenes, los nombres de las webs y lo que la app baja para sí.
        assert_eq!(s.entorno.salida.interfaz().as_deref(), suya, "búsquedas");
        assert_eq!(
            crate::navegador::puente::por_donde(s),
            Ok(Por::Vpn(interfaz.to_owned())),
            "navegador"
        );
        // eD2k no sabe ir por una: con ella, esté o no, parado.
        assert!(s.preferencias.sale_por_algo() && s.amule.is_none(), "eD2k");
        let video = motores.agregar_video(
            "https://www.youtube.com/watch?v=x",
            None,
            Default::default(),
            &Default::default(),
            None,
            None,
        );
        assert!(video.is_err(), "los vídeos tampoco");
    }
}

impl Drop for Banco {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

#[test]
fn si_vuelve_con_otro_numero_se_la_sigue() {
    let mut b = Banco::nuevo("numero", vec![una("utun4", "Casa")]);
    runtime::elegir_red(&mut b.s, Some("utun4".into()));
    b.asentar();
    b.todo_por("utun4");
    // Se corta en cuanto se va, sin esperar a saber qué hay.
    b.hay(Vec::new());
    b.todo_por("«Casa»");
    b.asentar();
    b.todo_por("«Casa»");
    b.hay(vec![una("utun7", "Casa")]);
    b.asentar();
    b.todo_por("utun7");
    assert_eq!(dicha(&b.s.preferencias), "Casa");
}

/// Lo que no se puede publicar roto: que las descargas salgan por otra sin decirlo.
#[test]
fn otra_en_el_mismo_numero_no_se_usa_y_se_dice() {
    let mut b = Banco::nuevo("otra", vec![una("utun4", "Casa")]);
    runtime::elegir_red(&mut b.s, Some("utun4".into()));
    b.asentar();
    // Tan deprisa que nadie ha visto irse a la primera, y hasta con su misma dirección.
    b.hay(vec![una("utun4", "Trabajo")]);
    b.asentar();
    b.todo_por("«Casa»");
    let dice = conexion::de(&b.s);
    assert!(
        dice.causa.contains("«Casa» no está conectada"),
        "{}",
        dice.causa
    );
    // Con otra dirección se corta sin esperar a saber cuál es.
    let mut b = Banco::nuevo("otra-ip", vec![una("utun4", "Casa")]);
    runtime::elegir_red(&mut b.s, Some("utun4".into()));
    b.asentar();
    let mut trabajo = una("utun4", "Trabajo");
    trabajo.ip = Some([172, 16, 0, 3].into());
    b.hay(vec![trabajo.clone()]);
    b.todo_por("«Casa»");
    b.asentar();
    b.todo_por("«Casa»");
    // La suya vuelve al lado de la otra.
    b.hay(vec![trabajo, una("utun6", "Casa")]);
    b.asentar();
    b.todo_por("utun6");
}

#[test]
fn con_dos_a_la_vez_solo_cuenta_la_elegida() {
    let dos = vec![una("utun4", "Casa"), una("utun5", "Trabajo")];
    let mut b = Banco::nuevo("dos", dos);
    runtime::elegir_red(&mut b.s, Some("utun5".into()));
    b.asentar();
    b.todo_por("utun5");
    // Se intercambian los números.
    b.hay(vec![una("utun5", "Casa"), una("utun4", "Trabajo")]);
    b.asentar();
    b.todo_por("utun4");
    // Se va la otra: a esta no le pasa nada.
    b.hay(vec![una("utun4", "Trabajo")]);
    b.todo_por("utun4");
    b.asentar();
    b.todo_por("utun4");
}

#[test]
fn si_se_le_cambia_el_nombre_sigue_siendo_ella() {
    let mut b = Banco::nuevo("nombre", vec![una("utun4", "Casa")]);
    runtime::elegir_red(&mut b.s, Some("utun4".into()));
    b.asentar();
    let mut otra = una("utun4", "Casa");
    otra.nombre = Some("Madrid".into());
    b.hay(vec![otra.clone()]);
    b.asentar();
    b.todo_por("utun4");
    assert_eq!(dicha(&b.s.preferencias), "Madrid");
    otra.interfaz = "utun9".into();
    b.hay(vec![otra]);
    b.asentar();
    b.todo_por("utun9");
}

/// Que macOS no conteste no es que no haya ninguna, ni que la que está sea la suya.
#[test]
fn si_no_se_puede_saber_no_se_mueve_nada() {
    let mut b = Banco::nuevo("sin-saber", vec![una("utun4", "Casa")]);
    runtime::elegir_red(&mut b.s, Some("utun4".into()));
    b.asentar();
    recibir(&mut b.s, None);
    b.todo_por("utun4");
    b.mac.poner(None);
    movida(&mut b.s);
    b.asentar();
    b.todo_por("«Casa»");
}

#[test]
fn lo_guardado_como_numero_busca_su_vpn_y_si_no_consta_se_pregunta() {
    let casa = || una("utun4", "Casa");
    for (hay, queda) in [
        (vec![casa()], "utun4"),
        // Aún no está conectada: no sale nada, y se espera.
        (vec![], "«utun4»"),
        // No hay manera de saber si era alguna de estas.
        (vec![una("utun5", "Casa")], RED_POR_ELEGIR),
        (vec![casa(), una("utun5", "Trabajo")], RED_POR_ELEGIR),
        (vec![sin_sena("utun4")], RED_POR_ELEGIR),
    ] {
        let mut p = Preferencias {
            interfaz: "utun4".into(),
            ..Preferencias::default()
        };
        al_arrancar(&mut p, &*DeMentira::con(hay.clone()));
        assert_eq!(p.interfaz, queda, "{hay:?}");
        assert_eq!(p.vpn.is_some(), queda == "utun4");
        // Lo que se esperaba, al llegar.
        if queda == "«utun4»" {
            let mut otra = p.clone();
            situar(&mut p, &[casa()]);
            assert_eq!((&*p.interfaz, dicha(&p)), ("utun4", "Casa"));
            situar(&mut otra, &[una("utun5", "Casa")]);
            assert_eq!(otra.interfaz, RED_POR_ELEGIR);
        }
    }
}

#[test]
fn al_abrir_la_app_se_busca_antes_de_que_salga_nada() {
    let abrir = |mut p: Preferencias, hay: Option<Vec<Tunel>>| {
        let mac = DeMentira::default();
        mac.poner(hay);
        al_arrancar(&mut p, &mac);
        p.interfaz
    };
    let casa = || elegida(&una("utun4", "Casa"));
    assert_eq!(abrir(casa(), Some(vec![una("utun8", "Casa")])), "utun8");
    assert_eq!(abrir(casa(), Some(vec![una("utun4", "Trabajo")])), "«Casa»");
    assert_eq!(abrir(casa(), None), "«Casa»", "sin saberlo, nada");
    assert_eq!(
        abrir(Preferencias::default(), None),
        "",
        "sin VPN no se toca"
    );
    // De la que no se pudo reconocer no consta que sea la misma.
    let rara = elegida(&sin_sena("utun4"));
    assert_eq!(abrir(rara, Some(vec![sin_sena("utun4")])), RED_POR_ELEGIR);
}

#[test]
fn a_la_que_no_se_puede_reconocer_se_la_suelta_al_moverse_y_se_pregunta() {
    let mut b = Banco::nuevo("rara", vec![sin_sena("utun4")]);
    runtime::elegir_red(&mut b.s, Some("utun4".into()));
    b.asentar();
    b.todo_por("utun4");
    // Aparece otra cosa y la suya no se ha movido.
    b.hay(vec![sin_sena("utun4"), una("utun5", "Trabajo")]);
    b.asentar();
    b.todo_por("utun4");
    b.hay(Vec::new());
    b.asentar();
    b.todo_por("«utun4»");
    b.hay(vec![sin_sena("utun4")]);
    b.asentar();
    b.todo_por(RED_POR_ELEGIR);
}

/// Tunnelblick, OpenVPN y parecidos: con el mismo programa se entra en la de casa y en la del trabajo.
#[test]
fn el_mismo_programa_con_otra_direccion_se_pregunta() {
    let casa = con_programa("utun4", "programa:/A/Tunnelblick.app@10.8.0.2");
    let trabajo = con_programa("utun5", "programa:/A/Tunnelblick.app@172.16.0.9");
    let mut p = elegida(&casa);
    situar(&mut p, std::slice::from_ref(&trabajo));
    assert_eq!(p.interfaz, RED_POR_ELEGIR);
    let mut p = elegida(&casa);
    situar(&mut p, &[trabajo, casa]);
    assert_eq!(p.interfaz, "utun4");
    // Dos abiertas por el mismo, sin nada que las distinga.
    let iguales = ["utun6", "utun7"].map(|i| con_programa(i, "programa:/A/Otra.app"));
    let mut p = elegida(&con_programa("utun4", "programa:/A/Otra.app"));
    situar(&mut p, &iguales);
    assert_eq!(p.interfaz, RED_POR_ELEGIR);
}

#[test]
fn la_de_una_copia_solo_se_pone_si_esta_aqui() {
    let casa = Elegida::from(&una("utun4", "Casa"));
    for (elegida, hay, queda) in [
        (Some(&casa), vec![una("utun6", "Casa")], "utun6"),
        (Some(&casa), vec![una("utun4", "Trabajo")], RED_POR_ELEGIR),
        (Some(&casa), vec![], RED_POR_ELEGIR),
        (None, vec![una("utun4", "Casa")], "utun4"),
        (None, vec![], RED_POR_ELEGIR),
    ] {
        let mut p = Preferencias::default();
        de_una_copia(&mut p, "utun4", elegida, &hay);
        assert_eq!(p.interfaz, queda, "{elegida:?} {hay:?}");
    }
}

/// Que se propone una es que por ella ya sale el Mac: por otra, elegirla lo dejaría todo parado.
#[test]
fn se_propone_la_unica_por_la_que_sale_el_mac() {
    let dos = vec![una("utun4", "Casa"), una("utun5", "Trabajo")];
    let mut b = Banco::nuevo("propuesta", dos.clone());
    assert_eq!(b.s.la_vpn.propuesta, None);
    b.s.entorno.sale_por = |i| i == "utun5";
    recibir(&mut b.s, Some(dos.clone()));
    assert_eq!(b.s.la_vpn.propuesta.as_deref(), Some("Trabajo"));
    b.s.entorno.sale_por = |_| true;
    recibir(&mut b.s, Some(dos));
    assert_eq!(b.s.la_vpn.propuesta, None, "con dos, no se sabe cuál");
    assert_eq!(b.s.preferencias.interfaz, "", "proponerla no es ponerla");
}

/// Un toque en la lista de Ajustes dejaba la VPN sin más, y las descargas salían en ese momento con la dirección de casa.
#[test]
fn dejarla_se_pregunta_y_dice_que_se_vera() {
    let mut b = Banco::nuevo("dejar", vec![una("utun4", "Casa")]);
    runtime::elegir_red(&mut b.s, Some("utun4".into()));
    b.asentar();
    dejar(&mut b.s);
    b.todo_por("utun4");
    let se_ve = |s: &State| match &s.dialogo {
        Some(Dialogo::SinVpn(que)) => *que,
        _ => panic!("no se pregunta"),
    };
    assert_eq!(se_ve(&b.s), SeVe::LaSuya(None));
    // Con un Intro suelto se queda como está.
    assert_eq!(b.s.foco, Some("seguir-con-vpn"));
    let ip = "203.0.113.9".parse().ok();
    runtime::aplicar(&mut b.s, Evento::SeVeria(ip));
    assert_eq!(se_ve(&b.s), SeVe::LaSuya(ip));
    // Lo que se vea depende de por dónde salga el Mac.
    b.s.dialogo = None;
    b.s.entorno.sale_por = |i| i == "utun4";
    dejar(&mut b.s);
    assert_eq!(se_ve(&b.s), SeVe::LaDeLaVpn);
    b.s.dialogo = None;
    (
        b.s.preferencias.proxy.encendido,
        b.s.preferencias.proxy.torrents,
    ) = (true, true);
    dejar(&mut b.s);
    assert_eq!(se_ve(&b.s), SeVe::LaDelProxy);
    b.s.preferencias.proxy.encendido = false;
    // Caída también se pregunta: ahora no sale nada, y sin ella saldría.
    b.s.dialogo = None;
    b.hay(Vec::new());
    b.asentar();
    dejar(&mut b.s);
    assert_eq!(se_ve(&b.s), SeVe::LaSuya(None));
    b.todo_por("«Casa»");
    // Sin VPN elegida no hay nada que dejar.
    b.s.dialogo = None;
    b.s.preferencias.interfaz = RED_POR_ELEGIR.to_owned();
    dejar(&mut b.s);
    assert!(b.s.dialogo.is_none() && b.s.preferencias.interfaz.is_empty());
}
