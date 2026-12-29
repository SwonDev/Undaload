//! La última puerta: lo que un motor ya tenía, o de lo que ha dicho otro nombre después de empezar.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::PoisonError;

use super::EngineManager;
use crate::directa::{mover_sin_pisar, ruta_parcial_de};
use crate::engine::{EngineKind, EstadoDescarga, Transferencia};
use crate::store::Descarga;
use crate::veto::{self, NO};

/// Donde queda lo que se saca de la carpeta que comparte aMule.
const APARTE: &str = "Apartado por Undaload";

/// Lo que ya se ha mirado.
#[derive(Default)]
pub(super) struct Admitidas {
    /// El nombre con el que se admitió cada una.
    nombres: HashMap<String, String>,
    /// Lo que constaba al abrir.
    la_base: bool,
    /// Los que aMule está dando y no se admiten.
    se_comparten: Vec<String>,
}

impl EngineManager {
    /// Quita de `filas` lo que no se admite, lo para y lo saca de su motor y de la base. Lo que estuviera a
    /// medias se borra. Un archivo entero se queda en el disco, sin compartirlo ni enseñarlo: si está en una
    /// carpeta que se comparte, sale de ella. Dice si ha parado algo.
    pub(super) async fn apartar_vetadas(&self, filas: &mut Vec<Transferencia>) -> bool {
        let mut vetadas: Vec<Transferencia> =
            filas.extract_if(.., |f| !self.se_admite(f)).collect();
        // Las que constan y no tiene ningún motor solo pueden venir de antes: con una vez basta.
        let sin_motor = {
            let mut vistas = self.vistas();
            !std::mem::replace(&mut vistas.la_base, true)
        };
        if sin_motor {
            for d in self.inner.store.listar().unwrap_or_default() {
                if veto::alguno([d.nombre.as_str()])
                    && !vetadas.iter().any(|v| v.infohash == d.infohash)
                {
                    vetadas.push(sin_motor_ya(d));
                }
            }
        }
        let mut alguna = false;
        let se_comparten = std::mem::take(&mut self.vistas().se_comparten);
        for nombre in se_comparten {
            alguna |= self.dejar_de_dar(None, &nombre).await;
        }
        for v in vetadas {
            let ficha = self.inner.store.obtener(&v.infohash).ok().flatten();
            // Mientras se comprueba el disco no se sabe si está entera: sin nada apuntado, se espera a que acabe.
            if v.comprobando && ficha.is_none() {
                self.vistas().la_base = false;
                continue;
            }
            let restos = self.restos_de(&v, ficha.as_ref());
            if v.motor == EngineKind::Amule {
                self.dejar_de_dar(ficha.as_ref(), &v.nombre).await;
            }
            if let (EngineKind::Video, Some(videos)) = (v.motor, self.videos_instancia()) {
                videos.borrar_lo_que_lleva(&v.infohash).await;
            }
            // Con su motor apagado no se puede aún: no se enseña, y en la vuelta siguiente se repite.
            if Box::pin(self.quitar(&v.infohash)).await.is_err() {
                self.vistas().la_base = false;
                continue;
            }
            alguna = true;
            borrar(&restos);
        }
        alguna
    }

    /// Apunta uno que aMule está dando, si no se admite: puede no tener ficha, o haber llegado después a una
    /// carpeta que ya se compartía. Dice si lo es.
    pub(super) fn vetado_al_compartir(&self, hash: &str, nombre: &str) -> bool {
        let mut vistas = self.vistas();
        let llave = format!("ed2k:{hash}");
        if vistas.nombres.get(&llave).is_some_and(|n| n == nombre) {
            return false;
        }
        if veto::alguno([nombre]) {
            vistas.se_comparten.push(nombre.to_owned());
            return true;
        }
        vistas.nombres.insert(llave, nombre.to_owned());
        false
    }

