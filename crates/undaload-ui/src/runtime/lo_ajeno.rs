//! Lo que es de la persona no se toca, y lo que trae malware no vuelve a parecer una descarga normal.
//! Con el motor de verdad y la misma vigilancia que lleva la app, también al reabrirla.

use super::*;
use rune::{App, Env};
use std::os::unix::fs::PermissionsExt as _;
use std::time::Instant;
use undaload_engines::compartir::OpcionesCompartir;

/// El analizador lo aparta solo por el nombre: no hacen falta firmas.
pub(super) const MALO: &str = "vídeo.mp4.exe";
pub(super) const DISFRAZADO: &[u8] = b"MZ\x90\0 programa";

pub(super) struct Casa {
    pub(super) base: PathBuf,
}

impl Casa {
    pub(super) fn nueva(que: &str) -> Self {
        let base =
            std::env::temp_dir().join(format!("undaload-ajeno-{que}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("bajadas")).expect("bajadas");
        Self {
            base: base.canonicalize().expect("base"),
        }
    }

    pub(super) fn bajadas(&self) -> PathBuf {
        self.base.join("bajadas")
    }

    /// La app recién abierta sobre estos datos, con lo que mira las descargas en marcha.
    pub(super) fn abrir(&self) -> State {
        let mut s = State {
            entorno: Entorno::en(&self.base.join("datos"), &self.bajadas()).expect("entorno"),
            ..State::default()
        };
        // Sin instalar nada: el antivirus que falta no se espera.
        s.entorno.componentes = None;
        conectar(&mut s, Arc::new(|| ()));
        vigilar(&s.entorno, s.asistente.clone());
        s
    }
}

impl Drop for Casa {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

pub(super) fn hasta(s: &mut State, que: &str, listo: impl Fn(&State) -> bool) {
    let limite = Instant::now() + Duration::from_secs(60);
    while !listo(s) {
        assert!(
            Instant::now() < limite,
            "{que}: {:?} {:?} {:?}",
            s.filas(),
            s.verificaciones,
            s.en_disco
        );
        std::thread::sleep(Duration::from_millis(30));
        poll(s, 0.0, &mut Tx::default());
    }
}

/// Unas vueltas más de la vigilancia, por si aún fuera a hacer algo.
pub(super) fn un_rato(s: &mut State) {
    let limite = Instant::now() + Duration::from_secs(5);
    while Instant::now() < limite {
        s.entorno.pulso.notify_one();
        std::thread::sleep(Duration::from_millis(100));
        poll(s, 0.0, &mut Tx::default());
    }
}

fn compartir(s: &State, ruta: &Path) -> String {
    let opciones = OpcionesCompartir {
        nombre: None,
        trackers: vec![],
        privado: false,
        en_ed2k: false,
        ..OpcionesCompartir::default()
    };
    let motores = s.entorno.motores.clone();
    let hecho = s
        .entorno
        .runtime
        .block_on(async move { motores.compartir(ruta, opciones).await });
    hecho.expect("compartir").infohash
}

/// Lo mismo, pero como si se hubiera bajado: nadie dice que sea de la persona.
pub(super) fn bajado(s: &State, ruta: &Path) -> String {
    let id = compartir(s, ruta);
    let store = s.entorno.motores.store();
    store.quitar_compartido_propio(&id).expect("como bajado");
    id
}

fn marcado(ruta: &Path) -> bool {
    let salida = std::process::Command::new("/usr/bin/xattr")
        .args(["-p", "com.apple.quarantine"])
        .arg(ruta)
        .output();
    salida.expect("xattr").status.success()
}

/// La pantalla de Descargas con lo que sabe `s`: lo que se lee en ella y las claves de sus botones.
pub(super) fn pantalla(s: &State) -> (Vec<String>, Vec<String>) {
    let app = App::new(crate::app_spec_aislada());
    let mut rt = app.headless_runtime((1120.0, 740.0), Env::default());
    let (propias, transferencias, registro, verificaciones, motores, apartados) = (
        s.propias.clone(),
        s.transferencias.clone(),
        s.registro.clone(),
        s.verificaciones.clone(),
        s.motores.clone(),
        s.apartados.clone(),
    );
    rt.update(move |s, _| {
        s.foco = None;
        s.pantalla = Pantalla::Descargas;
        s.propias = propias;
        s.transferencias = transferencias;
        s.registro = registro;
        s.verificaciones = verificaciones;
        s.motores = motores;
        s.apartados = apartados;
    });
    for _ in 0..3 {
        rt.frame(0.1);
    }
    let elementos = rt.elements();
    let textos = elementos.iter().filter_map(|e| e.text.clone()).collect();
    let etiquetas = elementos.iter().filter_map(|e| e.label.clone()).collect();
    (textos, etiquetas)
}

/// Dice qué archivo es malo y no lleva hasta él ni ofrece seguir.
pub(super) fn se_ve_el_malware(s: &State, cuando: &str) {
    let (textos, etiquetas) = pantalla(s);
    assert!(
        // Lo dice el título de la fila, con sus puntos leídos como espacios, o el aviso si venía dentro de otra cosa.
        textos.iter().any(|t| t.replace(' ', ".").ends_with(MALO))
            && textos.iter().any(|t| t.contains("Se apartó por malware")),
        "{cuando}: no lo dice: {textos:?}"
    );
    for no in [
        t!("Continuar"),
        t!("en el Finder"),
        t!("Más opciones"),
        t!("Reintentar"),
    ] {
        assert!(
            !etiquetas.iter().any(|t| t.contains(no)),
            "{cuando}: ofrece «{no}»: {etiquetas:?}"
        );
    }
}

pub(super) fn aislado(s: &State, id: &str) -> bool {
    matches!(s.verificaciones.get(id), Some(Verificacion::Hecha(r)) if r.aislados == [MALO])
}

/// A1: el torrent con malware se pausa, y ni en ese momento ni al reabrir es «En pausa · 100 %».
#[test]
fn un_torrent_con_malware_lo_dice_siempre_y_no_se_continua() {
    let casa = Casa::nueva("malo");
    let carpeta = casa.bajadas().join("obra");
    std::fs::create_dir_all(&carpeta).expect("carpeta");
    std::fs::write(carpeta.join(MALO), DISFRAZADO).expect("malo");
    std::fs::write(carpeta.join("nota.txt"), "hola").expect("nota");

    let mut s = casa.abrir();
    let id = bajado(&s, &carpeta);
    hasta(&mut s, "analizar", |s| aislado(s, &id));
    hasta(&mut s, "pausar", |s| {
        s.fila_por_id(&id)
            .is_some_and(|f| f.estado == EstadoDescarga::Pausada)
    });
    assert!(!carpeta.join(MALO).exists());
    se_ve_el_malware(&s, "recién visto");
    // Ni con «Continuar todas» ni pidiéndoselo al motor: volvería a bajarlo.
    seguir_todo(&mut s);
    un_rato(&mut s);
    let motores = s.entorno.motores.clone();
    let orden = s.entorno.runtime.block_on(motores.retomar(&id));
    assert!(orden.is_err(), "el motor lo continúa");
    drop(motores);
    drop(s);

    let mut s = casa.abrir();
    hasta(&mut s, "volver a abrir", |s| {
        s.fila_por_id(&id).is_some_and(|f| f.viva)
    });
    un_rato(&mut s);
    assert!(aislado(&s, &id), "{:?}", s.verificaciones);
    se_ve_el_malware(&s, "al reabrir");
    // Comprobar los datos y repetir el análisis, que es lo que hace la ficha, no lo convierte en limpio
    // aunque ya no conste entera.
    let motores = s.entorno.motores.clone();
    let entera = s.entorno.runtime.block_on(motores.comprobar_datos(&id));
    assert_eq!(entera.ok(), Some(false), "le falta lo que se apartó");
    s.entorno.por_repetir.lock().unwrap().push(id.clone());
    un_rato(&mut s);
    assert!(aislado(&s, &id), "{:?}", s.verificaciones);
    let fila = s.fila_por_id(&id).expect("fila");
    assert!(fila.progreso < 100.0 && fila.estado == EstadoDescarga::Pausada);
    se_ve_el_malware(&s, "tras comprobar los datos");
    seguir_todo(&mut s);
    un_rato(&mut s);
    let fila = s.fila_por_id(&id).expect("fila");
    assert_eq!(fila.estado, EstadoDescarga::Pausada, "vuelve a bajarlo");
}

/// A7: lo que se apartó ayer no es hoy un archivo perdido.
#[test]
fn al_reabrir_lo_aislado_sigue_aislado() {
    let casa = Casa::nueva("ayer");
    let mut s = casa.abrir();
    for motor in [EngineKind::Directa, EngineKind::Video] {
        let suya = casa.bajadas().join(format!("{motor:?}"));
        std::fs::create_dir_all(&suya).expect("carpeta");
        let ruta = suya.join(MALO);
        let ficha = Descarga {
            infohash: format!("{motor:?}"),
            nombre: MALO.into(),
            motor,
            estado: EstadoDescarga::Completada,
            progreso: 100.0,
            tamano: Some(12),
            ruta: Some(ruta.display().to_string()),
        };
        std::fs::write(&ruta, DISFRAZADO).expect("malo");
        s.entorno.motores.store().alta(&ficha).expect("alta");
        hasta(&mut s, "analizar", |s| aislado(s, &ficha.infohash));
        // Su motor la sigue dando por terminada.
        un_rato(&mut s);
        let store = s.entorno.motores.store();
        store
            .actualizar(&ficha.infohash, EstadoDescarga::Completada, 100.0)
            .expect("terminada");
    }
    drop(s);
    let mut s = casa.abrir();
    hasta(&mut s, "volver a abrir", |s| s.verificaciones.len() == 2);
    un_rato(&mut s);
    for id in ["Directa", "Video"] {
        assert!(aislado(&s, id), "{id}: {:?}", s.verificaciones);
    }
    se_ve_el_malware(&s, "al reabrir");
}

/// Quitarla mientras espera o se analiza: no queda nada de ella, ni en la lista ni en la base.
#[test]
fn quitarla_mientras_se_analiza_no_deja_rastro() {
    let casa = Casa::nueva("quitada");
    let ruta = casa.bajadas().join("nota.txt");
    std::fs::write(&ruta, "hola").expect("nota");
    let mut s = casa.abrir();
    let motores = s.entorno.motores.clone();
    let ocupado = s.entorno.runtime.block_on(TURNO_ANALISIS.acquire());
    let ficha = Descarga {
        infohash: "directa:quitada".into(),
        nombre: "nota.txt".into(),
        motor: EngineKind::Directa,
        estado: EstadoDescarga::Completada,
        progreso: 100.0,
        tamano: Some(4),
        ruta: Some(ruta.display().to_string()),
    };
    motores.store().alta(&ficha).expect("alta");
    let id = ficha.infohash.as_str();
    hasta(&mut s, "analizar", |s| s.verificaciones.contains_key(id));
    motores.store().quitar(id).expect("quitar");
    drop(ocupado);
    // Con el Mac cargado, el análisis que ya estaba empezado tarda en acabar.
    hasta(&mut s, "olvidarla", |s| s.verificaciones.is_empty());
    un_rato(&mut s);
    assert!(s.verificaciones.is_empty(), "{:?}", s.verificaciones);
    assert!(motores.store().veredictos(id).expect("leer").is_empty());
    assert!(motores.store().analisis(id).expect("leer").is_none());
    assert!(ruta.is_file());
}

/// A5 y A6: lo que se comparte suyo no se analiza, no se marca y no se ofrece tirarlo.
#[test]
fn lo_propio_no_se_analiza_ni_se_ofrece_tirarlo() {
    let casa = Casa::nueva("propio");
    let guion = casa.bajadas().join("guion.sh");
    std::fs::write(&guion, "#!/bin/sh\necho hola\n").expect("guion");
    std::fs::set_permissions(&guion, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    // Uno que el antivirus señalaría: tampoco se mueve de donde está.
    let suyo = casa.bajadas().join(MALO);
    std::fs::write(&suyo, DISFRAZADO).expect("suyo");
    let fuera = casa.base.join("Mis cosas/nota.txt");
    std::fs::create_dir_all(fuera.parent().expect("carpeta")).expect("carpeta");
    std::fs::write(&fuera, "mía").expect("fuera");

    let mut s = casa.abrir();
    let ids = [&guion, &suyo, &fuera].map(|r| compartir(&s, r));
    hasta(&mut s, "compartir", |s| {
        ids.iter().all(|id| {
            s.fila_por_id(id)
                .is_some_and(|f| f.estado == EstadoDescarga::Completada)
        })
    });
    un_rato(&mut s);
    assert!(s.verificaciones.is_empty(), "{:?}", s.verificaciones);
    assert!(suyo.is_file(), "se ha movido de su sitio");
    let permisos = std::fs::metadata(&guion).expect("guion").permissions();
    assert_eq!(permisos.mode() & 0o777, 0o755);
    assert!(!marcado(&guion) && !marcado(&suyo) && !marcado(&fuera));

    let (textos, etiquetas) = pantalla(&s);
    let dichas = textos.iter().filter(|t| *t == "Es tuyo: lo compartes");
    assert_eq!(dichas.count(), 3, "{textos:?}");
    assert!(
        etiquetas
            .iter()
            .any(|t| t.starts_with("Dejar de compartir"))
    );
    let suya = s.fila_por_id(&ids[0]).expect("fila");
    let pregunta = crate::entregar::quitar(&s, &suya);
    assert!(matches!(pregunta, Dialogo::Quitar { propia: true, .. }));
    assert!(encargo::proponer_sitio(&mut s).is_none(), "lo ofrece");
    let sobre = (ids[0].clone(), "guion.sh".to_owned());
    assert!(
        encargo::proponer(
            &mut s,
            &[(sobre, undaload_brain::acciones::Faena::Papelera)]
        )
        .is_err()
    );
    let motores = s.entorno.motores.clone();
    let orden = s
        .entorno
        .runtime
        .block_on(motores.quitar_con_archivos(&ids[0]));
    assert!(orden.is_err() && guion.is_file(), "{orden:?}");
}

/// El análisis de un torrent mira sus archivos y nada más de la carpeta.
#[test]
fn lo_que_hay_al_lado_de_un_torrent_no_se_mira() {
    let casa = Casa::nueva("vecino");
    let carpeta = casa.bajadas().join("obra");
    std::fs::create_dir_all(&carpeta).expect("carpeta");
    for nombre in ["uno.txt", "dos.txt"] {
        std::fs::write(carpeta.join(nombre), nombre).expect("suyo");
    }
    let mut s = casa.abrir();
    let id = compartir(&s, &carpeta);
    // Lo deja ahí la persona, y luego se analiza como algo bajado.
    let ajeno = carpeta.join(MALO);
    std::fs::write(&ajeno, DISFRAZADO).expect("ajeno");
    s.entorno
        .motores
        .store()
        .quitar_compartido_propio(&id)
        .expect("como bajado");
    hasta(&mut s, "analizar", |s| {
        matches!(s.verificaciones.get(&id), Some(Verificacion::Hecha(_)))
    });
    let Some(Verificacion::Hecha(r)) = s.verificaciones.get(&id) else {
        unreachable!("se acaba de mirar")
    };
    assert_eq!((r.analizados, r.aislados.len()), (2, 0), "{r:?}");
    assert!(ajeno.is_file() && !marcado(&ajeno));
}
