//! Desinstalar Undaload: se enseña lo que hay y lo que ocupa, y al decir que sí se cierra todo, se borran sus
//! claves y lo demás va a la Papelera. Lo que la persona ha bajado se queda, salvo que lo marque.
//!
//! Después no puede volver a escribirse nada: los datos ya no están, y dejarlos otra vez a medias sería peor que no
//! haberlos quitado. Por eso el entorno se queda sin carpetas y la app solo puede cerrarse.

use std::path::{Path, PathBuf};

use rune::Tx;
use undaload_engines::despedida::{self, Inventario, Lugares, Pieza};

use crate::descarga;
use crate::errores::Sujeto;
use crate::herencia;
use crate::runtime::{Evento, LLAVERO};
use crate::state::{Dialogo, State, Tono};

textos! { const SIN_DATOS: &str = t!("Ahora no se puede desinstalar: tus datos no están abiertos"); }

/// En qué punto está.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Paso {
    /// Contando lo que hay.
    Mirando,
    /// Falta que la persona diga que sí.
    Lista(Vista),
    /// Quitando del router lo que abrió la app. Después no quedaría quien lo hiciera.
    DelRouter(Vista),
    /// Cerrando y moviendo.
    Quitando,
    /// Ya está, y lo que no se ha podido.
    Hecha(Fin),
}

/// Lo que se enseña antes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Vista {
    pub hay: Inventario,
    /// Lo que ha bajado la persona, y lo que ocupa.
    pub bajado: Vec<PathBuf>,
    pub ocupa_lo_bajado: u64,
    /// Navegadores con los que se conectó.
    pub navegadores: Vec<&'static str>,
}

/// Cómo ha quedado.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fin {
    /// Lo que macOS no ha dejado mover.
    pub fallos: Vec<PathBuf>,
    /// Con qué nombre siguen en el Llavero las claves que no se han podido borrar.
    pub claves: Vec<&'static str>,
    /// Los puertos que siguen abiertos en un router: el de otra casa, o el de esta si no ha dejado.
    pub en_el_router: String,
    /// Lo bajado también se ha ido.
    pub con_lo_bajado: bool,
    /// Navegadores de los que hay que quitar la extensión a mano.
    pub navegadores: Vec<&'static str>,
}

/// Hasta dónde ha llegado: con esto la app sabe que ya no puede escribir.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Despedida {
    /// Donde estaban los datos.
    datos: PathBuf,
    acabada: bool,
}

impl Despedida {
    /// Para las escenas.
    pub(crate) fn de_muestra(acabada: bool) -> Self {
        Self {
            datos: PathBuf::from("/var/empty/undaload"),
            acabada,
        }
    }
}

/// Enseña qué se iría.
pub fn preguntar(s: &mut State) {
    if s.despedida.is_some() {
        return;
    }
    let Some(lugares) = lugares(s) else {
        s.avisar(Tono::Mal(Sujeto::LaApp), *SIN_DATOS);
        return;
    };
    s.abrir(Dialogo::Despedida {
        con_lo_bajado: false,
        paso: Paso::Mirando,
    });
    let navegadores = conectados(&lugares);
    let copia = s.lo_guardado.as_ref().map(|g| Pieza {
        que: *herencia::COPIA,
        ocupa: g.ocupa,
    });
    let (rutas, intocable, ajeno) = lo_bajado(s, &lugares);
    let buzon = s.entorno.buzon();
    s.entorno.asa().spawn_blocking(move || {
        let bajado = despedida::lo_bajado(rutas, &intocable, &ajeno);
        let mut hay = despedida::mirar(&lugares);
        // Está fuera de la carpeta de datos y también se va: se cuenta con lo demás.
        hay.piezas.extend(copia);
        let vista = Vista {
            hay,
            ocupa_lo_bajado: bajado.iter().map(|r| despedida::ocupa(r)).sum(),
            bajado,
            navegadores,
        };
        buzon.enviar(Evento::Despedida(Paso::Lista(vista)));
    });
}

