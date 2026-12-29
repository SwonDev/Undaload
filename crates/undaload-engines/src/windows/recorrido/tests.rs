//! El recorrido entero con un motor de mentira: aquí no se abre nada.

use super::*;
use crate::windows::arreglos::{self, Sintoma};
use crate::windows::pe::de_mentira;
use crate::windows::{Grafico, Senales};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::Mutex;

/// Lo que hace el motor de mentira.
#[derive(Default)]
struct DeMentira {
    /// Con qué se ha abierto cada vez.
    abierto: Mutex<Vec<(PathBuf, Como)>>,
    instalado: Mutex<Vec<(String, Como)>>,
    /// Lo que deja puesto un instalador, y si hace falta que se vea o que tenga red.
    deja: Option<&'static str>,
    hace_falta: Option<fn(&Como) -> bool>,
    /// Lo que pide el juego al cargarse.
    pide: Vec<Componente>,
    falta: Vec<String>,
    /// Con qué motor gráfico va; nada si con cualquiera.
    solo_con: Option<Grafico>,
    /// Con qué versión va; nada si con cualquiera.
    solo_en: Option<&'static str>,
    con_version: Mutex<Vec<String>>,
    nunca: bool,
    reglas: Vec<Regla>,
    /// Cuántas miradas dura abierto.
    dura: usize,
    miradas: Mutex<usize>,
    /// Las veces que se le han pedido fotos.
    fotos: Mutex<usize>,
}

fn escribir(r: &Path) {
    std::fs::create_dir_all(r.parent().expect("padre")).expect("carpeta");
    std::fs::write(r, de_mentira(0x8664, 2)).expect("escribir");
}

impl Motor for DeMentira {
    fn nombre(&self) -> &'static str {
        "De mentira"
    }

    fn detectar(&self, _: &[PathBuf]) -> crate::Result<Option<PathBuf>> {
        Ok(None)
    }

    fn comprobar(&self, _: &Path, programa: &Path) -> crate::Result<Dictamen> {
        let de_microsoft = programa.to_string_lossy().contains("redist");
        Ok(Dictamen {
            firmante: if de_microsoft {
                Firmante::De("Microsoft Corporation".into())
            } else {
                Firmante::Nadie
            },
            veredicto: if self.falta.is_empty() || de_microsoft {
                Veredicto::Puede
            } else {
                Veredicto::Falta(self.falta.clone())
            },
            pide: self.pide.clone(),
        })
    }

    fn reglas(&self, _: &Path) -> Vec<Regla> {
        self.reglas.clone()
    }

    fn version(&self, motor: &Path) -> Option<String> {
        let vieja = motor.to_string_lossy().contains("1.0.0");
        Some(if vieja { "1.0.0" } else { "1.0.1" }.to_owned())
    }

    fn probar(&self, _: &Path) -> crate::Result<()> {
        Ok(())
    }

    fn fotografiar(&self, _: &Lugar, _: &mut Marcha) -> Vec<PathBuf> {
        *self.fotos.lock().expect("fotos") += 1;
        Vec::new()
    }

    fn instalar(
        &self,
        _: &Path,
        lugar: &Lugar,
        cual: &Instalador,
        como: &Como,
    ) -> crate::Result<Marcha> {
        let nombre = cual
            .ruta
            .file_name()
            .expect("nombre")
            .to_string_lossy()
            .into_owned();
        assert!(cual.ruta.is_file(), "{nombre} no está");
        if nombre.starts_with("VC_redist") {
            let carpeta = if nombre.contains("x64") {
                "System32"
            } else {
                "SysWOW64"
            };
            escribir(
                &lugar
                    .comun()
                    .join("Windows")
                    .join(carpeta)
                    .join("msvcp140.dll"),
            );
        } else if let Some(deja) = self
            .deja
            .filter(|_| self.hace_falta.is_none_or(|f| f(como)))
        {
            escribir(&lugar.disco().join(deja));
        }
        self.instalado
            .lock()
            .expect("lista")
            .push((nombre, como.clone()));
        *self.miradas.lock().expect("miradas") = usize::MAX;
        Ok(Marcha::de_muestra())
    }

    fn abrir(
        &self,
        motor: &Path,
        _: &Lugar,
        programa: &Path,
        como: &Como,
    ) -> crate::Result<Marcha> {
        assert!(programa.is_file());
        self.abierto
            .lock()
            .expect("lista")
            .push((programa.to_owned(), como.clone()));
        let version = self.version(motor).expect("versión");
        self.con_version.lock().expect("lista").push(version);
        *self.miradas.lock().expect("miradas") = 0;
        Ok(Marcha::de_muestra())
    }

    fn verificar(&self, lugar: &Lugar, _: &mut Marcha) -> Senales {
        let mut miradas = self.miradas.lock().expect("miradas");
        if *miradas == usize::MAX {
            return Senales {
                salida: Some(0),
                ..Senales::default()
            };
        }
        *miradas += 1;
        let abierto = self.abierto.lock().expect("lista");
        let (_, como) = abierto.last().expect("abierto");
        let version = self.con_version.lock().expect("lista").last().cloned();
        let en_la_suya = self.solo_en.is_none_or(|v| version.as_deref() == Some(v));
        let va = !self.nunca && en_la_suya && self.solo_con.is_none_or(|g| como.grafico == Some(g));
        // Lo que le falta lo tiene que ver en su propio disco.
        let falta = self.pide.first().filter(|c| !c.puesto(lugar));
        Senales {
            vivo: *miradas <= self.dura.max(1),
            ventana: Some((960, 600)),
            con_ventana: Instant::now().checked_sub(Duration::from_secs(10)),
            pinta: va,
            caida: !va,
            falta: falta.map(|_| "msvcp140.dll".to_owned()),
            pide: falta.copied(),
            ..Senales::default()
        }
    }

    fn parar(&self, _: &mut Marcha) {}
}