    /// Que aMule deje de dar un archivo entero. En su carpeta comparte todo lo que hay, así que sale de ella;
    /// una de la persona se deja de compartir, y su archivo no se toca.
    async fn dejar_de_dar(&self, d: Option<&Descarga>, nombre: &str) -> bool {
        let mut hecho = false;
        let (suya, fuera) = (self.carpeta_de_ed2k(), self.carpeta_general());
        if let (Some(suya), Some(fuera)) = (suya, fuera) {
            let aparte = fuera.join(APARTE);
            for ruta in self.archivos_de_ed2k(d, nombre).unwrap_or_default() {
                if ruta.starts_with(&suya)
                    && ruta.is_file()
                    && std::fs::create_dir_all(&aparte).is_ok()
                {
                    hecho |= mover_sin_pisar(&ruta, &aparte, nombre).is_ok();
                }
            }
        }
        for carpeta in self.carpetas_en_ed2k() {
            if carpeta.join(nombre).is_file() {
                hecho |= self.soltar_carpeta_de_ed2k(&carpeta).await.is_ok();
            }
        }
        if hecho && let Ok(cliente) = self.amule_cliente().await {
            cliente.recargar_compartidos().await;
        }
        hecho
    }

    fn vistas(&self) -> std::sync::MutexGuard<'_, Admitidas> {
        self.inner
            .admitidas
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Se decide una vez por nombre: esto pasa por aquí cada segundo.
    fn se_admite(&self, f: &Transferencia) -> bool {
        // Se llamaba de otra forma, y al empezar se ha visto lo que era.
        if f.estado == EstadoDescarga::Error
            && self.motivo_fallo(&f.infohash).as_deref() == Some(NO)
        {
            return false;
        }
        if self.vistas().nombres.get(&f.infohash) == Some(&f.nombre) {
            return true;
        }
        // Lo de un torrent, con los nombres que traía aunque se le hayan cambiado.
        let suyo = (f.motor == EngineKind::Rqbit)
            .then(|| self.rqbit_actual())
            .flatten()
            .map(|motor| {
                let dentro = motor.originales_de(&f.infohash).unwrap_or_default();
                (motor.nombre_original(&f.infohash), dentro)
            });
        let vetada = veto::alguno([f.nombre.as_str()])
            || suyo.as_ref().is_some_and(|(nombre, dentro)| {
                let archivos = dentro.iter().map(|(_, r)| r.as_path());
                veto::torrent_vetado(nombre.as_deref(), archivos)
            });
        // Sin saber qué trae todavía no está decidido.
        let se_sabe = suyo.is_none_or(|(_, dentro)| !dentro.is_empty());
        if !vetada && se_sabe {
            self.vistas()
                .nombres
                .insert(f.infohash.clone(), f.nombre.clone());
        }
        !vetada
    }

    /// Lo que ha dejado en el disco una que no ha terminado. Al abrir, lo entero se comprueba otra vez y mientras
    /// tanto no lo parece: vale también lo que constaba.
    fn restos_de(&self, f: &Transferencia, ficha: Option<&Descarga>) -> Restos {
        let propia = self.inner.store.es_compartido_propio(&f.infohash);
        let constaba = ficha.is_some_and(|d| d.terminada() || d.progreso >= 100.0);
        if f.estado == EstadoDescarga::Completada
            || f.terminada()
            || constaba
            || propia.unwrap_or(true)
        {
            return Restos::default();
        }
        match f.motor {
            EngineKind::Rqbit => self
                .rqbit_actual()
                .and_then(|m| {
                    let (salida, archivos) = m.rutas_archivos(&f.infohash).ok()?;
                    let base = m.carpeta_base();
                    let suyas = archivos
                        .iter()
                        .flat_map(|a| {
                            let arriba = a.ancestors().skip(1);
                            arriba.take_while(|c| c.starts_with(&salida) && *c != base)
                        })
                        .map(Path::to_path_buf)
                        .collect();
                    Some(Restos { archivos, suyas })
                })
                .unwrap_or_default(),
            EngineKind::Directa => Restos {
                archivos: f.ruta.as_deref().map(ruta_parcial_de).into_iter().collect(),
                suyas: Vec::new(),
            },
            // aMule y los vídeos quitan lo suyo.
            EngineKind::Amule | EngineKind::Video => Restos::default(),
        }
    }
}

