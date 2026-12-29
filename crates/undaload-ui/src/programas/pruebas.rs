//! Qué se ofrece con cada cosa que llega, y de un paquete de verdad en el disco a tener su app puesta. Los paquetes son
//! de mentira y nada sale de una carpeta temporal.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use rune::Tx;
use undaload_engines::EngineKind;
use undaload_engines::apps::Puesta;
use undaload_engines::instalar::Firma;
use undaload_engines::programa::{App, Mirado, Procesadores, Trae};
use undaload_engines::store::Instalada;
use undaload_engines::verificacion::Resumen;

use super::visto::{self, Puesto};
use super::{Instalacion, instalar_ya};
use crate::descarga::{self, Que};
use crate::entregar;
use crate::reproduccion::Clase;
use crate::runtime;
use crate::state::{Dialogo, State, Verificacion};
use crate::visor::Especie;

const ID: &str = "aa";

fn con(nombre: &str, motor: EngineKind) -> State {
    let mut s = State {
        transferencias: vec![crate::escenas::transferencia_de(ID, motor, nombre, 100.0)],
        ..State::default()
    };
    limpia(&mut s);
    s
}

fn limpia(s: &mut State) {
    let bien = Verificacion::Hecha(Resumen::default());
    s.verificaciones.insert(ID.into(), bien);
}

/// El botón grande de la descarga, y si es el mismo que el de su fila.
fn boton(s: &State) -> (Que, String) {
    let f = s.fila_por_id(ID).expect("está");
    let opciones = descarga::opciones(s, &f);
    let que = descarga::lo_que_toca(s, &f, &opciones).expect("siempre toca algo");
    if let Some(usa) = descarga::como_se_usa(s, &f, &opciones) {
        assert_eq!(usa, que, "la fila y la ficha dicen lo mismo");
    }
    let nombre = descarga::ofrece(&opciones, que)
        .expect("se ofrece")
        .nombre
        .clone();
    (que, nombre)
}

fn app() -> App {
    App {
        nombre: "Faro".into(),
        identificador: "org.faro".into(),
        version: Some("2.0".into()),
        firma: Some(Firma::Notarizada("Ana Pi".into())),
        equipo: Some("AAAAAAAAAA".into()),
        ..App::default()
    }
}

fn mirado(trae: Trae) -> Mirado {
    Mirado {
        paquete: PathBuf::new(),
        suelta: false,
        trae,
        cosas: Vec::new(),
        mas: 0,
        icono: None,
    }
}

fn puesta(version: &str, equipo: Option<&str>) -> Puesta {
    Puesta {
        ruta: "/no/hay/Faro.app".into(),
        version: Some(version.into()),
        equipo: equipo.map(str::to_owned),
    }
}

/// Lo que se quiere hacer con cada cosa es su botón grande.
#[test]
fn el_boton_grande_es_lo_siguiente_que_se_querria() {
    use EngineKind::{Directa, Rqbit};
    let video = |s: &mut State| {
        s.para_ver.insert(ID.into(), Clase::Video);
    };
    let disco = |s: &mut State| {
        s.para_ver.insert(ID.into(), Clase::Audio);
    };
    let nada = |_: &mut State| {};
    type Caso = (&'static str, EngineKind, fn(&mut State), Que, &'static str);
    let casos: [Caso; 17] = [
        ("Quijote.epub", Rqbit, nada, Que::Ver, "Leer"),
        ("Disco FLAC", Rqbit, disco, Que::Ver, "Escuchar"),
        ("Metropolis 1927", Rqbit, video, Que::Ver, "Ver"),
        (
            "qwen.gguf",
            Directa,
            nada,
            Que::Conseguir,
            "Conseguir LM Studio",
        ),
        (
            "qwen.gguf",
            Directa,
            |s| visto::con_app_de_muestra(s, "gguf", Some("LM Studio")),
            Que::Abrir,
            "Abrir con LM Studio",
        ),
        ("app.apk", Rqbit, nada, Que::AlMovil, "Pasar a un móvil…"),
        ("Faro.gba", Rqbit, nada, Que::Conseguir, "Conseguir ares"),
        (
            "Faro.gba",
            Rqbit,
            |s| visto::con_app_de_muestra(s, "gba", Some("ares")),
            Que::Abrir,
            "Jugar con ares",
        ),
        ("faro.glb", Directa, nada, Que::Ver, "Ver"),
        ("faro.stl", Directa, nada, Que::Ver, "Ver"),
        ("faro.blend", Directa, nada, Que::Ver, "Ver"),
        (
            "faro.max",
            Directa,
            nada,
            Que::Conseguir,
            "Conseguir Blender",
        ),
        (
            "piezas.zip",
            Directa,
            nada,
            Que::Descomprimir,
            "Descomprimir",
        ),
        ("cosas.rar", Rqbit, nada, Que::Descomprimir, "Descomprimir"),
        (
            "setup.exe",
            EngineKind::Amule,
            nada,
            Que::Conseguir,
            "Buscar la de Mac",
        ),
        // Aún no se ha mirado por dentro.
        ("Faro.dmg", Rqbit, nada, Que::Ver, "Ver qué lleva"),
        (
            "Faro.dmg",
            Rqbit,
            |s| visto::de_muestra(s, ID, mirado(Trae::App(Box::new(app()))), None),
            Que::Instalar,
            "Instalar",
        ),
    ];
    for (nombre, motor, poner, que, dice) in casos {
        let mut s = con(nombre, motor);
        poner(&mut s);
        assert_eq!(boton(&s), (que, dice.to_owned()), "{nombre}");
    }
}