/// Quien contesta: lo que se le ha dicho, y si no, que sí.
struct DeAqui {
    base: PathBuf,
    contesta: RefCell<VecDeque<Option<Respuesta>>>,
    dudas: RefCell<Vec<Duda>>,
    pasos: RefCell<Vec<Paso>>,
    /// Cuándo pide cerrarlo; nada si lo deja abierto.
    cierra: Cell<Option<Instant>>,
    con_motor: Cell<bool>,
    limpio: Cell<bool>,
    queda: Cell<u64>,
}

impl Quien for DeAqui {
    fn preguntar(&self, duda: Duda) -> Option<Respuesta> {
        self.dudas.borrow_mut().push(duda);
        self.contesta
            .borrow_mut()
            .pop_front()
            .unwrap_or(Some(Respuesta::Si))
    }

    fn contar(&self, paso: Paso) {
        self.pasos.borrow_mut().push(paso);
    }

    fn motor(&self) -> Result<Option<PathBuf>, String> {
        Ok(self
            .con_motor
            .get()
            .then(|| PathBuf::from("/Applications/Mast.app")))
    }

    fn motor_de(&self, version: &str) -> Option<PathBuf> {
        (version == "1.0.0").then(|| PathBuf::from("/guardadas/1.0.0/Mast.app"))
    }

    fn analizar(&self, carpeta: &Path) -> Result<(), String> {
        assert!(carpeta.is_dir());
        if self.limpio.get() {
            Ok(())
        } else {
            Err("trae un virus".into())
        }
    }

    fn sacar_disco(&self, imagen: &Path, destino: &Path) -> Result<(), String> {
        assert!(imagen.is_file());
        // Hace de disco una carpeta con su nombre, al lado.
        Lugar::traer(&imagen.with_extension("dentro"), destino).map_err(|e| e.to_string())
    }

    fn bajar(&self, paquete: &Paquete) -> Result<PathBuf, String> {
        let r = self.base.join("paquetes").join(paquete.nombre);
        escribir(&r);
        Ok(r)
    }

