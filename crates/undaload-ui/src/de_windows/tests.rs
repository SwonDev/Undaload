use super::*;
use crate::runtime::Entorno;
use std::sync::Mutex;
use std::time::Duration;
use undaload_engines::verificacion::Resumen;
use undaload_engines::windows::mast::Regla;
use undaload_engines::windows::que_es::Instalador;
use undaload_engines::windows::{
    Como, Dictamen, Firmante, Grafico, Marcha as EnMarcha, Senales, Veredicto,
};
use undaload_engines::{EngineKind, EstadoDescarga, Transferencia};
use undaload_sistema::caja_windows::Red;

/// Un motor que no abre nada: hace como si.
#[derive(Default)]
struct DeMentira {
    puesto: Mutex<bool>,
    /// Con qué motor gráfico va; nada si con cualquiera.
    solo_con: Option<Grafico>,
    abierto: Mutex<Vec<Option<Grafico>>>,
    /// Con qué red se abrió cada vez.
    redes: Mutex<Vec<Red>>,
    cerrar: Mutex<bool>,
}

impl Motor for DeMentira {
    fn nombre(&self) -> &'static str {
        "De mentira"
    }

    fn detectar(&self, _: &[PathBuf]) -> undaload_engines::Result<Option<PathBuf>> {
        Ok(self
            .puesto
            .lock()
            .expect("puesto")
            .then(|| PathBuf::from("/Mast.app")))
    }

    fn comprobar(&self, _: &Path, _: &Path) -> undaload_engines::Result<Dictamen> {
        Ok(Dictamen {
            firmante: Firmante::Nadie,
            veredicto: Veredicto::Puede,
            pide: Vec::new(),
        })
    }

    fn reglas(&self, _: &Path) -> Vec<Regla> {
        Vec::new()
    }

    fn version(&self, _: &Path) -> Option<String> {
        Some("1.0.0".into())
    }

    fn probar(&self, _: &Path) -> undaload_engines::Result<()> {
        Ok(())
    }

    fn fotografiar(&self, _: &Lugar, _: &mut EnMarcha) -> Vec<PathBuf> {
        Vec::new()
    }

    fn instalar(
        &self,
        _: &Path,
        _: &Lugar,
        _: &Instalador,
        _: &Como,
    ) -> undaload_engines::Result<EnMarcha> {
        Ok(EnMarcha::de_muestra())
    }

    fn abrir(&self, _: &Path, l: &Lugar, _: &Path, c: &Como) -> undaload_engines::Result<EnMarcha> {
        // Por su cuenta, Mast pinta con Mullion.
        let con = c.grafico.unwrap_or(Grafico::Mullion).clave();
        std::fs::create_dir_all(l.ajustes())?;
        std::fs::write(l.ajustes().join("last-game.conf"), format!("got {con}\n"))?;
        self.abierto.lock().expect("lista").push(c.grafico);
        self.redes.lock().expect("redes").push(c.red);
        Ok(EnMarcha::de_muestra())
    }

    fn verificar(&self, _: &Lugar, _: &mut EnMarcha) -> Senales {
        let como = *self.abierto.lock().expect("lista").last().expect("abierto");
        let va = self.solo_con.is_none_or(|g| como == Some(g));
        Senales {
            vivo: !*self.cerrar.lock().expect("cerrar"),
            ventana: Some((960, 600)),
            con_ventana: Instant::now().checked_sub(Duration::from_secs(10)),
            pinta: va,
            caida: !va,
            ..Senales::default()
        }
    }

    fn parar(&self, _: &mut EnMarcha) {}
}

/// Un ejecutable de 64 bits con ventanas, sin nada que ejecutar.
fn exe() -> Vec<u8> {
    let mut b = vec![0; 512];
    b[..2].copy_from_slice(b"MZ");
    b[60] = 0x80;
    b[0x80..0x84].copy_from_slice(b"PE\0\0");
    b[0x84..0x86].copy_from_slice(&0x8664_u16.to_le_bytes());
    b[0x80 + 92] = 2;
    b
}

const ID: &str = "windows1";

struct Banco {
    s: State,
    base: PathBuf,
    motor: Arc<DeMentira>,
}