/// De lo que aún no se puede abrir también se hace la lista, y se dice por qué no: preguntarse una cosa a la otra no
/// acababa nunca.
#[test]
fn de_lo_que_no_esta_analizado_se_dice_igual_que_boton_sera() {
    for (nombre, dice) in [
        ("faro.glb", "Ver"),
        ("Quijote.epub", "Leer"),
        ("foto.jpg", "Ver"),
        ("piezas.zip", "Ver lo que trae"),
        ("Faro.dmg", "Ver qué lleva"),
    ] {
        let mut s = con(nombre, EngineKind::Rqbit);
        s.verificaciones.clear();
        let f = s.fila_por_id(ID).expect("está");
        let hay = descarga::opciones(&s, &f);
        let ver = hay.iter().find(|o| o.que == Que::Ver).expect("se dice");
        assert_eq!((ver.nombre.as_str(), ver.no.is_some()), (dice, true));
    }
}

/// Sin la contraseña el análisis no puede decir nada: escribirla va antes que enseñarlo en el Finder.
#[test]
fn de_uno_con_contrasena_lo_primero_es_escribirla() {
    use undaload_engines::explicacion::{Hallazgo, Suerte};
    let mut s = con("cosas.rar", EngineKind::Rqbit);
    let sin_mirar = Resumen {
        parcial: true,
        dudosos: vec!["suyo".into()],
        hallazgos: vec![Hallazgo {
            archivo: "suyo".into(),
            suerte: Suerte::Dudoso,
            por_que: vec!["Lleva dentro algo con contraseña: no se ha podido mirar".into()],
        }],
        ..Resumen::default()
    };
    s.verificaciones
        .insert(ID.into(), Verificacion::Hecha(sin_mirar));
    assert_eq!(boton(&s), (Que::Clave, "Poner la contraseña…".into()));
}

#[test]
fn se_instala_venga_por_donde_venga_y_lo_puesto_se_abre_o_se_actualiza() {
    let ofrece = |s: &State| {
        let o = visto::oferta(s, ID).expect("es un programa");
        (o.instalar.map(|(n, no)| (n, no.is_none())), o.abrir)
    };
    for motor in [EngineKind::Rqbit, EngineKind::Amule, EngineKind::Directa] {
        let ver = |puesta| {
            let mut s = con("Faro.dmg", motor);
            visto::de_muestra(&mut s, ID, mirado(Trae::App(Box::new(app()))), puesta);
            s
        };
        let suyo = Some("AAAAAAAAAA");
        assert_eq!(ofrece(&ver(None)), (Some(("Instalar", true)), false));
        assert_eq!(ofrece(&ver(Some(puesta("2.0", suyo)))), (None, true));
        assert_eq!(
            ofrece(&ver(Some(puesta("2.1", suyo)))),
            (None, true),
            "la suya es más nueva"
        );
        let vieja = ver(Some(puesta("1.9", suyo)));
        assert_eq!(ofrece(&vieja), (Some(("Actualizar", true)), true));
        assert_eq!(boton(&vieja).1, "Actualizar");
        assert_eq!(
            boton(&ver(Some(puesta("2.0", suyo)))),
            (Que::AbrirApp, "Abrir".into())
        );
        // Otra con el mismo identificador y otra firma no es esta: no se abre como si lo fuera.
        let ajena = ver(Some(puesta("2.0", Some("BBBBBBBBBB"))));
        assert_eq!(ofrece(&ajena), (Some(("Instalar", true)), false));
        assert_eq!(visto::como_esta(&ajena, &app()), Puesto::No);
    }
}