fn lugares(s: &State) -> Option<Lugares> {
    let (datos, casa) = s.entorno.donde_vive()?;
    let soporte = datos.parent()?.to_owned();
    Some(Lugares {
        app: crate::fuera::quien::paquete().map(Path::to_owned),
        destinos: s
            .entorno
            .descargas
            .iter()
            .chain(&s.preferencias.destinos)
            .cloned()
            .collect(),
        fichas: crate::fuera::navegadores::fichas(&soporte)
            .map(|(_, ruta)| ruta)
            .collect(),
        casa,
        datos,
    })
}

/// Los navegadores a los que se añadió la extensión.
fn conectados(l: &Lugares) -> Vec<&'static str> {
    let soporte = l.datos.parent().unwrap_or(&l.datos);
    let mut con: Vec<&'static str> = crate::fuera::navegadores::fichas(soporte)
        .filter(|(_, ruta)| ruta.exists())
        .map(|(nombre, _)| nombre)
        .collect();
    con.sort_unstable();
    con.dedup();
    con
}

/// Lo que consta como bajado, lo que no se puede llevar nunca y lo que la persona comparte suyo.
fn lo_bajado(s: &State, l: &Lugares) -> (Vec<PathBuf>, Vec<PathBuf>, Vec<PathBuf>) {
    let filas = s.filas();
    let (propias, bajadas): (Vec<_>, Vec<_>) =
        filas.iter().partition(|f| s.propias.contains(&f.id));
    let rutas = s
        .biblioteca
        .fichas
        .iter()
        .filter(|f| f.e.bajado && f.e.tirado == 0 && !f.e.falta)
        .map(|f| f.e.ruta.clone())
        .chain(bajadas.iter().flat_map(|f| descarga::lo_suyo(s, f)))
        .collect();
    let mut intocable = vec![l.casa.clone(), l.datos.clone(), l.casa.join("Downloads")];
    intocable.extend(s.entorno.descargas.clone());
    intocable.extend(s.biblioteca.general.clone());
    intocable.extend(s.biblioteca.carpetas.iter().map(|(c, _)| c.clone()));
    intocable.extend(s.preferencias.destinos.iter().cloned());
    let suyas = &s.carpetas.foto.suyas;
    intocable.extend(suyas.iter().map(|c| c.ficha.ruta.clone()));
    let ajeno = propias
        .iter()
        .flat_map(|f| descarga::lo_suyo(s, f))
        .collect();
    (rutas, intocable, ajeno)
}

/// La persona ha dicho que sí. Primero, lo que haya puesto la app en el router: con la clave aún en el Llavero.
pub fn quitar_ya(s: &mut State) {
    if s.preferencias.reglas_del_router.is_empty() {
        return llevarselo(s);
    }
    let Some(Dialogo::Despedida { paso, .. }) = &mut s.dialogo else {
        return;
    };
    let Paso::Lista(vista) = paso else { return };
    *paso = Paso::DelRouter(std::mem::take(vista));
    if !crate::router::solo::al_irse(s) {
        sin_reglas(s);
    }
}

/// Ya están quitadas las del router, o no se ha podido: se sigue.
pub(crate) fn sin_reglas(s: &mut State) {
    if let Some(Dialogo::Despedida { paso, .. }) = &mut s.dialogo
        && let Paso::DelRouter(vista) = paso
    {
        *paso = Paso::Lista(std::mem::take(vista));
        llevarselo(s);
    }
}