impl Drop for Banco {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

impl Banco {
    fn con(nombre: &str, motor: DeMentira) -> Self {
        let base = std::env::temp_dir().join(format!(
            "undaload-de-windows-{nombre}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        let ruta = base.join("bajadas/Juegos/Faro lejano.exe");
        std::fs::create_dir_all(ruta.parent().expect("padre")).expect("carpeta");
        std::fs::write(&ruta, exe()).expect("escribir");
        let motor = Arc::new(motor);
        let mut s = State {
            entorno: Entorno::en(&base.join("datos"), &base.join("bajadas"))
                .expect("entorno")
                .con_llavero_en_memoria()
                .sin_componentes(),
            ..State::default()
        };
        // Sin antivirus nada sale limpio: lo que se copia es lo que ya se dio por bueno.
        let huella = undaload_engines::hash::sha256_archivo(&ruta).expect("huella");
        s.entorno
            .motores()
            .store()
            .guardar_en_cache(
                &huella,
                undaload_engines::store::VeredictoMalware::Limpio,
                &["prueba".to_owned()],
            )
            .expect("caché");
        s.de_windows.motor = Some(motor.clone());
        s.transferencias = vec![Transferencia {
            infohash: ID.into(),
            nombre: "Faro lejano.exe".into(),
            progreso: 100.0,
            estado: EstadoDescarga::Completada,
            tamano: Some(512),
            motor: EngineKind::Directa,
            velocidad: None,
            restante: None,
            ruta: Some(ruta),
            subida: None,
            subido: None,
            pares: None,
            comprobando: false,
        }];
        s.verificaciones.insert(
            ID.into(),
            Verificacion::Hecha(Resumen {
                analizados: 1,
                ..Resumen::default()
            }),
        );
        Self { s, base, motor }
    }

    fn hasta(&mut self, que: &str, listo: impl Fn(&State) -> bool) {
        let limite = Instant::now() + Duration::from_secs(60);
        while !listo(&self.s) {
            let fase = partida_de(&self.s, ID).map(|p| p.fase.clone());
            let cuadro = &self.s.dialogo;
            assert!(
                Instant::now() < limite,
                "no llega: {que}, {fase:?}, {cuadro:?}"
            );
            runtime::poll(&mut self.s, 0.0, &mut rune::Tx::default());
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn pregunta(&mut self, que: fn(&Pregunta) -> bool) {
        self.hasta(
            "la pregunta",
            |s| matches!(partida_de(s, ID).map(|p| &p.fase), Some(Fase::Pregunta(p)) if que(p)),
        );
    }

    fn si(&mut self) {
        contestar(&mut self.s, ID, Respuesta::Si, &DeLaPersona::al_pulsar());
    }
}

fn abierto(s: &State) -> bool {
    matches!(
        partida_de(s, ID).map(|p| &p.fase),
        Some(Fase::Abierto { .. })
    )
}

#[test]
fn de_lo_bajado_a_jugar_y_solo_la_persona_dice_que_funciona() {
    let motor = DeMentira {
        puesto: Mutex::new(true),
        ..DeMentira::default()
    };
    let mut b = Banco::con("entero", motor);
    jugar(&mut b.s, ID);
    assert!(matches!(&b.s.dialogo, Some(Dialogo::DeWindows { id }) if id == ID));
    b.pregunta(|p| {
        matches!(
            p,
            Pregunta::Duda(Duda::Firma {
                firmante: Firmante::Nadie,
                ..
            })
        )
    });
    assert!(
        b.motor.abierto.lock().expect("lista").is_empty(),
        "sin su sí no se abre"
    );
    // Su botón dice lo que pasa al pulsarlo: con una pregunta delante, o ya abierto, no se juega otra vez.
    let boton = |s: &State| verbo(s, ID, Path::new("/"));
    assert_eq!(boton(&b.s), "Contestar");
    b.si();
    b.hasta("abrirse", |s| {
        abierto(s) && guardado(s, ID).is_some_and(|g| g.1.estado == Estado::Arranca)
    });
    assert_eq!(boton(&b.s), "Cómo va");
    assert_eq!(
        juego_va_a_ir(&b.s, ID),
        Situado::Arranca,
        "arrancar no es funcionar"
    );

    // Lo que diga el asistente no vale.
    assert!(DeLaPersona::en_su_mensaje(&Mensaje::nuevo(Rol::Asistente, "Funciona")).is_none());
    let suya =
        DeLaPersona::en_su_mensaje(&Mensaje::nuevo(Rol::Usuario, "va perfecto")).expect("suya");
    juego_funciona(&mut b.s, ID, true, &suya);
    assert_eq!(juego_va_a_ir(&b.s, ID), Situado::Funciona);

    *b.motor.cerrar.lock().expect("cerrar") = true;
    b.hasta("cerrarse", |s| !en_marcha(s, ID));
    assert_eq!(boton(&b.s), "Jugar");
    let jugado = &b.s.preferencias.tiempo_jugado[&tiempo_jugado::de_windows(ID)];
    assert_eq!(jugado.sesiones, 1);
    assert_eq!(juego_va_a_ir(&b.s, ID).clave(), "funciona");
}

#[test]
fn sin_mast_se_pregunta_y_decir_que_no_lo_deja_todo_como_estaba() {
    let mut b = Banco::con("sin-mast", DeMentira::default());
    jugar(&mut b.s, ID);
    b.pregunta(|p| *p == Pregunta::PonerMast);
    assert_eq!(juego_va_a_ir(&b.s, ID), Situado::SinMotor);
    contestar(&mut b.s, ID, Respuesta::No, &DeLaPersona::al_pulsar());
    b.hasta("dejarlo", |s| partida_de(s, ID).is_none());
    assert!(b.s.dialogo.is_none() && guardado(&b.s, ID).is_none());
    assert!(b.s.de_windows.poniendo.is_none());
}

#[test]
fn con_mast_recien_puesto_sigue_solo() {
    let mut b = Banco::con("recien", DeMentira::default());
    jugar(&mut b.s, ID);
    b.pregunta(|p| *p == Pregunta::PonerMast);
    // Como si ya se hubiera bajado y se estuviera instalando.
    b.s.de_windows.partidas.get_mut(ID).expect("en marcha").fase = Fase::PoniendoMast;
    b.s.de_windows.poniendo = Some(Poniendo::Instalando {
        descarga: "mast".into(),
        pregunta: false,
    });
    *b.motor.puesto.lock().expect("puesto") = true;
    let hecha = Instalacion::Hecha("/Applications/Mast.app".into());
    assert!(recibir_instalacion(&mut b.s, "mast", &hecha));
    assert!(
        !recibir_instalacion(&mut b.s, "mast", &hecha),
        "ya no es suya"
    );
    b.pregunta(|p| matches!(p, Pregunta::Duda(Duda::Firma { .. })));
}

/// Uno que ya está puesto y abierto.
fn puesto_y_abierto(nombre: &str, solo_con: Option<Grafico>) -> Banco {
    let motor = DeMentira {
        puesto: Mutex::new(true),
        solo_con,
        ..DeMentira::default()
    };
    let mut b = Banco::con(nombre, motor);
    jugar(&mut b.s, ID);
    b.pregunta(|p| matches!(p, Pregunta::Duda(_)));
    b.si();
    b.hasta("abrirse", |s| abierto(s) && guardado(s, ID).is_some());
    b
}

fn apuntes(s: &State) -> Vec<Fue> {
    guardado(s, ID).map_or_else(Vec::new, |(_, g)| g.apuntes.iter().map(|a| a.fue).collect())
}

fn receta(s: &State) -> Receta {
    guardado(s, ID).expect("puesto").1.puesto.receta.clone()
}

/// Pedido hablando, el modelo dice una vez qué se quiere. Preguntar, probar lo siguiente y volver a preguntar es cosa de la
/// app, y él solo vuelve para contarlo.
#[test]
fn hablando_la_receta_la_lleva_la_app() {
    use crate::agente::{self, espera_respuesta, pruebas::encargar};
    const PIDE: &[(&str, &str)] = &[(
        "juego_de_windows",
        r#"{"que":"reparar","id":"d1","le_pasa":"otro"}"#,
    )];
    let mut b = puesto_y_abierto("hablando", None);
    encargar(&mut b.s, "Faro lejano se ve a cuadros, arréglalo", PIDE);
    let pregunta = |b: &mut Banco, van: usize| {
        b.hasta("que pregunte cómo ha quedado", |s| {
            apuntes(s).len() == van && espera_respuesta(s).is_some()
        });
        let dicho = &b.s.mensajes.last().expect("la pregunta").texto;
        assert!(dicho.contains("¿Cómo ha quedado?"), "{dicho}");
        espera_respuesta(&b.s).expect("espera")
    };
    let id = pregunta(&mut b, 1);
    // Lo que ha escrito ella vale más que lo que entendió el modelo.
    let sintoma = partida_de(&b.s, ID).expect("abierta").sintoma;
    assert_eq!(sintoma, Some(Sintoma::Cuadros));
    agente::contestar(&mut b.s, id, "Sigue igual", true);
    let id = pregunta(&mut b, 2);
    agente::contestar(&mut b.s, id, "Ya va bien", true);
    assert_eq!(juego_va_a_ir(&b.s, ID), Situado::Funciona);
    b.hasta("que lo cuente", |s| {
        s.mensajes.last().is_some_and(|m| m.texto == "Terminado.")
    });
    assert_eq!(apuntes(&b.s), [Fue::Igual, Fue::Bien]);
}

/// Pidió jugar con el mando y se ve negro: se le pregunta qué le pasa, y no se le arregla el mando.
#[test]
fn hablando_se_arregla_lo_que_dice_que_falla_y_no_lo_que_nombra() {
    use crate::agente::{self, espera_respuesta, pruebas::encargar};
    const PIDE: &[(&str, &str)] = &[
        (
            "juego_de_windows",
            r#"{"que":"reparar","id":"d1","le_pasa":"mando"}"#,
        ),
        ("juego_de_windows", r#"{"que":"como_va","id":"d1"}"#),
    ];
    let pregunta = |b: &mut Banco, que: &str| {
        b.hasta(que, |s| {
            let ultimo = s.mensajes.last();
            espera_respuesta(s).is_some() && ultimo.is_some_and(|m| m.texto.contains(que))
        });
        espera_respuesta(&b.s).expect("espera")
    };
    let mut b = puesto_y_abierto("con-el-mando", None);
    encargar(&mut b.s, "Quiero jugar a Faro lejano con el mando", PIDE);
    let id = pregunta(&mut b, "¿Se ve, se oye y responde?");
    assert!(apuntes(&b.s).is_empty(), "sin una queja no se cambia nada");
    agente::contestar(&mut b.s, id, "No va bien", true);
    let id = pregunta(&mut b, "¿Qué le pasa al juego?");
    assert!(apuntes(&b.s).is_empty(), "no lo ha dicho: se le pregunta");
    agente::contestar(&mut b.s, id, "Se ve negro", true);
    pregunta(&mut b, "¿Cómo ha quedado?");
    let sintoma = partida_de(&b.s, ID).expect("abierta").sintoma;
    assert_eq!(sintoma, Some(Sintoma::Negro));

    // Y decir que va perfecto, en el idioma que sea, no lo reabre con un cambio.
    for (n, dice) in [
        "Va perfecto, el mando también",
        "It works great, the controller too",
        "很好，手柄也正常",
    ]
    .into_iter()
    .enumerate()
    {
        let mut b = puesto_y_abierto(&format!("va-perfecto-{n}"), None);
        encargar(&mut b.s, "¿Cómo va Faro lejano?", &PIDE[1..]);
        let id = pregunta(&mut b, "¿Se ve, se oye y responde?");
        agente::contestar(&mut b.s, id, dice, false);
        b.hasta("que lo cuente", |s| {
            s.mensajes.last().is_some_and(|m| m.texto == "Terminado.")
        });
        assert_eq!(juego_va_a_ir(&b.s, ID), Situado::Funciona, "{dice}");
        assert!(apuntes(&b.s).is_empty(), "{dice}");
        let veces = b.motor.abierto.lock().expect("lista").len();
        assert_eq!(veces, 1, "{dice}: no se abre otra vez");
    }
}

/// Si contesta en el cuadro del juego, la conversación sigue sin que lo repita. Y lo que se pulse después en una pregunta
/// que ya no toca no cambia nada.
#[test]
fn lo_contestado_en_su_cuadro_vale_para_la_conversacion() {
    use crate::agente::{espera_respuesta, pruebas::encargar};
    const PIDE: &[(&str, &str)] = &[("juego_de_windows", r#"{"que":"como_va","id":"d1"}"#)];
    let mut b = puesto_y_abierto("en-su-cuadro", None);
    encargar(&mut b.s, "¿Cómo va Faro lejano?", PIDE);
    b.hasta("que pregunte", |s| espera_respuesta(s).is_some());
    juego_funciona(&mut b.s, ID, true, &DeLaPersona::al_pulsar());
    b.hasta("que siga", |s| {
        s.mensajes.last().is_some_and(|m| m.texto == "Terminado.")
    });
    assert_eq!(juego_va_a_ir(&b.s, ID), Situado::Funciona);
}

#[test]
fn se_arregla_probando_de_una_en_una_y_solo_la_persona_lo_da_por_bueno() {
    let mut b = puesto_y_abierto("arreglar", None);
    let suya = DeLaPersona::al_pulsar();
    juego_funciona(&mut b.s, ID, false, &suya);
    assert!(
        partida_de(&b.s, ID).expect("abierta").eligiendo,
        "se le pregunta qué le pasa"
    );
    reparar_juego(&mut b.s, ID, Sintoma::Cuadros);
    b.hasta("abrirse con el cambio", |s| {
        juego_va_a_ir(s, ID).clave() == "por_decir"
    });
    let con: Vec<_> = b.motor.abierto.lock().expect("lista").clone();
    assert_eq!(con, [None, Some(Grafico::Dxvk)]);
    assert_eq!(receta(&b.s).grafico, None, "a prueba no se guarda");

    // Mejor: se queda, y se prueba lo siguiente encima.
    como_ha_quedado(&mut b.s, ID, Quedo::Mejor, &suya);
    b.hasta("abrirse con otro", |s| {
        apuntes(s).len() == 2 && juego_va_a_ir(s, ID).clave() == "por_decir"
    });
    assert_eq!(receta(&b.s).grafico, Some(Grafico::Dxvk));

    como_ha_quedado(&mut b.s, ID, Quedo::Bien, &suya);
    assert_eq!(juego_va_a_ir(&b.s, ID), Situado::Funciona);
    assert_eq!(apuntes(&b.s), [Fue::Mejor, Fue::Bien]);
    // Lo de Metal 3 es de Mullion: con DXVK se salta.
    assert!(receta(&b.s).ajustes.contains(&Ajuste::SinRetina));

    // Y se puede volver atrás.
    volver_atras(&mut b.s, ID);
    assert!(receta(&b.s).ajustes.is_empty());
    b.hasta("cerrarse", |s| !en_marcha(s, ID));
}

#[test]
fn si_nada_lo_arregla_se_dice_y_se_queda_lo_que_mejor_iba() {
    let mut b = puesto_y_abierto("sin-arreglo", None);
    let antes = receta(&b.s);
    reparar_juego(&mut b.s, ID, Sintoma::Oscuro);
    for hechos in 1..=arreglos::TOPE {
        b.hasta("la siguiente", |s| {
            juego_va_a_ir(s, ID).clave() == "sin_arreglo"
                || (apuntes(s).len() == hechos && juego_va_a_ir(s, ID).clave() == "por_decir")
        });
        if juego_va_a_ir(&b.s, ID).clave() == "sin_arreglo" {
            break;
        }
        como_ha_quedado(&mut b.s, ID, Quedo::Igual, &DeLaPersona::al_pulsar());
    }
    assert_eq!(
        juego_va_a_ir(&b.s, ID),
        Situado::SinArreglo(Sintoma::Oscuro)
    );
    assert_eq!(receta(&b.s), antes);
    b.hasta("cerrarse", |s| !en_marcha(s, ID));
    assert_eq!(juego_va_a_ir(&b.s, ID).clave(), "sin_arreglo");
}

#[test]
fn lo_descartado_no_cuenta_para_saber_con_que_pinta() {
    let mut b = puesto_y_abierto("pinta", None);
    let con = |s: &State| medidas_del_juego(s, ID).and_then(|m| m.grafico.clone());
    b.hasta("medirse", |s| con(s).as_deref() == Some("Mullion"));
    reparar_juego(&mut b.s, ID, Sintoma::Cuadros);
    b.hasta("medirse con DXVK", |s| con(s).as_deref() == Some("DXVK"));
    como_ha_quedado(&mut b.s, ID, Quedo::Igual, &DeLaPersona::al_pulsar());
    b.hasta("abrirse con otro", |s| {
        juego_va_a_ir(s, ID).clave() == "por_decir"
    });
    // Vuelve a ser Mullion, así que toca lo suyo y no ponerlo otra vez.
    let prueba = partida_de(&b.s, ID).and_then(|p| p.prueba.clone());
    assert_eq!(prueba, Some(Cambio::Ajustar(Ajuste::Metal3)));
}

#[test]
fn si_con_el_cambio_no_arranca_pasa_solo_al_siguiente() {
    // Solo va con Mullion: con DXVK, que es lo primero que se prueba, se cae.
    let mut b = puesto_y_abierto("no-arranca", Some(Grafico::Mullion));
    assert_eq!(receta(&b.s).grafico, Some(Grafico::Mullion));
    reparar_juego(&mut b.s, ID, Sintoma::Parpadea);
    b.hasta("abrirse", |s| juego_va_a_ir(s, ID).clave() == "por_decir");
    assert_eq!(apuntes(&b.s), [Fue::NoArranca, Fue::SinDecir]);
    // Dejarlo como estaba lo cierra, y no se queda con el cambio.
    volver_atras(&mut b.s, ID);
    b.hasta("cerrarse", |s| !en_marcha(s, ID));
    assert!(receta(&b.s).ajustes.is_empty());
}

#[test]
fn al_cerrarlo_se_dice_en_el_acto_y_luego_se_cierra() {
    let mut b = puesto_y_abierto("cerrar", None);
    parar_juego(&mut b.s, ID);
    assert!(partida_de(&b.s, ID).expect("abierta").cerrando);
    let dicho = marcha(&b.s, ID).map(|m| m.dicho);
    assert_eq!(dicho.as_deref(), Some("Cerrando el juego"));
    b.hasta("cerrarse", |s| !en_marcha(s, ID));
    assert!(!partida_de(&b.s, ID).expect("cerrada").cerrando);

    // Si iba a abrirse otra vez con un cambio, ya no se abre.
    jugar(&mut b.s, ID);
    b.hasta("abrirse", abierto);
    let veces = b.motor.abierto.lock().expect("lista").len();
    reparar_juego(&mut b.s, ID, Sintoma::Cuadros);
    parar_juego(&mut b.s, ID);
    b.hasta("cerrarse", |s| !en_marcha(s, ID));
    assert_eq!(b.motor.abierto.lock().expect("lista").len(), veces);
    assert!(apuntes(&b.s).is_empty());

    // Sin nada en marcha detrás, se quita ya.
    let mut b = Banco::con("dejar", DeMentira::default());
    de_muestra(
        &mut b.s,
        ID,
        "Faro",
        Fase::Pregunta(Pregunta::HayParaMac("Faro".into())),
    );
    parar_juego(&mut b.s, ID);
    assert!(partida_de(&b.s, ID).is_none());
}

/// Un juego va por la conexión del Mac. El sí de antes de elegir una VPN o un proxy lo sacaba por fuera de ellos.
#[test]
fn si_iria_por_fuera_no_vale_el_si_dado_sin_saberlo() {
    let mut b = puesto_y_abierto("por-fuera", None);
    let otra_vez = |b: &mut Banco| {
        parar_juego(&mut b.s, ID);
        b.hasta("cerrarse", |s| !en_marcha(s, ID));
        jugar(&mut b.s, ID);
        b.hasta("abrirse", abierto);
        let redes = b.motor.redes.lock().expect("redes");
        *redes.last().expect("abierto")
    };
    let deja = |s: &State| {
        let fuera = crate::red::por_fuera(s).is_some();
        guardado(s, ID).expect("puesto").1.sale_a_internet(fuera)
    };
    let elegir = |s: &mut State, vpn: &str| {
        runtime::preferir(s, |p| p.interfaz = vpn.to_owned());
    };
    dejar_internet(&mut b.s, ID, true, &DeLaPersona::al_pulsar());
    assert_eq!(otra_vez(&mut b), Red::Internet);

    elegir(&mut b.s, "utun4");
    assert!(!deja(&b.s), "la casilla viene apagada");
    assert_eq!(otra_vez(&mut b), Red::Cerrada);

    // La VPN elegida se lleva todo lo del Mac: el juego va por ella, y el sí de siempre vale.
    b.s.entorno.sale_por = |i| i == "utun4";
    crate::red::asentada(&mut b.s);
    assert!(deja(&b.s), "no hay nada que decir");
    assert_eq!(otra_vez(&mut b), Red::Internet);
    // Deja de llevárselo sin que nadie avise: se mira al abrirlo.
    b.s.entorno.sale_por = |_| false;
    assert_eq!(otra_vez(&mut b), Red::Cerrada);
    assert!(!deja(&b.s));

    // Un proxy es solo de la app: siempre va por fuera.
    b.s.entorno.sale_por = |_| true;
    elegir(&mut b.s, "");
    assert!(deja(&b.s), "sin nada elegido, como estaba");
    runtime::preferir(&mut b.s, |p| p.proxy.encendido = true);
    assert!(!deja(&b.s), "con un proxy, no");
    elegir(&mut b.s, "utun4");
    assert!(!deja(&b.s), "ni con el Mac entero por la VPN");

    // Lo dice otra vez, con la frase delante: ya vale, y sigue valiendo.
    dejar_internet(&mut b.s, ID, true, &DeLaPersona::al_pulsar());
    assert_eq!(otra_vez(&mut b), Red::Internet);
    dejar_internet(&mut b.s, ID, false, &DeLaPersona::al_pulsar());
    runtime::preferir(&mut b.s, |p| p.proxy.encendido = false);
    assert_eq!(otra_vez(&mut b), Red::Cerrada, "apagada es apagada");
}

/// Al elegir la VPN no se corta el juego abierto: se dice que sigue por fuera, y una sola vez.
#[test]
fn de_un_juego_abierto_se_dice_una_vez_que_sigue_por_la_conexion_del_mac() {
    const DICE: &str = "«Faro lejano» sigue por la conexión del Mac hasta que lo cierres";
    let mut b = puesto_y_abierto("sigue", None);
    let abrir = |b: &mut Banco| {
        parar_juego(&mut b.s, ID);
        b.hasta("cerrarse", |s| !en_marcha(s, ID));
        jugar(&mut b.s, ID);
        b.hasta("abrirse", abierto);
    };
    let dicho = |s: &mut State| {
        s.aviso = None;
        decir_los_que_siguen(s);
        s.aviso.take().map(|a| a.texto)
    };
    let elegir = |s: &mut State, vpn: &str| {
        runtime::preferir(s, |p| p.interfaz = vpn.to_owned());
    };
    // Con la red cerrada no hay nada que decir.
    elegir(&mut b.s, "utun4");
    assert_eq!(dicho(&mut b.s), None);
    elegir(&mut b.s, "");

    dejar_internet(&mut b.s, ID, true, &DeLaPersona::al_pulsar());
    abrir(&mut b);
    assert_eq!(dicho(&mut b.s), None, "sin nada elegido");
    // El Mac entero va por la VPN, y luego deja de ir.
    b.s.entorno.sale_por = |_| true;
    elegir(&mut b.s, "utun4");
    assert_eq!(dicho(&mut b.s), None, "va por ella");
    b.s.entorno.sale_por = |_| false;
    b.s.aviso = None;
    crate::red::asentada(&mut b.s);
    let aviso = b.s.aviso.take().map(|a| a.texto);
    assert_eq!(aviso.as_deref(), Some(DICE));
    assert_eq!(dicho(&mut b.s), None, "una vez");
    assert!(abierto(&b.s), "y no se cierra");

    // Al elegirla va detrás de lo que se dice entonces, que si no lo quitaría.
    elegir(&mut b.s, "");
    abrir(&mut b);
    elegir(&mut b.s, "utun4");
    let junto = y_los_que_siguen(&mut b.s, "Ya está");
    assert_eq!(junto, format!("Ya está\n{DICE}"));

    // Si lo dejó viendo la frase, ya lo sabe.
    dejar_internet(&mut b.s, ID, true, &DeLaPersona::al_pulsar());
    abrir(&mut b);
    assert_eq!(dicho(&mut b.s), None);
}

#[test]
fn sin_analizar_no_se_abre() {
    let mut b = Banco::con("sin-analizar", DeMentira::default());
    b.s.verificaciones.clear();
    jugar(&mut b.s, ID);
    assert!(partida_de(&b.s, ID).is_none() && b.s.dialogo.is_none());
}

#[test]
fn si_lo_hay_para_mac_se_ofrece_antes() {
    let mut b = Banco::con("mac", DeMentira::default());
    b.s.transferencias[0].nombre = "openttd-16.0-windows-win64.exe".into();
    b.s.preferencias
        .proyectos
        .insert(ID.into(), "OpenTTD 16.0 · Windows".into());
    jugar(&mut b.s, ID);
    let fase = &partida_de(&b.s, ID).expect("en marcha").fase;
    assert_eq!(
        *fase,
        Fase::Pregunta(Pregunta::HayParaMac("OpenTTD".into()))
    );
    contestar(&mut b.s, ID, Respuesta::No, &DeLaPersona::al_pulsar());
    b.pregunta(|p| *p == Pregunta::PonerMast);
}

#[test]
fn quitarlo_guarda_las_partidas_y_lo_manda_a_la_papelera() {
    use crate::desinstalar::{self, Paso as Quitando, Visto};
    let motor = DeMentira {
        puesto: Mutex::new(true),
        ..DeMentira::default()
    };
    let mut b = Banco::con("quitar", motor);
    jugar(&mut b.s, ID);
    b.pregunta(|p| matches!(p, Pregunta::Duda(_)));
    b.si();
    b.hasta("abrirse", abierto);
    *b.motor.cerrar.lock().expect("cerrar") = true;
    b.hasta("cerrarse", |s| !en_marcha(s, ID));
    assert_eq!(guardado(&b.s, ID).expect("puesto").1.titulo, "Faro lejano");
    let lugar = Lugar::de(&todos(&b.s).expect("carpeta"), ID);
    let partida = lugar.disco().join("Users/User/Documents/Faro/1.sav");
    std::fs::create_dir_all(partida.parent().expect("padre")).expect("carpeta");
    std::fs::write(&partida, "nivel 3").expect("escribir");

    quitar_juego(&mut b.s, ID);
    b.hasta("mirarlo", |s| {
        matches!(
            &s.dialogo,
            Some(Dialogo::Desinstalar {
                con_datos: true,
                paso: Quitando::Lista(Visto::DeWindows { partidas: 1, .. }),
                ..
            })
        )
    });
    desinstalar::quitar_ya(&mut b.s);
    b.hasta("quitarlo", |s| {
        matches!(
            &s.dialogo,
            Some(Dialogo::Desinstalar {
                paso: Quitando::Hecha(_),
                ..
            })
        )
    });
    assert!(!lugar.raiz().exists() && guardado(&b.s, ID).is_none());
    let salvada = b
        .base
        .join("bajadas/Juegos/Partidas de Faro lejano/Users/User/Documents/Faro/1.sav");
    assert_eq!(
        std::fs::read_to_string(salvada).expect("salvada"),
        "nivel 3"
    );
    assert!(b.base.join("bajadas/Juegos/Faro lejano.exe").is_file());
}

fn puesto(version: &str) -> Guardado {
    Guardado {
        titulo: "Faro lejano".into(),
        ruta: "Faro lejano.exe".into(),
        puesto: Puesto {
            programa: "Faro/faro.exe".into(),
            desde: 0,
            receta: Receta::default(),
            sin_conexion: false,
            version: Some(version.into()),
        },
        estado: Estado::default(),
        internet: false,
        por_fuera: false,
        mirar: false,
        apuntes: Vec::new(),
        antes: None,
    }
}

/// La vuelta de cada día, como la da la app: con lo que consta y sin que nadie se la pida. Espera a que acabe.
fn vuelta_diaria(s: &mut State, limite: Duration) -> Option<EstadoDeMast> {
    s.de_windows.mirado = None;
    s.entorno.mudo = false;
    mantener(s);
    s.entorno.mudo = true;
    let empieza = Instant::now();
    while s.de_windows.mast == Some(EstadoDeMast::Poniendo) {
        assert!(empieza.elapsed() < limite, "no acaba");
        runtime::poll(s, 0.0, &mut rune::Tx::default());
        std::thread::sleep(Duration::from_millis(20));
    }
    s.de_windows.mast.clone()
}

/// Sin conexión no hay nada que mirar, pero mañana es tarde: la próxima vuelta tiene que volver a intentarlo.
#[test]
fn sin_conexion_la_vuelta_de_cada_dia_no_se_gasta() {
    let mut b = Banco::con("sin-red", DeMentira::default());
    b.s.de_windows.motor = None;
    b.s.preferencias
        .de_windows
        .insert(ID.into(), puesto("1.0.0"));
    b.s.entorno.infra = Arc::new(consultor::InfraRed::nueva().con_salida(Salida::cerrada()));
    let marca = todos(&b.s).expect("carpeta").join(MIRADO);
    std::fs::create_dir_all(marca.parent().expect("padre")).expect("carpeta");
    let fin = vuelta_diaria(&mut b.s, Duration::from_secs(60));
    assert_eq!(fin, Some(EstadoDeMast::NoEsta));
    assert!(!marca.exists(), "se volverá a mirar");
}

/// Mast y su vuelta de cada día con el antivirus de verdad, como en la app instalada pero con todo en una carpeta
/// temporal: baja ClamAV y sus firmas, comprueba que detectan, y deja que la vuelta diaria encuentre, analice y estrene
/// la versión publicada. No abre ventanas ni toca `/Applications`, el Llavero o los datos de nadie. `UNDALOAD_MAST` es la
/// carpeta en la que hay uno anterior.
#[test]
#[ignore = "baja ClamAV, sus firmas y Mast (unos 500 MB) y necesita un Mast anterior"]
fn en_vivo_la_vuelta_de_cada_dia_pone_mast_con_el_antivirus_de_verdad() {
    use undaload_engines::componentes::Componente;
    use undaload_engines::store::VeredictoMalware;

    let mut b = Banco::con("a-diario", DeMentira::default());
    b.s.de_windows.motor = None;
    b.s.entorno = Entorno::en(&b.base.join("datos-con-antivirus"), &b.base.join("bajadas"))
        .expect("entorno")
        .con_llavero_en_memoria();
    let gestor = b.s.entorno.componentes().cloned().expect("componentes");
    let asa = b.s.entorno.asa().clone();
    asa.block_on(gestor.instalar(Componente::Antivirus, &|_, _| ()))
        .expect("ClamAV");
    println!("firmas: {:?}", gestor.firmas().actualizar_bloqueante());
    assert!(gestor.antivirus_listo());

    // Antes de fiarse de que algo sale limpio: que lo malo sale malo.
    let malo = b.base.join("malo.txt");
    let eicar = [
        r"X5O!P%@AP[4\PZX54(P^)7CC)7}$",
        "EICAR-STANDARD-",
        "ANTIVIRUS-TEST-",
        "FILE!$H+H*",
    ];
    std::fs::write(&malo, eicar.concat()).expect("escribir");
    let (dice, oye) = std::sync::mpsc::channel();
    assert!(b.s.entorno.con_analizador(move |gate, _, dentro| {
        let visto = dentro.block_on(gate.verificar(&malo, None, None));
        let _ = dice.send(visto.map(|r| (r.veredicto, r.fuentes)));
    }));
    let (veredicto, fuentes) = oye.recv().expect("contesta").expect("analiza");
    assert_eq!(veredicto, VeredictoMalware::Malware);
    assert!(fuentes.iter().any(|f| f == "clamscan"), "{fuentes:?}");

    let trabajo = b.s.entorno.trabajo().expect("carpeta");
    let suya = programas::aplicaciones(&trabajo).join("Mast.app");
    let anterior = std::env::var_os("UNDALOAD_MAST").expect("UNDALOAD_MAST");
    let copia = std::process::Command::new("/bin/cp")
        .arg("-cRp")
        .args([&Path::new(&anterior).join("Mast.app"), &suya])
        .status();
    assert!(copia.is_ok_and(|s| s.success()));
    let antes = versiones::numero_de(&suya).expect("versión");
    let nueva = asa.block_on(publicada(&b.s.entorno.infra()));
    let nueva = nueva.expect("publicación");
    assert!(versiones::es_mas_nueva(&nueva.numero, &antes));
    let sabido = |s: &State| {
        let store = s.entorno.motores().store().clone();
        store.leer_cache(&nueva.sha256).expect("caché")
    };
    assert!(sabido(&b.s).is_none(), "nadie la ha dado por buena");

    // Sin juegos de Windows no se mira nada.
    let limite = Duration::from_secs(600);
    assert_eq!(vuelta_diaria(&mut b.s, limite), None);
    b.s.preferencias
        .de_windows
        .insert(ID.into(), puesto(&antes));
    let empieza = Instant::now();
    let al_dia = Some(EstadoDeMast::AlDia(nueva.numero.clone()));
    assert_eq!(vuelta_diaria(&mut b.s, limite), al_dia);
    println!(
        "de la {antes} a la {} en {:?}",
        nueva.numero,
        empieza.elapsed()
    );
    let visto = sabido(&b.s).expect("analizada");
    assert_eq!(visto.veredicto, VeredictoMalware::Limpio);
    assert!(
        visto.fuentes.iter().any(|f| f == "clamscan"),
        "{:?}",
        visto.fuentes
    );
    assert_eq!(
        versiones::numero_de(&suya),
        Some(antes),
        "la suya no se toca"
    );

    // Hoy ya se ha mirado; mañana se vuelve a mirar.
    let marca = todos(&b.s).expect("carpeta").join(MIRADO);
    let fecha = |hace: Duration| {
        let cuando = std::time::SystemTime::now() - hace;
        let archivo = std::fs::File::options().write(true).open(&marca);
        archivo
            .and_then(|a| a.set_modified(cuando))
            .expect("fechar");
        marca.metadata().and_then(|m| m.modified()).expect("fecha")
    };
    let puesta = fecha(Duration::from_secs(23 * 60 * 60));
    assert_eq!(vuelta_diaria(&mut b.s, limite), al_dia);
    let ahora = || marca.metadata().and_then(|m| m.modified()).expect("fecha");
    assert_eq!(ahora(), puesta, "no toca todavía");
    let puesta = fecha(Duration::from_secs(25 * 60 * 60));
    assert_eq!(vuelta_diaria(&mut b.s, limite), al_dia);
    assert!(ahora() > puesta, "ha vuelto a mirar");
}

/// Con la red y el Mast de verdad: de una versión anterior a la publicada, sin que nadie toque nada. `UNDALOAD_MAST` es
/// la carpeta en la que está la anterior. Con `UNDALOAD_JUEGO`, una carpeta con un juego libre, además lo abre con la
/// nueva y lo cierra: eso saca su ventana. El antivirus no va: lo que se copia y se baja se da antes por visto.
#[test]
#[ignore = "baja Mast y necesita uno anterior; con un juego, abre su ventana"]
fn en_vivo_mast_se_pone_al_dia_y_un_juego_arranca() {
    let de = |nombre: &str| std::env::var_os(nombre).map(PathBuf::from);
    let mut b = Banco::con("al-dia", DeMentira::default());
    b.s.de_windows.motor = None;
    let trabajo = b.s.entorno.trabajo().expect("carpeta");
    let suya = programas::aplicaciones(&trabajo).join("Mast.app");
    let copiar = |de: &Path, a: &Path| {
        let fin = std::process::Command::new("/bin/cp")
            .arg("-cRp")
            .args([de, a])
            .status();
        assert!(fin.is_ok_and(|s| s.success()), "{}", de.display());
    };
    copiar(
        &de("UNDALOAD_MAST").expect("UNDALOAD_MAST").join("Mast.app"),
        &suya,
    );
    let antes = versiones::numero_de(&suya).expect("versión");
    let infra = b.s.entorno.infra();
    let nueva = b.s.entorno.asa().block_on(publicada(&infra));
    let nueva = nueva.expect("publicación");
    println!("de la {antes} a la {}", nueva.numero);
    assert!(versiones::es_mas_nueva(&nueva.numero, &antes));
    let motores = b.s.entorno.motores();
    let visto = |huella: &str| {
        let limpio = undaload_engines::store::VeredictoMalware::Limpio;
        let hecho = motores
            .store()
            .guardar_en_cache(huella, limpio, &["prueba".to_owned()]);
        hecho.expect("caché");
    };
    visto(&nueva.sha256);

    let empieza = Instant::now();
    trabajar_en_mast(&mut b.s, async |t, gate, infra| t.al_dia(gate, infra).await);
    while b.s.de_windows.mast == Some(EstadoDeMast::Poniendo) {
        assert!(empieza.elapsed() < Duration::from_secs(300), "no acaba");
        runtime::poll(&mut b.s, 0.0, &mut rune::Tx::default());
        std::thread::sleep(Duration::from_millis(50));
    }
    println!("{:?} en {:?}", b.s.de_windows.mast, empieza.elapsed());
    let v = Versiones::en(&todos(&b.s).expect("carpeta"));
    assert_eq!(
        b.s.de_windows.mast,
        Some(EstadoDeMast::AlDia(nueva.numero.clone()))
    );
    assert!(v.actual().is_some() && v.actual() == v.de(&nueva.numero));
    assert!(v.de(&antes).is_some(), "la anterior se guarda");
    assert_eq!(
        versiones::numero_de(&suya),
        Some(antes),
        "la suya no se toca"
    );

    let Some(juego) = de("UNDALOAD_JUEGO") else {
        return;
    };
    let ruta = b.base.join("bajadas/Juegos/juego");
    copiar(&juego, &ruta);
    let mut por_mirar = vec![ruta.clone()];
    while let Some(r) = por_mirar.pop() {
        if r.is_dir() {
            let dentro = std::fs::read_dir(r).expect("carpeta");
            por_mirar.extend(dentro.map(|e| e.expect("entrada").path()));
        } else {
            visto(&undaload_engines::hash::sha256_archivo(&r).expect("huella"));
        }
    }
    b.s.transferencias[0].ruta = Some(ruta);
    jugar(&mut b.s, ID);
    let empieza = Instant::now();
    let con = |s: &State| medidas_del_juego(s, ID).and_then(|m| m.version.clone());
    while con(&b.s).is_none() {
        let fase = partida_de(&b.s, ID).map(|p| p.fase.clone());
        assert!(
            empieza.elapsed() < Duration::from_secs(150)
                && !matches!(fase, None | Some(Fase::Acabado(_))),
            "{fase:?}"
        );
        if let Some(Fase::Pregunta(que)) = &fase {
            println!("pregunta: {que:?}");
            let que = match que {
                Pregunta::HayParaMac(_) => Respuesta::No,
                Pregunta::Duda(Duda::Cual(_)) => Respuesta::Este(0),
                _ => Respuesta::Si,
            };
            contestar(&mut b.s, ID, que, &DeLaPersona::al_pulsar());
        }
        runtime::poll(&mut b.s, 0.0, &mut rune::Tx::default());
        std::thread::sleep(Duration::from_millis(50));
    }
    println!("abierto: {:?}", medidas_del_juego(&b.s, ID));
    assert_eq!(con(&b.s), Some(nueva.numero));
    parar_juego(&mut b.s, ID);
    b.hasta("cerrarse", |s| !en_marcha(s, ID));
}