#[test]
fn lo_que_no_se_puede_instalar_dice_por_que_y_no_lo_ofrece() {
    let intel = Procesadores {
        intel: true,
        ..Procesadores::default()
    };
    let viejo = Procesadores {
        antiguo: true,
        ..Procesadores::default()
    };
    let de = |cambiar: &dyn Fn(&mut App)| {
        let mut a = app();
        cambiar(&mut a);
        Trae::App(Box::new(a))
    };
    let casos: [(Trae, &str); 6] = [
        (de(&|a| a.minimo = Some("99.0".into())), "macOS 99.0"),
        (de(&|a| a.procesadores = Some(viejo)), "32 bits"),
        (de(&|a| a.no_cuadra = true), "no corresponde"),
        (Trae::Paquete(None), "no ha revisado"),
        (Trae::Varias(vec!["Una".into(), "Dos".into()]), "2 apps"),
        (Trae::Nada, ""),
    ];
    for (trae, motivo) in casos {
        let mut s = con("Faro.dmg", EngineKind::Rqbit);
        visto::de_muestra(&mut s, ID, mirado(trae.clone()), None);
        let f = s.fila_por_id(ID).expect("está");
        let opciones = descarga::opciones(&s, &f);
        assert!(
            descarga::ofrece(&opciones, Que::Instalar).is_none(),
            "{trae:?}"
        );
        let suya = opciones.iter().find(|o| o.que == Que::Instalar);
        match suya {
            Some(o) => assert!(o.no.as_ref().is_some_and(|n| n.contains(motivo)), "{o:?}"),
            None => assert_eq!(trae, Trae::Nada),
        }
        // Y sin abrir ningún menú: en su fila y en su ficha.
        let dicho: String = descarga::frases(&s, &f, descarga::Hueco::Renglon)
            .into_iter()
            .map(|f| f.texto)
            .collect();
        if trae != Trae::Nada {
            assert!(
                visto::aviso(&s, ID).is_some_and(|(_, d)| dicho.contains(&d)),
                "{dicho}"
            );
        }
    }
    // Una de Intel, con Rosetta puesto, sí.
    let mut s = con("Faro.dmg", EngineKind::Rqbit);
    visto::de_muestra(
        &mut s,
        ID,
        mirado(de(&|a| a.procesadores = Some(intel))),
        None,
    );
    assert_eq!(boton(&s).0, Que::Instalar);
    if undaload_engines::programa::este_mac()
        .arquitectura
        .es_arm64()
    {
        assert!(visto::aviso(&s, ID).is_some_and(|(si, d)| si && d.contains("Rosetta")));
    }
    // Una suelta en su carpeta, sin que Apple la haya revisado, no.
    let mut suelta = mirado(de(&|a| a.firma = Some(Firma::Anonima)));
    suelta.suelta = true;
    visto::de_muestra(&mut s, ID, suelta, None);
    assert!(visto::oferta(&s, ID).is_some_and(|o| o.instalar.is_some_and(|(_, no)| no.is_some())));
}

/// Sin analizar, dudosa o con malware no se ofrece, por mucho que se sepa lo que trae.
#[test]
fn sin_que_el_analisis_la_de_por_buena_no_se_ofrece() {
    for verificacion in [
        None,
        Some(Verificacion::Analizando),
        Some(Verificacion::Fallo("no se pudo".into())),
        Some(Verificacion::Hecha(Resumen {
            aislados: vec!["a".into()],
            ..Resumen::default()
        })),
        Some(Verificacion::Hecha(Resumen {
            parcial: true,
            dudosos: vec!["a".into()],
            ..Resumen::default()
        })),
    ] {
        let mut s = con("Faro.dmg", EngineKind::Rqbit);
        visto::de_muestra(&mut s, ID, mirado(Trae::App(Box::new(app()))), None);
        s.verificaciones.remove(ID);
        s.verificaciones
            .extend(verificacion.map(|v| (ID.to_owned(), v)));
        let f = s.fila_por_id(ID).expect("está");
        let hay = descarga::opciones(&s, &f);
        assert!(
            !hay.iter()
                .any(|o| matches!(o.que, Que::Instalar | Que::AbrirApp)),
            "{:?}",
            s.verificaciones.get(ID)
        );
    }
}

/// Una carpeta de mentira con todo lo que hace falta para trabajar de verdad.
struct Banco {
    s: State,
    base: PathBuf,
}