fn llevarselo(s: &mut State) {
    let Some(lugares) = lugares(s) else {
        s.avisar(Tono::Mal(Sujeto::LaApp), *SIN_DATOS);
        return;
    };
    let Some(Dialogo::Despedida {
        con_lo_bajado,
        paso,
    }) = &mut s.dialogo
    else {
        return;
    };
    let Paso::Lista(vista) = std::mem::replace(paso, Paso::Quitando) else {
        return;
    };
    let con_lo_bajado = *con_lo_bajado;
    let quedan = &s.preferencias.reglas_del_router;
    let quedan: Vec<_> = quedan.iter().map(|r| r.sobra().puerto).collect();
    let en_el_router = crate::router::solo::numeros(&quedan);
    if s.al_iniciar.is_some_and(|e| e.is_enabled())
        && let Ok(estado) = crate::sistema::cambiar_inicio_de_sesion(false)
    {
        s.poner_al_iniciar(estado);
    }
    crate::fuera::spotlight::vaciar(s);
    crate::recuerdos::vaciar(s);
    crate::reproduccion::cerrar(s);
    crate::salir::soltar_lo_pendiente(s);
    let (cerrar, llavero) = (s.entorno.cierre(), s.entorno.llavero_que_se_puede_borrar());
    let copia = herencia::para_la_despedida(s);
    let buzon = s.entorno.buzon();
    s.entorno.quedarse_sin_carpetas();
    s.despedida = Some(Despedida {
        datos: lugares.datos,
        acabada: false,
    });
    std::thread::spawn(move || {
        // Con los motores en marcha volverían a escribir en lo que se está moviendo.
        cerrar();
        let claves = llavero.map(|l| borrar_claves(&l)).unwrap_or_default();
        let mut fallos = copia.map(|c| c.llevar()).unwrap_or_default();
        if con_lo_bajado {
            fallos.extend(despedida::llevar(&vista.bajado));
        }
        fallos.extend(despedida::llevar(&vista.hay.rutas));
        buzon.enviar(Evento::Despedida(Paso::Hecha(Fin {
            fallos,
            claves,
            en_el_router,
            con_lo_bajado,
            navegadores: vista.navegadores,
        })));
    });
}

/// Todas las de la app. Va por el servicio exacto: no toca
/// ninguna de otro programa. Devuelve los que no se han podido.
fn borrar_claves(llavero: &rune::credentials::Credentials) -> Vec<&'static str> {
    los_que_fallan(|servicio| llavero.delete(servicio))
}

fn los_que_fallan<E: std::fmt::Display>(
    borrar: impl Fn(&'static str) -> Result<bool, E>,
) -> Vec<&'static str> {
    let suyos = [LLAVERO];
    suyos
        .into_iter()
        .filter(|servicio| match borrar(servicio) {
            Ok(_) => false,
            Err(e) => {
                undaload_sistema::diario::anotar("despedida", e);
                true
            }
        })
        .collect()
}

/// Ha avanzado.
pub(crate) fn recibir(s: &mut State, nuevo: Paso) {
    if let Paso::Hecha(_) = &nuevo {
        if let Some(d) = &mut s.despedida {
            d.acabada = true;
        }
        // La ventana se ha podido cerrar entre tanto, y el final no lo vería nadie.
        crate::sistema::abrir_ventana();
        // Se cerrara o no el cuadro, hay que decirlo: la app ya no tiene nada con lo que seguir.
        s.poner(Dialogo::Despedida {
            con_lo_bajado: false,
            paso: nuevo,
        });
        return;
    }
    if let Some(Dialogo::Despedida { paso, .. }) = &mut s.dialogo
        && *paso == Paso::Mirando
    {
        *paso = nuevo;
    }
}

/// Ya no queda más que cerrar la app.
pub fn cerrar(_: &mut State, tx: &mut Tx) {
    tx.quit();
}

/// Si algo ha quitado de delante el cuadro del final, se cierra: sin datos no hay nada que seguir usando.
pub(crate) fn vigilar(s: &State, tx: &mut Tx) {
    let a_la_vista = matches!(s.dialogo, Some(Dialogo::Despedida { .. }));
    if s.despedida.as_ref().is_some_and(|d| d.acabada) && !a_la_vista {
        tx.quit();
    }
}

/// ¿Se puede salir ya? Sin haber empezado, no dice nada.
pub(crate) fn deja_salir(s: &State) -> Option<bool> {
    s.despedida.as_ref().map(|d| d.acabada)
}