    fn parar(&self) -> bool {
        self.cierra.get().is_some_and(|t| Instant::now() >= t)
    }

    fn queda(&self) -> Option<u64> {
        Some(self.queda.get())
    }
}

impl DeAqui {
    fn nuevo(nombre: &str) -> Self {
        let base = std::env::temp_dir().join(format!(
            "undaload-recorrido-{nombre}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("carpeta");
        Self {
            base,
            contesta: RefCell::default(),
            dudas: RefCell::default(),
            pasos: RefCell::default(),
            cierra: Cell::new(None),
            con_motor: Cell::new(true),
            limpio: Cell::new(true),
            queda: Cell::new(1 << 40),
        }
    }

    /// Escribe algo en Descargas.
    fn baja(&self, ruta: &str, marca: &[u8]) -> PathBuf {
        let r = self.base.join("Descargas").join(ruta);
        std::fs::create_dir_all(r.parent().expect("padre")).expect("carpeta");
        std::fs::write(&r, [de_mentira(0x8664, 2), marca.to_vec()].concat()).expect("escribir");
        r
    }

    fn pedido(&self, ruta: &Path) -> Pedido {
        Pedido {
            titulo: "Faro".into(),
            ruta: ruta.to_owned(),
            lugar: Lugar::de(&self.base.join("juegos"), "faro"),
            plantilla: Lugar::plantilla(&self.base.join("juegos")),
            mac: EsteMac {
                macos: 27,
                memoria: 24,
            },
            puesto: None,
            probar: None,
            fotos: false,
            internet: false,
        }
    }

    fn puesto(&self) -> Option<Puesto> {
        self.pasos.borrow().iter().rev().find_map(|p| match p {
            Paso::Puesto(p) => Some(p.clone()),
            _ => None,
        })
    }

    fn dijo(&self, paso: &Paso) -> bool {
        self.pasos.borrow().contains(paso)
    }
}

impl Drop for DeAqui {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

fn se_cerro(fin: &Fin) -> bool {
    matches!(fin, Fin::Cerrado { caida: false, .. })
}

#[test]
fn un_programa_suelto_se_copia_se_pregunta_quien_lo_firma_y_se_abre_sin_red() {
    let (m, q) = (DeMentira::default(), DeAqui::nuevo("suelto"));
    let exe = q.baja("faro.exe", b"");
    q.baja("nomina.pdf", b"");
    assert!(se_cerro(&recorrer(&m, &q, q.pedido(&exe))));
    assert_eq!(
        *q.dudas.borrow(),
        [Duda::Firma {
            programa: "faro.exe".into(),
            firmante: Firmante::Nadie
        }]
    );
    let abierto = m.abierto.lock().expect("lista");
    let (programa, como) = abierto.last().expect("abierto");
    assert!(programa.starts_with(q.base.join("juegos")) && como.red == Red::Cerrada);
    assert!(!programa.with_file_name("nomina.pdf").exists());
    assert!(q.dijo(&Paso::Arranca { pinta: true }));
    assert!(exe.is_file(), "lo bajado sigue donde estaba");

    // Recién bajado, no se toma por una partida.
    let puesto = SystemTime::UNIX_EPOCH + Duration::from_secs(q.puesto().expect("puesto").desde);
    let lugar = Lugar::de(&q.base.join("juegos"), "faro");
    assert!(lugar.partidas(puesto).is_empty());

    // La segunda vez ya no pregunta nada.
    q.dudas.borrow_mut().clear();
    let pedido = Pedido {
        puesto: q.puesto(),
        ..q.pedido(&exe)
    };
    drop(abierto);
    assert!(se_cerro(&recorrer(&m, &q, pedido)));
    assert!(q.dudas.borrow().is_empty());
}

#[test]
fn sin_decir_que_si_a_quien_firma_no_se_abre_ni_queda_nada() {
    for no in [Some(Respuesta::No), None] {
        let (m, q) = (DeMentira::default(), DeAqui::nuevo("no"));
        let exe = q.baja("faro.exe", b"");
        q.contesta.borrow_mut().push_back(no);
        assert_eq!(recorrer(&m, &q, q.pedido(&exe)), Fin::Dejado);
        assert!(m.abierto.lock().expect("lista").is_empty());
        assert!(!q.base.join("juegos/faro").exists());
    }
}

#[test]
fn sin_motor_puesto_y_sin_quererlo_no_se_toca_nada() {
    let (m, q) = (DeMentira::default(), DeAqui::nuevo("sin-motor"));
    let exe = q.baja("faro.exe", b"");
    q.con_motor.set(false);
    assert_eq!(recorrer(&m, &q, q.pedido(&exe)), Fin::Dejado);
    assert!(!q.base.join("juegos").exists() && q.dudas.borrow().is_empty());
}

#[test]
fn lo_que_no_puede_ser_se_dice_antes_de_pedir_el_motor() {
    let (m, q) = (DeMentira::default(), DeAqui::nuevo("antes"));
    // Si llegara a pedirlo, acabaría en «Dejado».
    q.con_motor.set(false);
    let exe = q.baja("faro.exe", b"");
    let con = |cambia: &dyn Fn(&mut Pedido)| {
        let mut p = q.pedido(&exe);
        cambia(&mut p);
        recorrer(&m, &q, p)
    };
    assert_eq!(
        con(&|p| p.mac.macos = 26),
        Fin::Imposible(Motivo::Macos { pide: 27 })
    );
    let poca = con(&|p| {
        p.titulo = "Subnautica 2".into();
        p.mac.memoria = 8;
    });
    assert_eq!(poca, Fin::Imposible(Motivo::Memoria { pide: 12, hay: 8 }));
    assert_eq!(
        con(&|p| p.titulo = "Fall Guys".into()),
        Fin::Imposible(Motivo::Proteccion(None))
    );
    let foto = q.baja("foto.jpg", b"");
    assert_eq!(
        con(&|p| p.ruta.clone_from(&foto)),
        Fin::Imposible(Motivo::NoEsDeWindows)
    );
    q.queda.set(1 << 20);
    assert!(
        matches!(con(&|_| {}), Fin::Imposible(Motivo::Sitio { queda, .. }) if queda == 1 << 20)
    );
}

#[test]
fn un_instalador_dentro_de_un_disco_se_instala_en_silencio_y_sin_pantalla() {
    let m = DeMentira {
        deja: Some("Program Files/Faro/faro.exe"),
        ..DeMentira::default()
    };
    let q = DeAqui::nuevo("disco");
    let iso = q.baja("faro.iso", b"");
    q.baja("faro.dentro/setup.exe", b"Inno Setup");
    q.baja("faro.dentro/setup-1.bin", b"");
    assert!(se_cerro(&recorrer(&m, &q, q.pedido(&iso))));
    let instalado = m.instalado.lock().expect("lista");
    let (nombre, como) = &instalado[0];
    assert_eq!((instalado.len(), nombre.as_str()), (1, "setup.exe"));
    assert_eq!(
        (como.pantalla, como.red, como.reglas),
        (Pantalla::Cerrada, Red::Cerrada, Reglas::Apagadas)
    );
    assert!(como.argumentos.contains(&"/VERYSILENT".to_owned()));
    let puesto = q.puesto().expect("puesto");
    assert_eq!(puesto.programa, Path::new("Program Files/Faro/faro.exe"));
    let lugar = q.base.join("juegos/faro");
    assert!(
        !lugar.join("abierto-0").exists() && !lugar.join("contenedores/juego/Instalador").exists()
    );
}

#[test]
fn si_en_silencio_no_puede_se_ve_y_la_red_se_pregunta() {
    let con_red = DeMentira {
        deja: Some("Program Files/Faro/faro.exe"),
        hace_falta: Some(|c| c.pantalla == Pantalla::Abierta && c.red == Red::Internet),
        ..DeMentira::default()
    };
    let q = DeAqui::nuevo("con-red");
    let exe = q.baja("setup.exe", b"Nullsoft.NSIS");
    assert!(se_cerro(&recorrer(&con_red, &q, q.pedido(&exe))));
    assert_eq!(q.dudas.borrow().last(), Some(&Duda::InternetParaInstalar));
    let redes: Vec<_> = con_red
        .instalado
        .lock()
        .expect("lista")
        .iter()
        .map(|(_, c)| c.red)
        .collect();
    assert_eq!(redes, [Red::Cerrada, Red::Cerrada, Red::Internet]);
    // El juego, aun así, se abre sin ella.
    assert_eq!(
        con_red.abierto.lock().expect("lista")[0].1.red,
        Red::Cerrada
    );

    let q = DeAqui::nuevo("sin-red");
    let exe = q.baja("setup.exe", b"Nullsoft.NSIS");
    q.contesta
        .borrow_mut()
        .extend([Some(Respuesta::Si), Some(Respuesta::No)]);
    assert_eq!(
        recorrer(&con_red, &q, q.pedido(&exe)),
        Fin::Imposible(Motivo::NoSeInstala)
    );
}

#[test]
fn lo_de_microsoft_se_pregunta_una_vez_y_vale_para_el_siguiente() {
    let m = DeMentira {
        pide: vec![Componente::VisualCpp],
        ..DeMentira::default()
    };
    let q = DeAqui::nuevo("componente");
    let exe = q.baja("faro.exe", b"");
    assert!(se_cerro(&recorrer(&m, &q, q.pedido(&exe))));
    assert!(
        q.dudas
            .borrow()
            .contains(&Duda::Poner(Componente::VisualCpp))
    );
    assert_eq!(
        m.abierto.lock().expect("lista").len(),
        1,
        "se pone antes de abrirlo"
    );
    assert_eq!(
        q.puesto().expect("puesto").receta.componentes,
        [Componente::VisualCpp]
    );

    q.dudas.borrow_mut().clear();
    let otro = Pedido {
        lugar: Lugar::de(&q.base.join("juegos"), "otro"),
        ..q.pedido(&exe)
    };
    assert!(se_cerro(&recorrer(&m, &q, otro)));
    assert!(!q.dudas.borrow().iter().any(|d| matches!(d, Duda::Poner(_))));
}

#[test]
fn si_se_cae_con_un_motor_grafico_prueba_otro_y_se_acuerda() {
    let m = DeMentira {
        solo_con: Some(Grafico::Dxvk),
        ..DeMentira::default()
    };
    let q = DeAqui::nuevo("grafico");
    let exe = q.baja("faro.exe", b"");
    assert!(se_cerro(&recorrer(&m, &q, q.pedido(&exe))));
    assert!(q.dijo(&Paso::Abriendo {
        vez: 2,
        cambio: Some(Cambio::Pintar(Grafico::Dxvk))
    }));
    let puesto = q.puesto().expect("puesto");
    assert_eq!(puesto.receta.grafico, Some(Grafico::Dxvk));

    // La próxima vez, a la primera.
    m.abierto.lock().expect("lista").clear();
    let pedido = Pedido {
        puesto: Some(puesto),
        ..q.pedido(&exe)
    };
    assert!(se_cerro(&recorrer(&m, &q, pedido)));
    assert_eq!(m.abierto.lock().expect("lista").len(), 1);
}

#[test]
fn si_no_hay_manera_se_dice_y_no_se_insiste() {
    let m = DeMentira {
        nunca: true,
        ..DeMentira::default()
    };
    let q = DeAqui::nuevo("nunca");
    let exe = q.baja("faro.exe", b"");
    let fin = recorrer(&m, &q, q.pedido(&exe));
    assert!(
        matches!(&fin, Fin::NoHayManera { causa: Causa::SeCae, probadas } if probadas.len() == 3)
    );
    assert_eq!(m.abierto.lock().expect("lista").len(), 3);
    assert!(
        !q.pasos
            .borrow()
            .iter()
            .any(|p| matches!(p, Paso::Arranca { .. }))
    );

    let m = DeMentira {
        falta: vec!["ntdll.dll".into()],
        ..DeMentira::default()
    };
    let q = DeAqui::nuevo("falta");
    let exe = q.baja("faro.exe", b"");
    assert_eq!(
        recorrer(&m, &q, q.pedido(&exe)),
        Fin::Imposible(Motivo::Falta(vec!["ntdll.dll".into()]))
    );
    assert!(m.abierto.lock().expect("lista").is_empty());
}

#[test]
fn una_proteccion_del_nucleo_no_se_abre_ni_se_salta() {
    let (m, q) = (DeMentira::default(), DeAqui::nuevo("proteccion"));
    let exe = q.baja("juego/faro.exe", b"");
    q.baja("juego/BattlEye/BEService_x64.exe", b"");
    let carpeta = exe.parent().expect("carpeta");
    assert_eq!(
        recorrer(&m, &q, q.pedido(carpeta)),
        Fin::Imposible(Motivo::Proteccion(Some("BattlEye")))
    );
    assert!(m.abierto.lock().expect("lista").is_empty());
}

#[test]
fn a_solas_solo_si_lo_elige_la_persona_y_con_la_red_cerrada() {
    let regla = Regla {
        nombre: "ELDEN RING".into(),
        programas: vec!["eldenring.exe".into()],
        sin_conexion: true,
        juego: Some("Game/eldenring.exe".into()),
        ..Regla::default()
    };
    let m = DeMentira {
        reglas: vec![regla],
        ..DeMentira::default()
    };
    let q = DeAqui::nuevo("a-solas");
    let exe = q.baja("er/Game/eldenring.exe", b"");
    q.baja("er/start_protected_game.exe", b"");
    let carpeta = exe
        .parent()
        .and_then(Path::parent)
        .expect("carpeta")
        .to_owned();
    let pedido = || Pedido {
        titulo: "ELDEN RING".into(),
        internet: true,
        ..q.pedido(&carpeta)
    };
    q.contesta.borrow_mut().push_back(Some(Respuesta::No));
    assert_eq!(recorrer(&m, &q, pedido()), Fin::Dejado);
    assert_eq!(*q.dudas.borrow(), [Duda::SinConexion]);

    assert!(se_cerro(&recorrer(&m, &q, pedido())));
    let abierto = m.abierto.lock().expect("lista");
    let (programa, como) = &abierto[0];
    assert!(programa.ends_with("Game/eldenring.exe"));
    assert_eq!((como.red, como.reglas), (Red::Cerrada, Reglas::Valen));
    assert!(q.puesto().expect("puesto").sin_conexion);
}

#[test]
fn si_con_la_version_nueva_deja_de_ir_vuelve_a_la_suya_y_se_queda() {
    let m = DeMentira {
        solo_en: Some("1.0.0"),
        ..DeMentira::default()
    };
    let q = DeAqui::nuevo("version");
    let exe = q.baja("faro.exe", b"");
    // Sin haber ido nunca con otra, no hay a cuál volver.
    assert!(matches!(
        recorrer(&m, &q, q.pedido(&exe)),
        Fin::NoHayManera { .. }
    ));
    m.con_version.lock().expect("lista").clear();
    let iba = Puesto {
        version: Some("1.0.0".into()),
        ..q.puesto().expect("puesto")
    };
    let pedido = Pedido {
        puesto: Some(iba),
        ..q.pedido(&exe)
    };
    assert!(se_cerro(&recorrer(&m, &q, pedido)));
    assert_eq!(*m.con_version.lock().expect("lista"), ["1.0.1", "1.0.0"]);
    assert!(q.dijo(&Paso::Abriendo {
        vez: 2,
        cambio: Some(Cambio::Version("1.0.0".into()))
    }));
    assert_eq!(
        q.puesto().expect("puesto").receta.version.as_deref(),
        Some("1.0.0")
    );
}

#[test]
fn un_cambio_a_prueba_no_se_guarda_y_si_con_el_no_arranca_se_dice() {
    let m = DeMentira {
        solo_con: Some(Grafico::Dxvk),
        ..DeMentira::default()
    };
    let q = DeAqui::nuevo("a-prueba");
    let exe = q.baja("faro.exe", b"");
    assert!(se_cerro(&recorrer(&m, &q, q.pedido(&exe))));
    let puesto = q.puesto().expect("puesto");
    q.pasos.borrow_mut().clear();
    let con = |grafico| {
        let receta = Receta {
            grafico: Some(grafico),
            ..Receta::default()
        };
        let pedido = Pedido {
            puesto: Some(puesto.clone()),
            probar: Some((receta, Cambio::Pintar(grafico))),
            ..q.pedido(&exe)
        };
        recorrer(&m, &q, pedido)
    };
    assert!(se_cerro(&con(Grafico::Dxvk)));
    assert!(q.dijo(&Paso::Arranca { pinta: true }) && q.puesto().is_none());
    assert_eq!(con(Grafico::Mullion), Fin::ConEsoNo(Causa::SeCae));
}

#[test]
fn la_ventana_solo_se_mira_con_permiso_y_con_un_cambio_a_prueba() {
    let m = DeMentira {
        dura: usize::MAX - 1,
        ..DeMentira::default()
    };
    let q = DeAqui::nuevo("mirar");
    let exe = q.baja("faro.exe", b"");
    let miradas = |puesto: Option<Puesto>, probar, fotos| {
        *m.fotos.lock().expect("fotos") = 0;
        // Se cierra cuando ya ha dado tiempo a mirarla.
        q.cierra
            .set(Instant::now().checked_add(Duration::from_millis(400)));
        let pedido = Pedido {
            puesto,
            probar,
            fotos,
            ..q.pedido(&exe)
        };
        assert!(se_cerro(&recorrer(&m, &q, pedido)));
        *m.fotos.lock().expect("fotos")
    };
    assert_eq!(miradas(None, None, true), 0, "jugando no se mira");
    let puesto = q.puesto();
    let probar = Some((Receta::default(), Cambio::Pintar(Grafico::Dxvk)));
    assert_eq!(miradas(puesto.clone(), probar.clone(), false), 0);
    assert!(miradas(puesto, probar, true) >= 2);
}

#[test]
fn lo_que_no_sale_limpio_no_se_abre() {
    let (m, q) = (DeMentira::default(), DeAqui::nuevo("virus"));
    let exe = q.baja("faro.exe", b"");
    q.limpio.set(false);
    assert_eq!(
        recorrer(&m, &q, q.pedido(&exe)),
        Fin::Imposible(Motivo::Analisis("trae un virus".into()))
    );
    assert!(m.abierto.lock().expect("lista").is_empty() && q.dudas.borrow().is_empty());
}

/// Quien dice a todo que sí, con el Mast de verdad.
struct EnVivo {
    apps: PathBuf,
    base: PathBuf,
    dentro: tokio::runtime::Handle,
    cerrar: Cell<Option<Instant>>,
    despues: Cell<Duration>,
    puesto: RefCell<Option<Puesto>>,
    medido: RefCell<Option<Medidas>>,
    dudas: RefCell<Vec<Duda>>,
}

impl Quien for EnVivo {
    fn preguntar(&self, duda: Duda) -> Option<Respuesta> {
        println!("pregunta: {duda:?}");
        let cual = matches!(duda, Duda::Cual(_));
        self.dudas.borrow_mut().push(duda);
        Some(if cual {
            Respuesta::Este(0)
        } else {
            Respuesta::Si
        })
    }

    fn contar(&self, paso: Paso) {
        println!("paso: {paso:?}");
        match paso {
            Paso::Arranca { .. } => self
                .cerrar
                .set(Instant::now().checked_add(self.despues.get())),
            Paso::Puesto(p) => *self.puesto.borrow_mut() = Some(p),
            Paso::Medido(m) => *self.medido.borrow_mut() = Some(m),
            _ => {}
        }
    }

    fn motor(&self) -> Result<Option<PathBuf>, String> {
        crate::windows::mast::Mast::en(&self.base)
            .detectar(std::slice::from_ref(&self.apps))
            .map_err(|e| e.to_string())
    }

    fn motor_de(&self, _: &str) -> Option<PathBuf> {
        None
    }

    fn analizar(&self, _: &Path) -> Result<(), String> {
        Ok(())
    }

    fn sacar_disco(&self, _: &Path, _: &Path) -> Result<(), String> {
        Err("aquí no hay discos".into())
    }

    fn bajar(&self, paquete: &Paquete) -> Result<PathBuf, String> {
        let salida = crate::salida::Salida::default();
        self.dentro
            .block_on(comun::bajar(paquete, &self.base.join(".paquetes"), &salida))
            .map_err(|e| e.to_string())
    }

    fn parar(&self) -> bool {
        self.cerrar.get().is_some_and(|t| Instant::now() >= t)
    }

    fn queda(&self) -> Option<u64> {
        None
    }
}

/// Abre con el Mast de verdad lo que haya en `UNDALOAD_JUEGOS`, separado por «:», y lo cierra solo. Saca ventanas.
/// `UNDALOAD_MAST` es la carpeta en la que está `Mast.app`.
#[test]
#[ignore = "abre ventanas y necesita Mast"]
fn en_vivo_con_mast() {
    let apps = PathBuf::from(std::env::var_os("UNDALOAD_MAST").expect("UNDALOAD_MAST"));
    let juegos = std::env::var("UNDALOAD_JUEGOS").expect("UNDALOAD_JUEGOS");
    let base = std::env::temp_dir().join(format!("undaload-mast-{}", std::process::id()));
    let hilos = tokio::runtime::Runtime::new().expect("hilos");
    let _dentro = hilos.enter();
    for juego in juegos.split(':').map(Path::new) {
        let q = EnVivo {
            apps: apps.clone(),
            base: base.clone(),
            dentro: hilos.handle().clone(),
            cerrar: Cell::new(None),
            despues: Cell::new(Duration::from_secs(4)),
            puesto: RefCell::default(),
            medido: RefCell::default(),
            dudas: RefCell::default(),
        };
        let nombre = juego
            .file_stem()
            .expect("nombre")
            .to_string_lossy()
            .into_owned();
        println!("== {nombre}");
        let titulo = nombre
            .split(['-', '_'])
            .next()
            .unwrap_or_default()
            .to_owned();
        let pedido = Pedido {
            titulo,
            ruta: juego.to_owned(),
            lugar: Lugar::de(&base, &nombre),
            plantilla: Lugar::plantilla(&base),
            mac: EsteMac::este(),
            puesto: None,
            probar: None,
            fotos: false,
            internet: false,
        };
        let (lugar, mast) = (pedido.lugar.clone(), crate::windows::mast::Mast::en(&base));
        let fin = recorrer(&mast, &q, pedido.clone());
        println!("fin: {fin:?}");
        assert!(matches!(fin, Fin::Cerrado { .. }), "{nombre}: {fin:?}");
        assert!(!lugar.abierto(), "{nombre} sigue abierto");
        // Otra vez, con un cambio a prueba y mirando su ventana.
        let probar = arreglos::siguiente(Sintoma::Cuadros, &Receta::default(), &[], None, None);
        let pedido = Pedido {
            puesto: q.puesto.borrow_mut().take(),
            probar,
            fotos: true,
            ..pedido
        };
        q.cerrar.set(None);
        q.despues.set(Duration::from_secs(16));
        let fin = recorrer(&mast, &q, pedido);
        println!(
            "fin con el cambio: {fin:?}, medido: {:?}",
            q.medido.borrow()
        );
        assert!(!lugar.abierto(), "{nombre} sigue abierto");
        assert!(
            !lugar.fotos().exists()
                || std::fs::read_dir(lugar.fotos()).expect("fotos").count() == 0
        );
        assert!(matches!(q.dudas.borrow()[0], Duda::Firma { .. }));
    }
    let _ = std::fs::remove_dir_all(base);
}