/// Lo que hay que borrar de una a medias.
#[derive(Default)]
struct Restos {
    archivos: Vec<PathBuf>,
    /// Sus carpetas, las de dentro antes: también se llaman como él.
    suyas: Vec<PathBuf>,
}

fn borrar(restos: &Restos) {
    for archivo in &restos.archivos {
        let _ = std::fs::remove_file(archivo);
    }
    // Solo se van las que han quedado vacías.
    for carpeta in &restos.suyas {
        let _ = std::fs::remove_dir(carpeta);
    }
}

fn sin_motor_ya(d: Descarga) -> Transferencia {
    Transferencia {
        infohash: d.infohash,
        nombre: d.nombre,
        progreso: d.progreso,
        estado: d.estado,
        tamano: d.tamano,
        motor: d.motor,
        velocidad: None,
        restante: None,
        ruta: d.ruta.map(PathBuf::from),
        subida: None,
        subido: None,
        pares: None,
        comprobando: false,
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;
    use std::net::TcpListener;

    use librqbit::{AddTorrent, AddTorrentOptions};

    use super::*;
    use crate::directa::Directas;
    use crate::importar::ejemplo::{datos, torrent};
    use crate::manager::pruebas::{AmuleQueApunta, con_ed2k_en, leer_peticion};
    use crate::store::Store;

    const HUELLA: &str = "0123456789abcdef0123456789abcdef";

    /// Las dos señales se componen aquí: ni el código ni un fallo dicen un título de estos.
    fn vetado() -> String {
        format!("{}{} {}yo", "po", "rn", 3 * 4)
    }

    fn base(que: &str) -> PathBuf {
        let base = std::env::temp_dir().join(format!("undaload-veto-{que}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        for carpeta in ["bajadas", "sesion"] {
            std::fs::create_dir_all(base.join(carpeta)).expect("carpeta");
        }
        base.canonicalize().expect("ruta")
    }

    fn gestor(base: &Path) -> EngineManager {
        EngineManager::nueva(Store::en_memoria().expect("store"))
            .con_rqbit_persistente(&base.join("bajadas"), &base.join("sesion"))
    }

    /// El motivo es siempre el mismo, sin decir de qué se trataba.
    fn no_pasa<T>(que: crate::Result<T>, caso: &str) {
        let dicho = que.err().map(|e| e.to_string());
        assert_eq!(dicho.as_deref(), Some(NO), "{caso}");
    }

    #[tokio::test]
    async fn no_entra_por_ninguna_puerta_ni_deja_rastro() {
        let base = base("puertas");
        let m = gestor(&base);
        let amule = AmuleQueApunta::para(&m).await;
        let malo = vetado();
        let cifrado = malo.replace(' ', "%20");
        no_pasa(
            m.agregar_en(&format!("ed2k://|file|{cifrado}.avi|9|{HUELLA}|/"), None)
                .await,
            "eD2k",
        );
        assert!(amule.pedido().is_empty(), "a aMule no le llega nada");
        let iman = format!("magnet:?xt=urn:btih:{HUELLA}01234567&dn={cifrado}");
        no_pasa(m.agregar_en(&iman, None).await, "magnet");
        no_pasa(m.mirar_magnet(&iman).await, "mirar un magnet");
        let de_un_archivo = torrent(&malo, &[("a.avi", datos(9, 1))], true);
        no_pasa(super::super::TorrentMirado::leer(de_un_archivo), "torrent");
        let por_dentro = torrent(
            "Vacaciones",
            &[(&format!("{malo}/a.avi"), datos(9, 1))],
            false,
        );
        no_pasa(
            super::super::TorrentMirado::leer(por_dentro),
            "lo de dentro de un torrent",
        );
        let suyo = base.join("Mis cosas");
        std::fs::create_dir_all(suyo.join(&malo)).expect("carpeta");
        no_pasa(
            m.compartir(&suyo, crate::compartir::OpcionesCompartir::default())
                .await,
            "compartir",
        );
        assert!(m.store().listar().expect("leer").is_empty());
        assert!(m.rqbit().await.expect("motor").listar().is_empty());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// El enlace no decía nada; lo que trae, sí. Aquí entra por debajo de la puerta, como lo que ya tuviera una
    /// sesión de antes.
    #[tokio::test]
    async fn lo_que_ya_tenia_el_motor_se_para_y_se_va() {
        let base = base("sesion");
        let m = gestor(&base);
        let motor = m.rqbit().await.expect("motor");
        let por_dentro = format!("{}/a.avi", vetado());
        let bytes = torrent("Vacaciones", &[(&por_dentro, datos(40_000, 1))], false);
        let opciones = AddTorrentOptions {
            paused: true,
            ..AddTorrentOptions::default()
        };
        motor
            .session()
            .add_torrent(AddTorrent::from_bytes(bytes), Some(opciones))
            .await
            .expect("entra");
        assert_eq!(motor.listar().len(), 1);
        while motor.listar()[0].comprobando {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        // Al abrir se comprueba otra vez: lo que constaba entero no se borra, y lo que iba a medias, sí.
        let fila = Transferencia {
            estado: EstadoDescarga::Descargando,
            progreso: 0.0,
            comprobando: true,
            ..motor.listar()[0].clone()
        };
        let constaba = |progreso| Descarga {
            infohash: fila.infohash.clone(),
            nombre: "Vacaciones".into(),
            motor: EngineKind::Rqbit,
            estado: EstadoDescarga::Pausada,
            progreso,
            tamano: None,
            ruta: None,
        };
        let borraria = |p| m.restos_de(&fila, Some(&constaba(p))).archivos.len();
        assert_eq!((borraria(100.0), borraria(40.0)), (0, 1));
        let panorama = m.panorama().await.expect("panorama");
        assert!(panorama.filas.is_empty() && panorama.se_ha_parado_algo);
        assert!(motor.listar().is_empty(), "sigue en el motor");
        let quedan = std::fs::read_dir(base.join("bajadas")).expect("carpeta");
        assert_eq!(quedan.count(), 0, "ni sus carpetas, que se llaman como él");
        let otra = m.panorama().await.expect("panorama");
        assert!(!otra.se_ha_parado_algo, "se dice una vez");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Contesta `cuerpo` a todo lo que se le pida, según lo que lleve la petición.
    fn servidor(contesta: impl Fn(&str) -> String + Send + 'static) -> u16 {
        let escucha = TcpListener::bind((crate::rqbit::anfitrion(), 0)).expect("escucha");
        let puerto = escucha.local_addr().expect("puerto").port();
        std::thread::spawn(move || {
            for mut flujo in escucha.incoming().flatten() {
                if let Some(peticion) = leer_peticion(&mut flujo) {
                    let _ = flujo.write_all(contesta(&peticion).as_bytes());
                }
            }
        });
        puerto
    }

    /// Ya no tiene ficha, y está entero: aMule da todo lo que hay en su carpeta.
    #[tokio::test]
    async fn lo_que_amule_sigue_dando_sale_de_su_carpeta() {
        let base = base("comparte");
        let nombre = format!("{}.avi", vetado());
        let suyo = nombre.clone();
        let puerto = servidor(move |peticion| {
            let cuerpo = if peticion.contains("/api/v1/downloads") {
                serde_json::json!({ "downloads": [] })
            } else if peticion.contains("/api/v1/shared?") {
                serde_json::json!({ "shared": [
                    { "hash": HUELLA, "name": suyo, "size_bytes": 4, "incomplete": false },
                ]})
            } else {
                serde_json::json!({ "status": "ok", "ok": true })
            }
            .to_string();
            let largo = cuerpo.len();
            format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {largo}\r\nConnection: close\r\n\r\n{cuerpo}"
            )
        });
        let m = con_ed2k_en(gestor(&base), puerto).await;
        let suya = m.carpeta_de_ed2k().expect("tiene carpeta");
        std::fs::create_dir_all(&suya).expect("carpeta");
        std::fs::write(suya.join(&nombre), b"hola").expect("archivo");
        let panorama = m.panorama().await.expect("panorama");
        assert!(panorama.se_ha_parado_algo && panorama.filas.is_empty());
        assert_eq!(std::fs::read_dir(&suya).expect("carpeta").count(), 0);
        let aparte = m.carpeta_general().expect("general").join(APARTE);
        assert!(!aparte.starts_with(&suya));
        assert_eq!(std::fs::read_dir(aparte).expect("aparte").count(), 1);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// La persona le ha puesto otro nombre y la dirección no dice nada: se sabe cuando contesta el servidor.
    #[tokio::test]
    async fn una_directa_que_se_para_al_empezar_no_se_queda_en_la_lista() {
        let base = base("directa");
        let nombre = vetado();
        let puerto = servidor(move |_| {
            format!(
                "HTTP/1.1 200 OK\r\nContent-Length: 4\r\nContent-Disposition: attachment; \
                 filename=\"{nombre}.avi\"\r\nConnection: close\r\n\r\nhola"
            )
        });
        let m = gestor(&base);
        let directas = Directas::nueva_para_pruebas(&base.join("directas"));
        *m.inner.directas.lock().expect("directas") = Some(directas.clone());
        let url = format!("http://{}:{puerto}/a?id=3", crate::rqbit::anfitrion());
        let id = m
            .agregar_directa(&url, Some("vacaciones.avi"), None)
            .expect("todavía no se sabe");
        let mut parada = false;
        for _ in 0..200 {
            parada |= m.panorama().await.expect("panorama").se_ha_parado_algo;
            if parada {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        assert!(parada, "se dice");
        assert!(directas.transferencias().is_empty(), "sigue en su motor");
        assert_eq!(m.store().obtener(&id).expect("leer"), None);
        assert_eq!(
            std::fs::read_dir(base.join("bajadas"))
                .expect("hay")
                .count(),
            0
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn la_base_no_apunta_uno_ni_le_cambia_el_nombre_a_otro() {
        let m = EngineManager::nueva(Store::en_memoria().expect("store"));
        let ficha = |nombre: String| Descarga {
            infohash: HUELLA.into(),
            nombre,
            motor: EngineKind::Amule,
            estado: EstadoDescarga::Completada,
            progreso: 100.0,
            tamano: Some(9),
            ruta: None,
        };
        no_pasa(m.store().alta(&ficha(vetado())), "alta");
        m.store().alta(&ficha("Una".into())).expect("la corriente");
        no_pasa(m.store().guardar_nombre(HUELLA, &vetado()), "nombre");
    }

    /// De una lista se baja lo demás, y de lo que no se admite solo se dice que no.
    #[tokio::test]
    async fn en_una_lista_solo_se_queda_lo_que_no_se_admite() {
        use crate::video::{DeLista, ElementoLista};
        let base = base("lista");
        let m = gestor(&base)
            .con_directas(&base.join("sesion"))
            .en_pausa(true);
        let elemento = |n: usize, titulo: String| {
            let url = format!("https://ejemplo.org/{n}.jpg");
            (
                n,
                ElementoLista {
                    url,
                    titulo,
                    ..ElementoLista::default()
                },
            )
        };
        let lista = DeLista {
            elegidos: vec![elemento(1, "Un faro".into()), elemento(2, vetado())],
            total: 2,
            numerar: false,
        };
        let alta = m
            .agregar_imagenes(&lista, &base.join("bajadas"))
            .expect("entra lo demás");
        assert_eq!((alta.ids.len(), alta.fallos.len()), (1, 0));
        assert_eq!(m.store().listar().expect("leer").len(), 1);
        let _ = std::fs::remove_dir_all(&base);
    }
}