/// El cuadro no se puede quitar: o está en ello, o solo queda cerrar.
pub(crate) fn sin_vuelta(s: &State) -> bool {
    let del_router = |d: &Dialogo| {
        matches!(
            d,
            Dialogo::Despedida {
                paso: Paso::DelRouter(_),
                ..
            }
        )
    };
    s.despedida.is_some() || s.dialogo.as_ref().is_some_and(del_router)
}

/// Al salir: si algo que aún estaba a medias ha vuelto a crear la carpeta de datos, se va también. Dice si la app
/// se estaba despidiendo, y entonces no hay nada que guardar.
pub(crate) fn al_salir(s: &State) -> Option<impl FnOnce() + Send + 'static> {
    let datos = s.despedida.as_ref()?.datos.clone();
    Some(move || {
        let _ = despedida::llevar(&[datos]);
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::{self, Entorno};
    use std::time::{Duration, Instant};
    use undaload_engines::store::Descarga;
    use undaload_engines::{EngineKind, EstadoDescarga};

    struct Casa(PathBuf);

    impl Casa {
        fn nueva(nombre: &str) -> Self {
            let base = std::env::temp_dir().join(format!(
                "undaload-ui-despedida-{nombre}-{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&base);
            std::fs::create_dir_all(&base).expect("casa");
            Self(base.canonicalize().expect("ruta"))
        }

        fn datos(&self) -> PathBuf {
            self.0.join("Library/Application Support/Undaload")
        }

        fn poner(&self, ruta: &str) -> PathBuf {
            let ruta = self.0.join(ruta);
            std::fs::create_dir_all(ruta.parent().expect("carpeta")).expect("carpeta");
            std::fs::write(&ruta, "x").expect("archivo");
            ruta
        }

        fn app(&self) -> State {
            State {
                entorno: Entorno::en(&self.datos(), &self.0.join("Downloads/Undaload"))
                    .expect("entorno")
                    .con_llavero_en_memoria(),
                ..State::default()
            }
        }
    }

    impl Drop for Casa {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn hasta(s: &mut State, que: fn(&Paso) -> bool) -> Paso {
        let limite = Instant::now() + Duration::from_secs(60);
        loop {
            runtime::poll(s, 0.0, &mut Tx::default());
            if let Some(Dialogo::Despedida { paso, .. }) = &s.dialogo
                && que(paso)
            {
                return paso.clone();
            }
            assert!(Instant::now() < limite, "no llega: {:?}", s.dialogo);
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn bajada(id: &str, ruta: &Path) -> Descarga {
        Descarga {
            infohash: id.into(),
            nombre: id.into(),
            motor: EngineKind::Rqbit,
            estado: EstadoDescarga::Completada,
            progreso: 100.0,
            tamano: None,
            ruta: Some(ruta.to_string_lossy().into_owned()),
        }
    }

    /// Lo que la app abrió en el router se quita antes de irse, con la clave que aún está. Si no se puede, se dice al final.
    #[test]
    fn antes_de_irse_quita_lo_que_puso_en_el_router() {
        use crate::navegador::puente;
        use undaload_navega::dicho::{Aviso, Orden, Parado};
        for (nombre, con_clave, deja) in [
            ("router-si", true, true),
            ("router-no", true, false),
            ("router-sin-clave", false, false),
        ] {
            let c = Casa::nueva(nombre);
            let mut s = c.app();
            let ip = std::net::Ipv4Addr::new(10, 255, 77, 1);
            s.router_solo.de_prueba = Some((ip, "casa".to_owned()));
            s.preferencias.reglas_del_router = vec![crate::router::ReglaPuesta {
                router: ip,
                huella: "casa".to_owned(),
                mac: std::net::Ipv4Addr::new(10, 255, 77, 50),
                puerto: 51413,
                tcp: true,
                udp: true,
            }];
            if con_clave {
                s.preferencias.claves = vec![crate::claves::Guardada {
                    id: "r".to_owned(),
                    para: crate::claves::Para::Router {
                        ip,
                        huella: "casa".to_owned(),
                    },
                }];
            }
            preguntar(&mut s);
            hasta(&mut s, |p| matches!(p, Paso::Lista(_)));
            quitar_ya(&mut s);
            if con_clave {
                assert!(sin_vuelta(&s) && c.datos().exists(), "{nombre}: espera");
                let mut ordenes = s.navegador.del_callado.take().expect("entra");
                let Ok(Orden::Router(encargo, _)) = ordenes.try_recv() else {
                    panic!("{nombre}: a qué va");
                };
                puente::en_su_red(&mut s, "casa");
                if deja {
                    puente::dice_el_callado(&mut s, Aviso::RouterQuita(encargo.sobran[0]));
                    puente::dice_el_callado(&mut s, Aviso::RouterPuesto);
                } else {
                    puente::dice_el_callado(&mut s, Aviso::RouterParado(Parado::Clave));
                }
            }
            let Paso::Hecha(fin) = hasta(&mut s, |p| matches!(p, Paso::Hecha(_))) else {
                unreachable!()
            };
            assert_eq!(
                fin.en_el_router,
                if deja { "" } else { "51413" },
                "{nombre}"
            );
            assert!(!c.datos().exists(), "{nombre}: se va igual");
        }
    }

    #[test]
    fn lo_bajado_se_va_solo_si_se_marca() {
        let c = Casa::nueva("se-va");
        let pelicula = c.poner("Downloads/Undaload/Metropolis.mkv");
        let ajena = c.poner("Downloads/Undaload/mis notas.txt");
        let mut s = c.app();
        s.registro = vec![bajada("aa", &pelicula)];
        preguntar(&mut s);
        hasta(&mut s, |p| matches!(p, Paso::Lista(_)));
        if let Some(Dialogo::Despedida { con_lo_bajado, .. }) = &mut s.dialogo {
            *con_lo_bajado = true;
        }
        quitar_ya(&mut s);
        hasta(&mut s, |p| matches!(p, Paso::Hecha(_)));
        assert!(!pelicula.exists());
        assert!(ajena.exists(), "lo que no bajó Undaload se queda");
    }

    /// La copia de antes también se va: tiene que estar en la lista, y contar.
    #[test]
    fn la_copia_de_seguridad_se_ensena_con_lo_demas() {
        let c = Casa::nueva("copia");
        let mut s = c.app();
        s.lo_guardado = Some(herencia::LoGuardado {
            ocupa: 7_000_000,
            yendo: false,
        });
        preguntar(&mut s);
        let Paso::Lista(vista) = hasta(&mut s, |p| matches!(p, Paso::Lista(_))) else {
            unreachable!()
        };
        let suya = vista.hay.piezas.iter().find(|p| p.que == *herencia::COPIA);
        assert_eq!(suya.map(|p| p.ocupa), Some(7_000_000));
    }

    #[test]
    fn que_no_se_borren_unas_claves_no_impide_borrar_las_otras() {
        let pedidas = std::cell::RefCell::new(Vec::new());
        let quedan = los_que_fallan(|servicio| {
            pedidas.borrow_mut().push(servicio);
            if servicio == LLAVERO {
                Err("no deja")
            } else {
                Ok(true)
            }
        });
        assert_eq!(quedan, [LLAVERO]);
        assert_eq!(pedidas.into_inner().len(), 2);
    }

    /// Sin los datos abiertos no hay nada que contar: se dice, en vez de quedarse contando.
    #[test]
    fn sin_datos_se_dice_que_no_se_puede() {
        let mut s = State::default();
        preguntar(&mut s);
        assert!(s.dialogo.is_none());
        assert_eq!(s.aviso.as_ref().map(|a| a.texto.as_str()), Some(*SIN_DATOS));
    }

    #[test]
    fn sin_un_si_no_se_toca_nada() {
        let c = Casa::nueva("no");
        let mut s = c.app();
        preguntar(&mut s);
        hasta(&mut s, |p| matches!(p, Paso::Lista(_)));
        s.dialogo = None;
        quitar_ya(&mut s);
        assert!(s.despedida.is_none() && c.datos().join("undaload.db").exists());
        assert_eq!(deja_salir(&s), None);
    }
}