impl Drop for Banco {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

impl Banco {
    /// Una descarga con un `.dmg` hecho aquí, ya analizado y limpio.
    fn con(que: &str, motor: EngineKind, version: &str) -> Self {
        let base =
            std::env::temp_dir().join(format!("undaload-tengo-{que}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("cuarentena")).expect("base");
        let base = base.canonicalize().expect("base");
        let mut s = State::default();
        s.entorno
            .poner_carpetas(base.join("cuarentena"), base.join("tmp"));
        let mut b = Self { s, base };
        let dmg = b.imagen(version);
        let mut t = crate::escenas::transferencia_de(ID, motor, "Faro.dmg", 100.0);
        t.ruta = Some(dmg);
        b.s.transferencias = vec![t];
        limpia(&mut b.s);
        visto::empezar(&mut b.s);
        b
    }

    /// Hace `Faro.dmg`, sin firma de nadie, y apunta que se analizó y está limpio.
    fn imagen(&self, version: &str) -> PathBuf {
        let app = self.base.join("dentro/Faro.app");
        std::fs::create_dir_all(app.join("Contents/MacOS")).expect("app");
        std::fs::write(app.join("Contents/MacOS/Faro"), "#!/bin/sh\n").expect("ejecutable");
        std::fs::write(
            app.join("Contents/Info.plist"),
            format!(
                r#"<?xml version="1.0"?><!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd"><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>org.faro</string><key>CFBundleExecutable</key><string>Faro</string><key>CFBundleShortVersionString</key><string>{version}</string></dict></plist>"#
            ),
        )
        .expect("ficha");
        let dmg = self.base.join("Faro.dmg");
        let hecha = Command::new("/usr/bin/hdiutil")
            .args(["create", "-quiet", "-ov", "-format", "UDZO", "-srcfolder"])
            .arg(self.base.join("dentro"))
            .arg(&dmg)
            .status()
            .expect("hdiutil");
        assert!(hecha.success());
        self.dar_por_limpio(&dmg);
        dmg
    }

    fn dar_por_limpio(&self, archivo: &Path) {
        let huella = undaload_engines::hash::sha256_archivo(archivo).expect("huella");
        self.s
            .entorno
            .motores()
            .store()
            .guardar_en_cache(
                &huella,
                undaload_engines::store::VeredictoMalware::Limpio,
                &["prueba".to_owned()],
            )
            .expect("caché");
    }

    fn hasta(&mut self, que: &str, ya: impl Fn(&State) -> bool) {
        let limite = Instant::now() + Duration::from_secs(60);
        while !ya(&self.s) {
            runtime::poll(&mut self.s, 0.0, &mut Tx::default());
            assert!(Instant::now() < limite, "no llega: {que}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn paso(&self) -> Option<&Instalacion> {
        match &self.s.dialogo {
            Some(Dialogo::Instalar { paso, .. }) => Some(paso),
            _ => None,
        }
    }

    fn aplicaciones(&self) -> PathBuf {
        super::aplicaciones(&self.base.join("tmp"))
    }
}

/// De un `.dmg` que llegó por torrent, sin firmar, a tenerlo puesto, y con otra versión, a actualizarlo.
#[test]
fn de_un_torrent_se_instala_preguntando_y_luego_se_abre_o_se_actualiza() {
    let mut b = Banco::con("entero", EngineKind::Rqbit, "1.0");
    b.hasta("saber qué trae", |s| visto::mirado(s, ID).is_some());
    assert_eq!(boton(&b.s), (Que::Instalar, "Instalar".into()));

    entregar::hacer(&mut b.s, ID, Que::Instalar, &mut Tx::default());
    b.hasta("preguntar", |s| {
        matches!(&s.dialogo, Some(Dialogo::Instalar { paso, .. }) if !matches!(paso, Instalacion::Mirando))
    });
    assert!(matches!(b.paso(), Some(Instalacion::Lista(p)) if p.firma == Firma::Anonima));
    let donde = b.aplicaciones();
    assert_eq!(
        std::fs::read_dir(&donde).expect("carpeta").count(),
        0,
        "nada hasta que diga que sí"
    );
    instalar_ya(&mut b.s);
    b.hasta("instalarse", |s| {
        matches!(
            &s.dialogo,
            Some(Dialogo::Instalar {
                paso: Instalacion::Hecha(_),
                ..
            })
        )
    });
    let puesta = donde.join("Faro.app");
    assert!(puesta.is_dir());
    let marca = undaload_engines::cuarentena::Cuarentena::nueva(&donde)
        .marca(&puesta)
        .expect("se lee");
    assert!(
        marca.is_some(),
        "macOS la revisa al abrirla por primera vez"
    );
    b.s.dialogo = None;
    b.hasta("saber que está", |s| visto::ya_puesta(s, ID).is_some());
    assert_eq!(boton(&b.s), (Que::AbrirApp, "Abrir".into()));

    // Llega otra más nueva: la misma descarga, con otro contenido.
    b.imagen("2.0");
    b.s.programas.soltar(ID);
    visto::revisar(&mut b.s);
    b.hasta("volver a mirarla", |s| {
        visto::mirado(s, ID)
            .and_then(|m| m.app()?.version.clone())
            .as_deref()
            == Some("2.0")
    });
    assert_eq!(boton(&b.s), (Que::Instalar, "Actualizar".into()));

    // La quita la persona por su cuenta: vuelve a ofrecerse instalarla.
    std::fs::remove_dir_all(&puesta).expect("quitar");
    entregar::hacer(&mut b.s, ID, Que::AbrirApp, &mut Tx::default());
    assert!(
        b.s.aviso
            .as_ref()
            .is_some_and(|a| a.texto.contains("Ya no está"))
    );
    b.hasta("darse cuenta", |s| visto::ya_puesta(s, ID).is_none());
    assert_eq!(boton(&b.s), (Que::Instalar, "Instalar".into()));
    assert_eq!(
        std::fs::read_dir(b.base.join("tmp")).map_or(0, |d| d.count()),
        0
    );
}

/// Se cierra la app con la pregunta de instalar delante, que tiene la imagen puesta.
#[test]
fn al_cerrar_la_app_no_queda_ninguna_imagen_puesta() {
    let mut b = Banco::con("cerrar", EngineKind::Rqbit, "1.0");
    b.hasta("saber qué trae", |s| visto::mirado(s, ID).is_some());
    let abiertas = |b: &Banco| std::fs::read_dir(b.base.join("tmp")).map_or(0, |d| d.count());
    assert_eq!(abiertas(&b), 0, "se expulsa en cuanto se ha mirado");
    entregar::hacer(&mut b.s, ID, Que::Instalar, &mut Tx::default());
    b.hasta("preguntar", |s| {
        matches!(
            &s.dialogo,
            Some(Dialogo::Instalar {
                paso: Instalacion::Lista(_),
                ..
            })
        )
    });
    assert_eq!(abiertas(&b), 1);
    b.s.entorno.cierre()();
    assert_eq!(abiertas(&b), 0);
}

/// Se pregunta qué hay en Aplicaciones, la persona quita la app y se pregunta otra vez: la primera respuesta, que tarda
/// más, no puede devolver el «Abrir» de una que ya no está.
#[test]
fn lo_que_se_contesta_tarde_no_tapa_lo_ultimo_que_se_sabe() {
    let mut s = con("Faro.dmg", EngineKind::Rqbit);
    let faro = Puesta {
        ruta: "/no/hay/Faro.app".into(),
        version: Some("2.0".into()),
        equipo: Some("AAAAAAAAAA".into()),
    };
    let trae = mirado(Trae::App(Box::new(app())));
    visto::de_muestra(&mut s, ID, trae, Some(faro.clone()));
    assert_eq!(boton(&s), (Que::AbrirApp, "Abrir".into()));

    s.programas.pregunta.set(2);
    let con_ella = [("org.faro".to_owned(), faro)].into();
    visto::recibir(&mut s, visto::Noticia::Puestas(2, [].into()));
    visto::recibir(&mut s, visto::Noticia::Puestas(1, con_ella));
    assert_eq!(boton(&s), (Que::Instalar, "Instalar".into()));
}

/// Lo de otro día se recuerda; si el archivo ha cambiado, se mira otra vez.
#[test]
fn lo_mirado_se_recuerda_mientras_sea_el_mismo_archivo() {
    let mut b = Banco::con("recuerdo", EngineKind::Rqbit, "1.0");
    let dmg = b.base.join("Faro.dmg");
    let d = undaload_engines::store::Descarga {
        infohash: ID.into(),
        nombre: "Faro.dmg".into(),
        motor: EngineKind::Rqbit,
        estado: undaload_engines::EstadoDescarga::Completada,
        progreso: 100.0,
        tamano: None,
        ruta: Some(dmg.display().to_string()),
    };
    b.s.entorno.motores().store().alta(&d).expect("alta");
    b.s.registro.push(d);
    b.hasta("saber qué trae", |s| visto::mirado(s, ID).is_some());
    let otra_vez = |b: &mut Banco| {
        b.s.programas = visto::Programas::default();
        // Sin análisis no se mira nada: lo que salga es lo guardado.
        b.s.verificaciones.clear();
        visto::empezar(&mut b.s);
    };
    otra_vez(&mut b);
    b.hasta("leer lo guardado", |s| visto::mirado(s, ID).is_some());
    b.imagen("2.0");
    otra_vez(&mut b);
    let limite = Instant::now() + Duration::from_millis(400);
    while Instant::now() < limite {
        runtime::poll(&mut b.s, 0.0, &mut Tx::default());
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        visto::mirado(&b.s, ID).is_none(),
        "lo de antes no dice nada de este"
    );
}

/// «Instálalo», con uno que llegó por torrent y sin firma: se pregunta en el cuadro, y ya puesto lo dice.
#[test]
fn undine_tambien_lo_instala_y_sabe_si_ya_esta() {
    use undaload_brain::acciones::Faena;
    let mut b = Banco::con("undine", EngineKind::Rqbit, "1.0");
    b.hasta("saber qué trae", |s| visto::mirado(s, ID).is_some());
    let sobre = |que| [((ID.to_owned(), "Faro".to_owned()), que)];
    let id = crate::encargo::proponer(&mut b.s, &sobre(Faena::Instalar)).expect("se puede");
    crate::encargo::aceptar(&mut b.s, id);
    b.hasta("preguntar", |s| {
        matches!(
            &s.dialogo,
            Some(Dialogo::Instalar {
                paso: Instalacion::Lista(_),
                ..
            })
        )
    });
    instalar_ya(&mut b.s);
    b.hasta("saber que está", |s| visto::ya_puesta(s, ID).is_some());
    let no = crate::encargo::se_puede(&b.s, &sobre(Faena::Instalar)).expect_err("ya está");
    assert!(no.contains("Ya la tienes"), "{no}");
    assert!(crate::encargo::se_puede(&b.s, &sobre(Faena::Abrir)).is_ok());

    // Y si no va en este Mac, dice por qué.
    let mut vieja = app();
    vieja.minimo = Some("99.0".into());
    visto::de_muestra(&mut b.s, ID, mirado(Trae::App(Box::new(vieja))), None);
    b.s.programas.sin_puestas();
    let no = crate::encargo::se_puede(&b.s, &sobre(Faena::Instalar)).expect_err("no va");
    assert!(no.contains("macOS 99.0"), "{no}");
}

/// En un torrent con más cosas, el paquete es uno de sus archivos.
#[test]
fn en_una_carpeta_se_instala_el_que_viene_dentro() {
    let mut b = Banco::con("carpeta", EngineKind::Rqbit, "1.0");
    let baja = b.base.join("Faro para Mac");
    std::fs::create_dir_all(&baja).expect("carpeta");
    std::fs::rename(b.base.join("Faro.dmg"), baja.join("Faro.dmg")).expect("mover");
    std::fs::write(baja.join("leeme.txt"), "hola").expect("texto");
    b.s.transferencias[0].ruta = Some(baja);
    b.s.visor.trae.insert(ID.into(), Especie::Programa);
    b.hasta("saber qué trae", |s| visto::mirado(s, ID).is_some());
    entregar::hacer(&mut b.s, ID, Que::Instalar, &mut Tx::default());
    b.hasta("preguntar", |s| {
        matches!(&s.dialogo, Some(Dialogo::Instalar { paso, .. }) if !matches!(paso, Instalacion::Mirando))
    });
    assert!(matches!(b.paso(), Some(Instalacion::Lista(p)) if p.nombre == "Faro"));
}

/// El aviso de que ha terminado espera a saber qué trae, y lleva el botón que toca.
#[test]
fn el_aviso_de_terminada_ofrece_lo_que_toca() {
    use crate::avisos_del_mac::{Boton, de_descarga};
    let botones = |s: &State| de_descarga(s, ID, "Descarga terminada", "Faro").botones;
    let mut s = con("Faro.dmg", EngineKind::Rqbit);
    assert_eq!(botones(&s), [Boton::Finder], "aún no se sabe qué trae");
    visto::de_muestra(&mut s, ID, mirado(Trae::App(Box::new(app()))), None);
    assert_eq!(botones(&s), [Boton::Instalar, Boton::Finder]);
    let suya = puesta("1.0", Some("AAAAAAAAAA"));
    visto::de_muestra(&mut s, ID, mirado(Trae::App(Box::new(app()))), Some(suya));
    assert_eq!(botones(&s), [Boton::Actualizar, Boton::Finder]);
    let suya = puesta("2.0", Some("AAAAAAAAAA"));
    visto::de_muestra(&mut s, ID, mirado(Trae::App(Box::new(app()))), Some(suya));
    assert_eq!(botones(&s), [Boton::Programa, Boton::Finder]);
    // El botón se busca por su nombre: no puede perderse al cambiar de idioma.
    let suya = puesta("1.0", Some("AAAAAAAAAA"));
    visto::de_muestra(&mut s, ID, mirado(Trae::App(Box::new(app()))), Some(suya));
    for idioma in undaload_idioma::Idioma::TODOS {
        undaload_idioma::con(idioma, || {
            assert_eq!(botones(&s), [Boton::Actualizar, Boton::Finder]);
            let libro = con("Quijote.epub", EngineKind::Rqbit);
            assert_eq!(botones(&libro), [Boton::Leer, Boton::Finder]);
        });
    }

    let mut b = Banco::con("aviso", EngineKind::Rqbit, "1.0");
    b.hasta("leer lo guardado", |s| {
        visto::se_va_a_saber(s, ID) || visto::mirado(s, ID).is_some()
    });
    crate::avisos_del_mac::al_terminar(&mut b.s, vec![(ID.into(), "Faro.dmg".into())]);
    b.hasta("saber qué trae", |s| visto::mirado(s, ID).is_some());
    b.hasta("contarlo", |s| s.por_contar.is_empty());
}

/// Montar una imagen tarda. Si entre tanto vuelve a bajar otra cosa con el mismo identificador, lo de antes no vale.
#[test]
fn lo_que_se_miro_antes_de_volver_a_bajarla_no_se_queda() {
    let mirado = |paquete: &str| {
        visto::Visto::Hay(std::sync::Arc::new(undaload_engines::programa::Mirado {
            paquete: paquete.into(),
            suelta: false,
            trae: undaload_engines::programa::Trae::Nada,
            cosas: Vec::new(),
            mas: 0,
            icono: None,
        }))
    };
    let mut s = State::default();
    s.programas.de_prueba(ID, 1);
    s.programas.soltar(ID);
    assert!(!visto::mirando(&s, ID), "se puede volver a mirar");
    s.programas.de_prueba(ID, 2);
    visto::recibir(
        &mut s,
        visto::Noticia::Mirado(1, ID.to_owned(), mirado("vieja")),
    );
    assert!(visto::mirado(&s, ID).is_none(), "ha pisado a la nueva");
    assert!(visto::mirando(&s, ID), "la nueva sigue mirándose");
    visto::recibir(
        &mut s,
        visto::Noticia::Mirado(2, ID.to_owned(), mirado("nueva")),
    );
    assert_eq!(
        visto::mirado(&s, ID).expect("está").paquete,
        Path::new("nueva")
    );
    assert!(!visto::mirando(&s, ID));
}

/// En la ficha de un programa de Homebrew ponía «Instalar» también con él puesto y al día.
#[test]
fn de_uno_de_homebrew_se_sabe_si_ya_esta_puesto_y_si_hay_otro() {
    let catalogo = r#"[{"token":"openttd","name":["OpenTTD"],"homepage":"https://www.openttd.org/","version":"16.0","artifacts":[{"app":["OpenTTD.app"]}]},{"token":"otro","name":["OpenTTD"],"homepage":"https://ejemplo.org/","artifacts":[{"app":["Otro.app"]}]}]"#;
    let casks = undaload_sources::homebrew_casks::parse_catalogo(catalogo).expect("catálogo");
    let (openttd, otro) = (casks[0].proyecto.clone(), casks[1].proyecto.clone());
    let mut s = State::default();
    assert!(visto::instalada_de(&s, &openttd).is_none(), "sin catálogo");
    s.entorno.infra().con_casks(casks);
    assert!(visto::instalada_de(&s, &openttd).is_none(), "sin poner");
    s.instaladas = vec![Instalada {
        ruta: "/Applications/OpenTTD.app".into(),
        identificador: "org.openttd.openttd".into(),
        nombre: "OpenTTD".into(),
        version: Some("15.3".into()),
        equipo: None,
        descarga: None,
    }];
    let suya = visto::instalada_de(&s, &openttd).expect("la suya");
    assert!(visto::hay_otra("16.0", suya.version.as_deref()));
    assert!(
        visto::instalada_de(&s, &otro).is_none(),
        "llamarse igual no basta"
    );
    assert!(!visto::hay_otra("16.0", Some("16.0")));
    assert!(!visto::hay_otra("última", Some("16.0")) && !visto::hay_otra("16.0", None));
}

/// Seis de GitHub con el mismo aspecto que los de verdad, en su orden.
fn seis_de_github() -> State {
    use undaload_sources::{SourceKind, abierto::Proyecto};
    let resultados = (0..6)
        .map(|i| {
            crate::consultor::de_proyecto(Proyecto {
                forja: SourceKind::GitHub,
                id: format!("ana/faro-{i}"),
                autor: "ana".into(),
                nombre: format!("faro-{i}"),
                descripcion: "Un programa para macOS".into(),
                estrellas: 900 - i,
                licencia: Some("MIT".into()),
                lenguaje: Some("Swift".into()),
                actualizado: Some(1_797_845_340),
                archivado: false,
                web: format!("https://github.com/ana/faro-{i}"),
                rama: "main".into(),
            })
        })
        .collect();
    let mut s = State {
        resultados,
        ..State::default()
    };
    s.reagrupar();
    s
}

fn publica(archivos: &[&str]) -> Option<undaload_sources::abierto::Version> {
    let archivo = |nombre: &&str| undaload_sources::abierto::Adjunto {
        nombre: (*nombre).to_owned(),
        url: format!("https://github.com/ana/faro/releases/download/1.0/{nombre}"),
        tamano: Some(9_000_000),
        sha256: None,
        git: None,
    };
    Some(undaload_sources::abierto::Version {
        etiqueta: "1.0".into(),
        fecha: None,
        archivos: archivos.iter().map(archivo).collect(),
    })
}

#[test]
fn se_pregunta_por_los_cinco_primeros_y_por_ninguno_dos_veces() {
    let mut s = seis_de_github();
    let faltan = super::de_paso::los_que_faltan(&s);
    let preguntar: Vec<bool> = faltan.iter().map(|f| f.preguntar).collect();
    assert_eq!(preguntar, [true, true, true, true, true, false]);
    // Del que ya se sabe no se pregunta, y no se busca otro en su lugar.
    let clave = faltan[0].clave.clone();
    super::de_paso::recibir(&mut s, Some((clave.clone(), None)));
    let faltan = super::de_paso::los_que_faltan(&s);
    assert!(faltan.iter().all(|f| f.clave != clave));
    assert_eq!(faltan.iter().filter(|f| f.preguntar).count(), 4);
    // Lo que ha dicho su ficha manda sobre lo que llegue después por aquí.
    let otra = faltan[0].clave.clone();
    s.versiones
        .insert(otra.clone(), Some(Err("no contesta".into())));
    super::de_paso::recibir(&mut s, Some((otra.clone(), publica(&["faro.dmg"]))));
    assert!(matches!(s.versiones.get(&otra), Some(Some(Err(_)))));
}

/// Un cask sin huella, o en un formato que no se sabe abrir: «Descargar» acababa siempre en error. Los que son solo para
/// Intel no: su instalador es el que hay, y se pone.
#[test]
fn de_lo_que_homebrew_no_deja_comprobar_se_va_a_su_web() {
    let cuerpo = r#"[
        {"token":"sin-huella","name":["Escota"],"homepage":"https://escota.example/","url":"https://escota.example/a.dmg","version":"7.2","sha256":"no_check"},
        {"token":"raro","name":["Raro"],"homepage":"https://raro.example/","url":"https://raro.example/a.tar.gz","version":"1.0","sha256":"HUELLA"},
        {"token":"intel","name":["Intel"],"homepage":"https://intel.example/","url":"https://intel.example/a.dmg","version":"1.0","sha256":"HUELLA","caveats_rosetta":true},
        {"token":"paquete","name":["Paquete"],"homepage":"https://paquete.example/","url":"https://paquete.example/a.pkg","version":"1.0","sha256":"HUELLA"}
    ]"#;
    let casks = undaload_sources::homebrew_casks::parse_catalogo(
        &cuerpo.replace("HUELLA", &"a".repeat(64)),
    );
    let casks = casks.expect("catálogo");
    let s = State::default();
    let filas: Vec<_> = casks
        .iter()
        .map(|c| crate::consultor::de_proyecto(c.proyecto.clone()))
        .collect();
    s.entorno.infra().con_casks(casks);
    let toca: Vec<_> = filas.iter().map(|r| visto::que_toca(&s, r)).collect();
    let web = |url: &str| Some(visto::Toca::Web(url.to_owned()));
    assert_eq!(
        toca,
        [
            web("https://escota.example/"),
            web("https://raro.example/"),
            Some(visto::Toca::Instalar),
            Some(visto::Toca::Descargar),
        ]
    );
    // Mientras no se conoce su catálogo no se dice que no haya nada.
    let s = State::default();
    assert_eq!(visto::que_toca(&s, &filas[0]), Some(visto::Toca::Descargar));
}

/// Lo que no sirve en este Mac iba mezclado con lo que sí. Va al final, sin que salte lo que ya se está mirando.
#[test]
fn el_que_no_publica_nada_para_mac_va_al_final_al_ordenar() {
    use undaload_sources::Category;
    let buscando = |texto: &str| {
        let mut s = seis_de_github();
        s.busqueda = Some(crate::state::Busqueda {
            id: 1,
            texto: texto.into(),
            categoria: Some(Category::Programas),
            brutos: std::mem::take(&mut s.resultados),
            ..crate::state::Busqueda::default()
        });
        s.reordenar();
        s
    };
    let claves = |s: &State| -> Vec<String> {
        s.resultados
            .iter()
            .map(crate::state::Resultado::clave)
            .collect()
    };
    let de_linux = || Some(Ok(publica(&["faro-1.0-linux-x86_64.tar.gz"])));
    let mut s = buscando("faro");
    let antes = claves(&s);
    assert_eq!(antes.len(), 6);
    s.versiones.insert(antes[0].clone(), de_linux());
    // El de Intel sí sirve: no se mueve.
    let de_intel = publica(&["faro-1.0-macos-x86_64.dmg"]);
    s.versiones.insert(antes[1].clone(), Some(Ok(de_intel)));
    s.reordenar();
    let mut despues = antes.clone();
    despues.rotate_left(1);
    assert_eq!(claves(&s), despues);
    // Por otro orden, manda ese orden.
    s.orden = crate::state::Orden::Compartidos;
    s.soltar_orden();
    let por_gente = claves(&s);
    s.versiones.clear();
    s.soltar_orden();
    assert_eq!(claves(&s), por_gente);
    // Con la lista ya quieta no salta: va a su sitio al volver a ordenarla.
    let mut s = buscando("faro");
    s.busqueda.as_mut().expect("hay").asentada = true;
    s.reordenar();
    s.versiones.insert(antes[0].clone(), de_linux());
    s.reordenar();
    assert_eq!(claves(&s), antes);
    s.soltar_orden();
    assert_eq!(claves(&s), despues);
    // Pidiéndolo para Linux es justo lo que se quiere.
    let mut s = buscando("faro linux");
    let antes = claves(&s);
    s.versiones.insert(antes[0].clone(), de_linux());
    s.reordenar();
    assert_eq!(claves(&s), antes);
}

#[test]
fn del_que_solo_se_descarga_se_dice_por_que() {
    let mut s = seis_de_github();
    let r = s.resultados[0].clone();
    assert_eq!(
        visto::por_que_se_descarga(&s, &r),
        "Aún no se sabe si se instala solo"
    );
    assert!(!visto::solo_codigo(&s, &r));
    assert_eq!(visto::que_le_falta(&s, &r), None, "aún no se sabe");
    for (version, dicho, codigo, falta) in [
        (None, "Trae el código, no un programa", true, "Solo código"),
        (
            publica(&[]),
            "Trae el código, no un programa",
            true,
            "Solo código",
        ),
        (
            publica(&["faro-1.0-windows-x64.exe"]),
            "No tiene versión para Mac: se descarga su código",
            true,
            "Solo código",
        ),
        (
            publica(&["faro-1.0-macos-arm64.tar.gz"]),
            "No viene como una app que se instale sola",
            false,
            "No se instala solo",
        ),
        (
            publica(&["faro-1.0-macos-x86_64.dmg"]),
            "Para Mac solo publica una versión de Intel: es la que se descarga",
            false,
            "Es para Intel",
        ),
    ] {
        s.versiones.insert(r.clave(), Some(Ok(version)));
        assert_eq!(visto::por_que_se_descarga(&s, &r), dicho);
        assert_eq!(visto::solo_codigo(&s, &r), codigo, "{dicho}");
        assert_eq!(visto::que_le_falta(&s, &r), Some(falta), "{dicho}");
        assert_eq!(
            visto::que_toca(&s, &r),
            Some(visto::Toca::Descargar),
            "{dicho}"
        );
    }
    s.versiones
        .insert(r.clave(), Some(Ok(publica(&["faro-1.0-macos-arm64.dmg"]))));
    assert_eq!(visto::que_toca(&s, &r), Some(visto::Toca::Instalar));
}
