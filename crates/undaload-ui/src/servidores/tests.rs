//! Con un servidor de mentira en este Mac: entrar, ver lo suyo junto a lo del Mac y que lo visto conste en los dos.

use std::sync::Arc;

use rune::{Env, Runtime};
use serde_json::json;
use undaload_engines::store::Elemento;

use super::de_mentira::{CONTRASENA, DeMentira, Dialecto, ID, USUARIO, episodio, pelicula};
use super::*;
use crate::biblioteca::{self, Lectura, Sitio, obrero};
use crate::continuar::Que as PorQue;
use crate::descarga::{Que, opciones_de};
use crate::state::Pantalla;

struct Banco {
    rt: Runtime<State>,
    casa: DeMentira,
    base: PathBuf,
}

impl Drop for Banco {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

impl Banco {
    /// Con dos episodios en el servidor y el primero también en el Mac.
    fn nuevo(que: &str) -> Self {
        let casa = DeMentira::nuevo(
            Dialecto::Jellyfin,
            vec![
                pelicula("peli", "Metrópolis", 1927, 900),
                episodio("e1", "Silo", 1, 1, 900),
                episodio("e2", "Silo", 1, 2, 900),
            ],
            vec![7; 900],
        );
        let base = std::env::temp_dir()
            .canonicalize()
            .expect("temporal")
            .join(format!("undaload-ui-servidor-{que}-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("carpeta");
        std::fs::write(base.join("Silo.S01E01.1080p.mkv"), b"uno").expect("vídeo");
        let mut rt = crate::app_aislada().headless_runtime((1120.0, 740.0), Env::default());
        let suya = base.clone();
        rt.update(move |s, _| {
            s.foco = None;
            let raiz = undaload_engines::store::Raiz {
                ruta: suya,
                aviso: None,
            };
            s.entorno
                .motores()
                .store()
                .poner_raiz(&raiz, 1)
                .expect("carpeta");
            s.oceano.en_foco.set(true);
            obrero::empezar(s);
            empezar(s);
            s.pantalla = Pantalla::Biblioteca;
            biblioteca::ir(s, Sitio::Todo);
        });
        let mut b = Self { rt, casa, base };
        b.hasta("lo del Mac", |s| s.biblioteca.fichas.len() == 1);
        b
    }

    fn hasta(&mut self, que: &str, llega: impl Fn(&State) -> bool) {
        let limite = Instant::now() + Duration::from_secs(40);
        loop {
            self.rt.update(|_, tx| tx.request_poll());
            self.rt.frame(0.02);
            if llega(&self.rt.state) {
                return;
            }
            assert!(
                Instant::now() < limite,
                "no llega {que}: {:?} {:?}",
                self.rt.state.aviso,
                self.rt.state.servidores.suyos
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Lo que hace la persona: abre el cuadro, escribe y entra.
    fn entra(&mut self, contrasena: &str) {
        let direccion = self.casa.direccion();
        let contrasena = contrasena.to_owned();
        self.rt.update(move |s, _| {
            anadir(s);
            let e = entrada(s).expect("el cuadro");
            e.direccion = TextEdit::new(&direccion);
            e.usuario = TextEdit::new(USUARIO);
            e.contrasena = TextEdit::new(&contrasena).secure();
            entrar(s);
        });
    }

    fn dentro(que: &str) -> Self {
        let mut b = Self::nuevo(que);
        b.entra(CONTRASENA);
        b.hasta("lo del servidor", |s| s.biblioteca.fichas.len() == 4);
        b
    }

    fn llega_al_servidor(
        &mut self,
        que: &str,
        id: &str,
        vale: impl Fn(&serde_json::Value) -> bool,
    ) {
        let limite = Instant::now() + Duration::from_secs(20);
        while !vale(&self.casa.consta(id)) {
            assert!(Instant::now() < limite, "{que}: {}", self.casa.consta(id));
            self.rt.frame(0.02);
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

fn suya<'a>(s: &'a State, acaba: &str) -> &'a Ficha {
    let mut fichas = s.biblioteca.fichas.iter();
    fichas
        .find(|f| f.de_servidor() && f.e.ruta.to_string_lossy().ends_with(acaba))
        .unwrap_or_else(|| panic!("{acaba}"))
}

#[test]
fn se_entra_y_lo_suyo_sale_junto_a_lo_del_mac() {
    let mut b = Banco::nuevo("entra");
    b.entra("no es esta");
    b.hasta("que no es", |s| {
        matches!(&s.dialogo, Some(Dialogo::Biblioteca(Cuadro::Servidor(e)))
            if e.fallo.is_some() && !e.entrando && e.contrasena.text.is_empty())
    });
    b.rt.update(|s, _| s.dialogo = None);
    b.entra(CONTRASENA);
    b.hasta("lo del servidor", |s| {
        s.dialogo.is_none() && s.biblioteca.fichas.len() == 4 && !s.biblioteca.sucia
    });
    let s = &b.rt.state;
    let guardado = s.entorno.llavero().read_account(LLAVERO, &cuenta(ID));
    let guardado = guardado.expect("se lee").expect("está");
    assert_ne!(guardado.secret(), CONTRASENA.as_bytes());
    // El episodio que está en los dos sitios es el mismo: una sola serie con tres archivos.
    let silo = s.biblioteca.entradas.iter().find(|e| e.titulo == "Silo");
    assert_eq!(silo.expect("la serie").ids.len(), 3);
    assert_eq!(
        s.biblioteca.cuentas.bytes, 3,
        "lo del servidor no ocupa aquí"
    );
    let f = suya(s, "Metrópolis (1927).mkv");
    assert_eq!(
        biblioteca::donde(s, None, &f.e),
        biblioteca::Donde::EnServidor("Salón".to_owned())
    );
}

#[test]
fn apagado_no_estorba_y_al_volver_todo_sigue() {
    let mut b = Banco::dentro("apagado");
    b.rt.update(|s, _| s.aviso = None);
    b.casa.apagar(true);
    b.rt.update(|s, _| preguntar_ya(s));
    b.hasta("que se vaya lo suyo", |s| s.biblioteca.fichas.len() == 1);
    assert_eq!(b.rt.state.servidores.suyos[0].como, Como::NoContesta);
    assert!(b.rt.state.aviso.is_none(), "{:?}", b.rt.state.aviso);
    b.casa.apagar(false);
    b.rt.update(|s, _| preguntar_ya(s));
    b.hasta("que vuelva", |s| s.biblioteca.fichas.len() == 4);
    assert!(b.rt.state.aviso.is_none(), "{:?}", b.rt.state.aviso);
    // Si le han quitado el permiso se dice una vez, y con lo que hay que hacer.
    b.casa.echar(true);
    b.rt.update(|s, _| preguntar_ya(s));
    b.hasta("que pida entrar", |s| {
        s.servidores.suyos[0].como == Como::SinPermiso && s.biblioteca.fichas.len() == 1
    });
    assert!(b.rt.state.aviso.is_some());
    b.casa.echar(false);
    b.rt.update(|s, _| {
        volver_a_entrar(s, ID);
        let e = entrada(s).expect("el cuadro");
        assert_eq!(e.usuario.text, "Ana");
        e.usuario = TextEdit::new(USUARIO);
        e.contrasena = TextEdit::new(CONTRASENA).secure();
        entrar(s);
    });
    b.hasta("que vuelva a entrar", |s| s.biblioteca.fichas.len() == 4);
    b.rt.update(|s, _| quitar(s, ID));
    b.hasta("que se quite", |s| s.biblioteca.fichas.len() == 1);
    let llavero = b.rt.state.entorno.llavero();
    let limite = Instant::now() + Duration::from_secs(10);
    while llavero
        .read_account(LLAVERO, &cuenta(ID))
        .expect("se lee")
        .is_some()
    {
        assert!(Instant::now() < limite, "el testigo sigue en el Llavero");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn lo_visto_consta_en_los_dos_sitios() {
    let mut b = Banco::dentro("visto");
    // El que se marca es el del Mac, y en el servidor es el mismo episodio.
    let del_mac = {
        let mut fichas = b.rt.state.biblioteca.fichas.iter();
        fichas.find(|f| !f.de_servidor()).expect("está").e.id
    };
    b.rt.update(move |s, _| vistos::marcar(s, &[del_mac], true));
    b.llega_al_servidor("visto", "e1", |u| u["Played"] == true);
    b.rt.update(|s, _| biblioteca::acciones::deshacer(s));
    b.llega_al_servidor("deshecho", "e1", |u| u["Played"] == false);

    // En la tele del salón se ha visto entero el primero y se ha empezado el segundo.
    b.casa.visto_en_otro(
        "e1",
        json!({"Played": true, "PlaybackPositionTicks": 0, "LastPlayedDate": "2099-01-01T00:00:00Z"}),
    );
    b.casa.visto_en_otro(
        "e2",
        json!({"Played": false, "PlaybackPositionTicks": 6_000_000_000_i64,
               "LastPlayedDate": "2099-01-02T00:00:00Z"}),
    );
    b.casa.pedidos();
    b.rt.update(|s, _| preguntar_ya(s));
    b.hasta("lo de la tele", |s| {
        biblioteca::avance(s, suya(s, "1984.mkv")) == Some(1.0)
            && biblioteca::avance(s, suya(s, "S01E02.mkv")).is_some_and(|a| a > 0.1 && a < 0.9)
    });
    let ruta = suya(&b.rt.state, "S01E02.mkv").e.ruta.clone();
    let llave = (
        format!("{SUYO}{}", ruta.display()),
        indice_en_su_carpeta(&ruta),
    );
    assert_eq!(b.rt.state.por_donde_iba[&llave].segundo, 600.0);
    b.rt.update(|s, _| s.pantalla = Pantalla::Buscar);
    b.hasta("Continuar viendo", |s| {
        continuar::a_la_vista(s)
            .iter()
            .any(|t| matches!(t.que, PorQue::AMedias { segundo, .. } if segundo == 600.0))
    });
    let ecos = b.casa.pedidos();
    assert!(
        ecos.iter()
            .all(|p| p.metodo != "POST" && p.metodo != "DELETE"),
        "lo que dice el servidor no se le devuelve: {ecos:?}"
    );
    b.casa.apagar(true);
    b.rt.update(|s, _| preguntar_ya(s));
    b.hasta("que no quede una tarjeta muerta", |s| {
        s.biblioteca.fichas.len() == 1
            && !continuar::a_la_vista(s)
                .iter()
                .any(|t| matches!(t.que, PorQue::AMedias { .. }))
    });
}

#[test]
fn de_lo_de_un_servidor_solo_se_ofrece_lo_que_se_puede() {
    let mut s = State::default();
    let e = Elemento {
        id: -7,
        ruta: "/.undaload-servidores/x/Películas/M (1931)/M (1931).mkv".into(),
        en_carpeta: true,
        tamano: 9_000_000_000,
        solo_lectura: true,
        ..Elemento::default()
    };
    let l = Lectura::de(&e.ruta, false, &[]);
    s.biblioteca
        .poner_fichas(Arc::new(vec![Ficha::nueva(e, l)]));
    let f = s.biblioteca.ficha(-7).expect("está").clone();
    let hay: Vec<Que> = opciones_de(&s, None, &f)
        .into_iter()
        .map(|o| o.que)
        .collect();
    assert!(hay.contains(&Que::Ver) && hay.contains(&Que::Visto));
    for no in [
        Que::Papelera,
        Que::Mover,
        Que::Nombre,
        Que::Finder,
        Que::Enviar,
        Que::Convertir,
        Que::Obra,
        Que::Duplicar,
    ] {
        assert!(!hay.contains(&no), "{no:?}");
    }
    // Entre muchas del Mac, y la última, tampoco se ofrece lo que con ella no se puede.
    let mut muchas: Vec<Ficha> = (1..=500)
        .map(|n| {
            let e = Elemento {
                id: n,
                ruta: format!("/yo/Película {n} (1999).mkv").into(),
                en_carpeta: true,
                ..Elemento::default()
            };
            let l = Lectura::de(&e.ruta, false, &[]);
            Ficha::nueva(e, l)
        })
        .collect();
    let del_mac: Vec<i64> = (1..=500).collect();
    muchas.push(f.clone());
    s.biblioteca.poner_fichas(Arc::new(muchas));
    let papelera = |s: &State, ids: &[i64]| {
        let hay = biblioteca::acciones::opciones(s, ids);
        hay.iter().any(|o| o.que == Que::Papelera)
    };
    assert!(papelera(&s, &del_mac));
    let todas: Vec<i64> = del_mac.into_iter().chain([-7]).collect();
    assert!(!papelera(&s, &todas));
    let filas = biblioteca::filas_por_id(&s);
    assert!(!crate::fuera::se_puede_ensenar(&s, &filas, &f));
    assert!(!biblioteca::averiguar::sale_sola(&s, &f));
    s.biblioteca.poner_fichas(Arc::new(vec![f.clone()]));
    assert!(biblioteca::despejar::candidatas(&s).is_empty());
}

fn certificado(pega: Pega) -> Certificado {
    Certificado {
        donde: "127.0.0.1:1".into(),
        huella: "ab".repeat(32),
        pega,
    }
}

/// La contraseña no había salido de aquí: no hay que escribirla otra vez para decir que el certificado es el suyo.
#[test]
fn con_un_certificado_que_no_vale_se_pregunta_y_no_se_pierde_lo_escrito() {
    let mut s = State::default();
    s.abrir(Dialogo::Biblioteca(Cuadro::Servidor(Box::new(
        Entrada::nueva("https://127.0.0.1:1", USUARIO),
    ))));
    entrada(&mut s).expect("el cuadro").entrando = true;
    let contrasena = TextEdit::new(CONTRASENA).secure();
    recibir(
        &mut s,
        Noticia::PorConfiar(0, certificado(Pega::Desconocido), contrasena),
    );
    let e = entrada(&mut s).expect("sigue");
    assert!(e.por_confiar().is_some() && !e.entrando);
    assert_eq!(e.contrasena.text, CONTRASENA);
    // Para otra dirección no dice nada, y lo que se diera por bueno tampoco vale allí.
    e.direccion = TextEdit::new("https://otro.local:8920");
    assert!(e.por_confiar().is_none());
    e.direccion = TextEdit::new("https://127.0.0.1:1");
    confiar_y_entrar(&mut s);
    let e = entrada(&mut s).expect("entrando");
    assert!(e.entrando && e.por_confiar().is_none());
    let fiado = e.fiado.clone().expect("lo ha dicho");
    assert_eq!(fiado, ("https://127.0.0.1:1".into(), "ab".repeat(32)));
}

/// Se entera el repaso de fondo, con el servidor ya puesto: se calla lo suyo y se dice, una vez. No se ofrece confiar en él.
#[test]
fn si_le_anulan_el_certificado_se_dice_y_deja_de_estar_a_la_vista() {
    let mut s = State::default();
    s.servidores.suyos = vec![Suyo {
        de: Servidor {
            id: ID.into(),
            nombre: "Salón".into(),
            huella: Some("ab".repeat(32)),
            ..Servidor::default()
        },
        como: Como::Listo,
        ..Suyo::default()
    }];
    let anulado = || Noticia::Repasado(ID.into(), Err(Fallo::Anulado));
    recibir(&mut s, anulado());
    assert_eq!(s.servidores.suyos[0].como, Como::Anulado);
    let aviso = s.aviso.take().expect("se dice");
    assert!(aviso.texto.contains("anulado"), "{}", aviso.texto);
    recibir(&mut s, anulado());
    assert!(s.aviso.is_none(), "una vez");
    ver_el_certificado(&mut s, ID);
    assert!(s.dialogo.is_none(), "no hay nada que confirmar");
}

/// Al anularle el certificado, lo suyo sale de la vista y ya: por dónde iba, notas, favoritos, colecciones y lo que
/// faltaba por contarle siguen guardados, y al volver está todo igual.
#[test]
fn con_el_certificado_anulado_no_se_borra_nada_y_al_volver_esta_igual() {
    use crate::biblioteca::acciones;
    let mut b = Banco::dentro("anulado");
    let del_mac = {
        let mut fichas = b.rt.state.biblioteca.fichas.iter();
        fichas.find(|f| !f.de_servidor()).expect("está").e.id
    };
    let (id, ruta) = {
        let f = suya(&b.rt.state, "Metrópolis (1927).mkv");
        (f.e.id, f.e.ruta.clone())
    };
    let clave = format!("{SUYO}{}", ruta.display());
    let llave = (clave.clone(), indice_en_su_carpeta(&ruta));
    let vista = Vista {
        segundo: 600.0,
        retraso: 0.5,
    };
    let (suya_, nota) = (llave.clone(), clave.clone());
    b.rt.update(move |s, _| {
        acciones::favorito(s, &[id], true);
        acciones::crear_coleccion(s, "Mías", vec![id, del_mac]);
        s.por_donde_iba.insert(suya_.clone(), vista);
        let motores = s.entorno.motores();
        let store = motores.store();
        store
            .guardar_vista(&suya_.0, suya_.1, vista, store.siguiente_orden())
            .expect("por dónde iba");
        store
            .guardar_apuntes(&nota, Some("[\"una nota\"]"), 1)
            .expect("la nota");
    });
    let guardado = |s: &State| {
        let motores = s.entorno.motores();
        let store = motores.store();
        format!(
            "{:?} {:?} {:?} {:?} {:?}",
            store.elementos_de_servidor(ID).expect("lee"),
            store.colecciones().expect("lee"),
            store.vistas_todas().expect("lee"),
            store.apuntes(&clave).expect("lee"),
            store.por_contar(ID).expect("lee")
        )
    };
    b.hasta("que quede guardado", |s| {
        let motores = s.entorno.motores();
        let store = motores.store();
        let hay = store.elementos_de_servidor(ID).expect("lee");
        hay.iter().any(|e| e.id == id && e.favorito)
            && store
                .colecciones()
                .is_ok_and(|c| c.iter().any(|c| c.elementos == [id, del_mac]))
    });
    b.casa.apagar(true);
    b.rt.update(|s, _| preguntar_ya(s));
    b.hasta("que se vaya lo suyo", |s| s.biblioteca.fichas.len() == 1);
    let motores = b.rt.state.entorno.motores();
    motores
        .dejar_para_el_servidor(&ruta, Aviso::Acaba(600.0))
        .expect("queda por contar");
    let antes = guardado(&b.rt.state);

    b.rt.update(|s, _| recibir(s, Noticia::Repasado(ID.into(), Err(Fallo::Anulado))));
    b.hasta("que la Biblioteca se ponga al día", |s| {
        s.servidores.suyos[0].como == Como::Anulado && !s.biblioteca.sucia
    });
    assert_eq!(b.rt.state.biblioteca.fichas.len(), 1);
    assert_eq!(guardado(&b.rt.state), antes);

    b.casa.apagar(false);
    b.rt.update(|s, _| preguntar_ya(s));
    b.hasta("que vuelva", |s| {
        s.biblioteca.fichas.len() == 4 && s.servidores.suyos[0].como == Como::Listo
    });
    b.llega_al_servidor("lo que faltaba por contarle", "peli", |u| {
        u["PlaybackPositionTicks"] == 6_000_000_000_i64
    });
    let s = &b.rt.state;
    let f = suya(s, "Metrópolis (1927).mkv");
    assert!(f.e.id == id && f.e.favorito);
    let mias = s.biblioteca.colecciones.iter().find(|c| c.nombre == "Mías");
    assert_eq!(mias.expect("sigue").elementos, [id, del_mac]);
    assert_eq!(s.por_donde_iba.get(&llave), Some(&vista));
    let store = motores.store();
    assert!(store.apuntes(&clave).expect("lee").is_some());
}

/// Si cambia se dice claro, y no vale hasta que la persona lo diga. En Ajustes se puede deshacer.
#[test]
fn si_el_certificado_cambia_se_dice_y_se_puede_dejar_de_confiar() {
    let mut s = State::default();
    let de = Servidor {
        id: ID.into(),
        nombre: "Salón".into(),
        direccion: "https://127.0.0.1:1".into(),
        huella: Some("cd".repeat(32)),
        ..Servidor::default()
    };
    let motores = s.entorno.motores();
    motores.store().guardar_servidor(&de).expect("se guarda");
    s.servidores.suyos = vec![Suyo {
        de,
        como: Como::Listo,
        ..Suyo::default()
    }];
    let cambia = || {
        let fallo = Fallo::Certificado(Box::new(certificado(Pega::HaCambiado)));
        Noticia::Repasado(ID.into(), Err(fallo))
    };
    recibir(&mut s, cambia());
    assert_eq!(s.servidores.suyos[0].como, Como::Certificado);
    let aviso = s.aviso.take().expect("se dice");
    assert!(aviso.texto.contains("otro certificado"), "{}", aviso.texto);
    recibir(&mut s, cambia());
    assert!(s.aviso.is_none(), "una vez");
    let guardada = || {
        let suyos = motores.store().servidores().expect("base");
        suyos[0].huella.clone()
    };
    assert_eq!(guardada(), Some("cd".repeat(32)), "aún no vale");
    ver_el_certificado(&mut s, ID);
    confiar(&mut s);
    assert!(s.dialogo.is_none());
    assert_eq!(guardada(), Some("ab".repeat(32)));
    dejar_de_confiar(&mut s, ID);
    assert_eq!(guardada(), None);
    assert_eq!(s.servidores.suyos[0].de.huella, None);
}
