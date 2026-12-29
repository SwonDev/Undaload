//! Lo que la app promete en una frase, comparado con lo que hace al pulsar: por dónde sale, qué se borra, qué pasa
//! al soltar algo y a quién le sirve lo que se comparte.

use std::path::PathBuf;
use std::time::Duration;

use super::*;
use crate::biblioteca::acciones::Cuadro;
use crate::runtime;

struct Carpeta(PathBuf);

impl Carpeta {
    fn nueva(nombre: &str) -> Self {
        let base =
            std::env::temp_dir().join(format!("undaload-promesas-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("carpeta");
        Self(base.canonicalize().expect("ruta"))
    }

    fn archivo(&self, nombre: &str) -> PathBuf {
        let ruta = self.0.join(nombre);
        std::fs::write(&ruta, "x").expect("archivo");
        ruta
    }

    fn carpeta(&self, nombre: &str) -> PathBuf {
        let ruta = self.0.join(nombre);
        std::fs::create_dir_all(&ruta).expect("carpeta");
        ruta
    }
}

impl Drop for Carpeta {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn cuadro(rt: &Runtime<State>) -> &Cuadro {
    match &rt.state.dialogo {
        Some(Dialogo::Biblioteca(cuadro)) => cuadro,
        otro => panic!("{otro:?}"),
    }
}

/// «Todo sale por la VPN»: lo dice igual en los dos sitios, y con una que no está no sale ni una búsqueda.
#[test]
fn lo_que_se_dice_de_la_vpn_es_lo_que_hace() {
    use undaload_sources::net::{HttpTransport as _, Request};
    let c = Carpeta::nueva("vpn");
    let entorno = runtime::Entorno::en(&c.0.join("datos"), &c.0.join("bajadas")).expect("entorno");
    let mut rt = descargas(|s| {
        s.entorno = entorno;
        s.preferencias.ed2k = false;
        s.pantalla = Pantalla::Ajustes;
        s.selectores.avanzado = Some(true);
    });
    runtime::preferir(&mut rt.state, |p| p.interfaz = "utun99".into());
    for nombre in ["Todo va por tu VPN", "Descargar solo por"] {
        rt.state.selectores.explicados.insert(nombre.to_owned());
    }
    rt.set_viewport((1120.0, 8000.0), 1.0);
    let mut veces = 0;
    for apartado in [
        crate::vista::ajustes::Apartado::Privacidad,
        crate::vista::ajustes::Apartado::Conexion,
    ] {
        rt.state.selectores.pedido = Some(apartado);
        seguir(&mut rt);
        let dicho = textos(&rt).join(" ");
        assert!(!dicho.contains("no pasan por ella"), "{dicho}");
        veces += usize::from(dicho.contains(*crate::vista::ajustes::CON_VPN));
    }
    assert!(veces > 0, "no se explica en ningún sitio");
    for promete in ["las búsquedas", "la descarga de Undine"] {
        assert!((*crate::vista::ajustes::CON_VPN).contains(promete));
    }

    // Lo mismo por debajo: la red de las búsquedas y la salida de los modelos son la elegida.
    let s = &rt.state;
    assert_eq!(s.entorno.salida.interfaz().as_deref(), Some("utun99"));
    let red = s.entorno.infra().directa(Duration::from_secs(5), None);
    let pide = async {
        red.get(Request::get("https://example.org/", Vec::new()))
            .await
    };
    assert!(s.entorno.asa().block_on(pide).is_err());
    runtime::activar_ed2k(&mut rt.state);
    assert!(rt.state.amule.is_none(), "eD2k se queda parado");
}

/// Al soltar un archivo no pasa nada hasta que la persona elige, y cada botón hace lo que pone.
#[test]
fn lo_soltado_se_abre_se_guarda_o_se_comparte_y_lo_dice_la_persona() {
    let c = Carpeta::nueva("soltar");
    let pdf = c.archivo("Manual.pdf");
    let soltar = |rutas: &[PathBuf]| {
        let mut rt = descargas(|_| {});
        runtime::recibir_archivos(&mut rt.state, rutas);
        seguir(&mut rt);
        rt
    };
    let rt = soltar(std::slice::from_ref(&pdf));
    assert!(matches!(cuadro(&rt), Cuadro::Soltado { .. }));
    assert!(rt.state.altas.is_empty() && pdf.exists());

    let mut rt = soltar(std::slice::from_ref(&pdf));
    rt.click("soltado-guardar");
    assert!(matches!(
        cuadro(&rt),
        Cuadro::Traer {
            carpetas: false,
            ..
        }
    ));
    let mut rt = soltar(std::slice::from_ref(&pdf));
    rt.click("soltado-compartir");
    assert!(matches!(rt.state.dialogo, Some(Dialogo::Compartir(_))));
    let mut rt = soltar(std::slice::from_ref(&pdf));
    rt.click("soltado-abrir");
    assert!(rt.state.dialogo.is_none());

    // Un programa no se abre desde aquí, una carpeta tampoco, y varias cosas no se comparten juntas.
    let programa = c.archivo("Instalador.command");
    let carpeta = c.carpeta("Fotos 2026.verano");
    for (rutas, abrir, compartir) in [
        (vec![programa], false, true),
        (vec![carpeta], false, true),
        (vec![pdf.clone(), c.archivo("otro.pdf")], false, false),
    ] {
        let rt = soltar(&rutas);
        let hay = |clave: &str| rt.elements().iter().any(|e| e.path.contains(clave));
        assert_eq!(
            (hay("soltado-abrir"), hay("soltado-compartir")),
            (abrir, compartir),
            "{rutas:?}"
        );
        assert!(hay("soltado-guardar"));
    }

    // Con un `.torrent` al lado, lo demás ya no se pierde.
    let rt = soltar(&[c.archivo("uno.torrent"), pdf.clone()]);
    assert!(matches!(cuadro(&rt), Cuadro::Soltado { rutas, .. } if *rutas == [pdf]));
}

/// Lo que se lee mientras se arrastra es lo que pasa al soltar en esa sección.
#[test]
fn lo_que_se_lee_al_arrastrar_es_lo_que_pasa() {
    let c = Carpeta::nueva("velo");
    let pdf = c.archivo("Manual.pdf");
    let que = crate::vista::dialogos::al_soltar;
    assert!(que(Pantalla::Compartir).ends_with("se comparte"));
    let mut s = State::default();
    runtime::recibir_para_compartir(&mut s, std::slice::from_ref(&pdf));
    assert!(matches!(s.dialogo, Some(Dialogo::Compartir(_))));
    assert!(que(Pantalla::Biblioteca).ends_with("va a tu Biblioteca"));
    let mut s = State::default();
    crate::biblioteca::acciones::traer(&mut s, std::slice::from_ref(&pdf));
    assert!(matches!(
        s.dialogo,
        Some(Dialogo::Biblioteca(Cuadro::Traer { .. }))
    ));
    for otra in [Pantalla::Buscar, Pantalla::Descargas, Pantalla::Asistente] {
        assert!(que(otra).contains("lo abres, lo guardas o lo compartes"));
    }
}

/// Una carpeta es una carpeta aunque su nombre lleve un punto, y un archivo sin extensión no lo es.
#[test]
fn dejarlo_donde_esta_se_ofrece_con_carpetas_y_solo_con_ellas() {
    let c = Carpeta::nueva("carpetas");
    let casos = [
        (c.carpeta("Fotos 2026.verano"), true),
        (c.carpeta("Disco"), true),
        (c.archivo("README"), false),
        (c.carpeta("Faena.app"), false),
    ];
    for (ruta, dejar) in casos {
        let mut rt = descargas(|_| {});
        crate::biblioteca::acciones::traer(&mut rt.state, std::slice::from_ref(&ruta));
        seguir(&mut rt);
        let hay = rt.elements().iter().any(|e| e.path.contains("traer-dejar"));
        assert_eq!(hay, dejar, "{}", ruta.display());
    }
}

/// Antes de crear una invitación se sabe que hace falta Undaload, y qué hacer si no lo tiene.
#[test]
fn que_hace_falta_undaload_se_dice_antes_de_invitar() {
    for nombre in ["carpetas-elegir", "carpetas-mandar"] {
        let rt = escena(nombre, 1120.0);
        assert!(se_lee(&rt, "necesita Undaload en su Mac"), "{nombre}");
        assert!(se_lee(&rt, "«Con cualquiera»"), "{nombre}");
        assert!(
            se_lee(&rt, "lo puede descargar"),
            "{nombre}: es público y se dice"
        );
    }
    assert!(se_lee(
        &escena("carpetas-vacia", 1120.0),
        "Undaload en su Mac"
    ));
    // Con cualquiera no hace falta, y no se dice.
    let rt = escena("carpetas-elegir-a-cualquiera", 1120.0);
    assert!(!se_lee(&rt, "necesita Undaload"));
}

/// Al invitar se veía un QR enorme que el móvil no entiende, y la invitación no estaba en ningún sitio.
#[test]
fn la_invitacion_se_ve_y_se_copia_y_el_qr_solo_si_se_pide() {
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("carpetas-la-invitacion", ancho);
        assert!(se_lee(&rt, "undaload:carpeta/"), "a {ancho}");
        assert!(boton_con(&rt, "Copiar la invitación"), "a {ancho}");
        // Ya copiada, sigue diciendo dónde se pega: es cuando hace falta.
        assert!(se_lee(&rt, "Copiada. En diez minutos"), "a {ancho}");
        assert!(se_lee(&rt, "con «Abrir una invitación»"), "a {ancho}");
        assert!(con_clave(&rt, "codigo-invitacion").is_none(), "a {ancho}");
        // Entera no se lee ni se oye: quien la viera, entraría.
        let Some(Dialogo::Carpetas(crate::carpetas::Cuadro::Invitacion { enlace, .. })) =
            rt.state.dialogo.clone()
        else {
            panic!("no es el cuadro de la invitación");
        };
        assert!(!textos(&rt).iter().any(|t| t.contains(&enlace)));
        rt.click("invitacion-en-qr");
        seguir(&mut rt);
        let [_, _, lado, _] = donde(&rt, "codigo-invitacion");
        assert!(lado < 170.0, "a {ancho} mide {lado}");
        assert!(se_lee(&rt, "La cámara de un móvil no la entiende"));
    }
}

/// De cada invitado se dice qué parte lleva y cuánto le falta, y su invitación se abre con un botón que lo dice.
#[test]
fn de_cada_invitado_se_sabe_que_parte_lleva() {
    let rt = escena("carpetas-en-marcha", 1120.0);
    assert!(se_lee(
        &rt,
        "Se ha llevado 211 de 1.204 archivos (742 MB). Le faltan 993"
    ));
    // A quien ya no puede entrar no le falta nada.
    assert!(se_lee(&rt, "Se ha llevado 6 de 1.204 archivos (12,4 MB)"));
    assert!(boton_con(&rt, "Ver la invitación"));
}

/// Con una invitación en marcha se ve de entrada quién entra. Sin ninguna, la ficha se queda como estaba. Y mientras está
/// abierta no se cambian de sitio, se retire la última o se haga la primera.
#[test]
fn quien_entra_va_delante_solo_si_alguien_podia_entrar_al_abrirla() {
    // La segunda puede quedar por debajo de la ventana: se mira dónde está, y no si se ve.
    let va_delante = |rt: &Runtime<State>| {
        let elementos = rt.elements();
        let [quien, como] = ["con-quien", "como"].map(|clave| {
            let suyo = elementos.iter().find(|e| e.key.as_deref() == Some(clave));
            suyo.unwrap_or_else(|| panic!("no está «{clave}»")).rect[1]
        });
        quien < como
    };
    let retirar = |rt: &mut Runtime<State>, retirada: Option<u64>| {
        rt.update(|s, _| {
            for (i, _) in &mut s.carpetas.foto.suyas[0].invitaciones {
                (i.retirada, i.caduca) = (retirada, None);
            }
        });
        asentar(rt);
    };
    let volver_a_abrirla = |rt: &mut Runtime<State>| {
        rt.update(|s, _| {
            let cual = s.carpetas.abierta;
            crate::carpetas::mirar(s, None);
            crate::carpetas::mirar(s, cual);
        });
        asentar(rt);
    };
    for ancho in [390.0, 1120.0] {
        let mut rt = escena("carpetas-en-marcha", ancho);
        assert!(va_delante(&rt), "a {ancho}");
        retirar(&mut rt, Some(1));
        assert!(va_delante(&rt), "a {ancho}, al retirar la última");
        volver_a_abrirla(&mut rt);
        assert!(!va_delante(&rt), "a {ancho}, abierta sin ninguna");
        retirar(&mut rt, None);
        assert!(!va_delante(&rt), "a {ancho}, al hacer la primera");
        volver_a_abrirla(&mut rt);
        assert!(va_delante(&rt), "a {ancho}, abierta con una");
        assert!(!va_delante(&escena("carpetas-a-cualquiera", ancho)));
    }
}

/// Lo que dice un artículo es de quien lo escribió: aunque una palabra sea también de la app, se queda como está.
#[test]
fn lo_que_dice_un_articulo_no_se_traduce() {
    undaload_idioma::con(undaload_idioma::Idioma::Ingles, || {
        let rt = escena("enciclopedia", 1120.0);
        assert!(se_lee(&rt, "Construcción") && !se_lee(&rt, "Building"));
    });
}

/// Los nombres que cambian se pueden leer antes de compartir.
#[test]
fn los_nombres_que_cambian_se_ensenan() {
    let mut rt = escena("carpetas-elegir", 1120.0);
    assert!(!se_lee(&rt, "Billetes Ana Rivas.pdf"));
    rt.click("ver-apartados");
    seguir(&mut rt);
    assert!(se_lee(
        &rt,
        "«Billetes Ana Rivas.pdf» sale como «Billetes.pdf»"
    ));
}

/// Vaciar la Papelera borra: ninguna frase puede sonar a que devuelve lo borrado.
#[test]
fn vaciar_la_papelera_libera_y_no_recupera() {
    for (nombre, _) in ESCENAS {
        if !(nombre.contains("papelera") || nombre.contains("despejar")) {
            continue;
        }
        let rt = escena(nombre, 1120.0);
        for dicho in textos(&rt) {
            let habla_de_vaciar = dicho.contains("vaciar");
            assert!(
                !(habla_de_vaciar && dicho.contains("recuperan")),
                "{nombre}: {dicho}"
            );
        }
    }
}

/// De lo que lleva malware y no se pudo apartar, la fila ofrece quitarlo del disco con palabras.
#[test]
fn lo_que_no_se_pudo_apartar_se_manda_a_la_papelera_desde_su_fila() {
    for ancho in [1120.0, 390.0] {
        let mut rt = escena("con-malware", ancho);
        assert!(se_lee(&rt, "No lo abras"));
        let boton = rt
            .elements()
            .into_iter()
            .find(|e| {
                e.accessible_name
                    .as_deref()
                    .is_some_and(|n| n.starts_with("Mandar a la Papelera"))
            })
            .expect("tiene su botón");
        rt.click(&boton.path);
        asentar(&mut rt);
        assert!(hay_control(&rt, "Mover a la Papelera"), "{ancho}");
    }
}

/// Lo que se dice que el antivirus no mira son sus límites de verdad.
#[test]
fn los_limites_del_antivirus_son_los_que_se_dicen() {
    use undaload_engines::escaneo_local::{MAXIMO_CLAMSCAN, MAXIMO_DENTRO_CLAMSCAN};
    let gb = |n: u64| (n as f64 / 1e9).floor() as u64;
    let dicho = format!(
        "más de {} GB ni comprimidos que abiertos pasen de {} GB",
        gb(MAXIMO_CLAMSCAN),
        gb(MAXIMO_DENTRO_CLAMSCAN)
    );
    let fuente = include_str!("../dialogos.rs");
    assert!(fuente.contains(&dicho), "{dicho}");
}

/// El cuadro para desinstalar dice lo que se queda, y no se puede quitar de delante a medias.
#[test]
fn desinstalar_cuenta_lo_que_se_va_y_lo_que_se_queda() {
    let rt = escena("despedida", 1120.0);
    for dicho in [
        "Undine",
        "Se quedan lo que has descargado",
        "esas no vuelven",
    ] {
        assert!(se_lee(&rt, dicho), "{dicho}: {:?}", textos(&rt));
    }
    let mut rt = descargas(|s| s.pantalla = Pantalla::Ajustes);
    rt.set_viewport((1120.0, 8000.0), 1.0);
    rt.state.selectores.pedido = Some(crate::vista::ajustes::Apartado::Mac);
    seguir(&mut rt);
    assert!(hay_control(&rt, "Desinstalar…"));
}
