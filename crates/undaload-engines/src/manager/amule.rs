//! eD2k y Kad: el `amuled` que gobierna la app y cómo consigue ID alta.

use std::net::{IpAddr, Ipv4Addr};
use std::path::Path;
use std::sync::PoisonError;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use undaload_piezas::Pieza;

use super::llegada::CARPETA_ED2K;
use super::otro_puerto::de_ed2k;
use super::{BackoffAmuled, Causa, EngineManager, Mudanza, Reserva};
use crate::Result;
use crate::amule::{AmlueapiClient, Id, Kad};
use crate::amuled::{self, Amuled, AvanceAmule, OpcionesAmule, PuertosAmule};
use crate::direccion::Sitio;
use crate::puertos::{self, Permiso, Problema, Protocolo};

/// Tiempo máximo esperando a que el servidor eD2k conceda ID alta tras reconectar.
const ESPERA_ID_ALTA: Duration = Duration::from_secs(60);
/// Lo que se espera a que Kad compruebe que llegan sus conexiones; suele tardar unos 25 segundos.
const ESPERA_KAD_ABIERTO: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 45 });
/// Servidores que se prueban cuando solo ellos dicen que no se llega.
const SERVIDORES_A_PROBAR: usize = 3;

/// Un paso ejecutado durante la comprobación de ID alta.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paso {
    /// Descripción breve para la persona.
    pub que: String,
    /// `true` si el paso salió bien.
    pub bien: bool,
}

/// Datos para guiar la apertura manual de puertos en el router.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Guia {
    /// IP de la puerta de enlace, si se descubrió.
    pub ip_router: Option<IpAddr>,
    /// IP local de este Mac, si se descubrió.
    pub ip_local: Option<IpAddr>,
    /// Puertos exactos a redirigir (externo = interno).
    pub puertos: Vec<(u16, Protocolo)>,
}

/// Resultado de intentar conseguir ID alta en eD2k.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InformeIdAlta {
    /// `true` si aMule quedó con ID alta.
    pub alta: bool,
    /// El servidor ha dado ID baja. Sin ella ni la alta, aMule no ha llegado a conectar.
    pub baja: bool,
    /// Secuencia de pasos y resultados.
    pub pasos: Vec<Paso>,
    /// Cómo está Kad, si se sabe.
    pub kad: Option<Kad>,
    /// Puerto que ocupa el aMule de la persona, abierto ahora: cerrado, se podrían probar los suyos.
    pub otro_amule: Option<u16>,
    /// Guía manual si no se pudo obtener ID alta automáticamente.
    pub guia: Option<Guia>,
    /// Lo que dice el Firewall de macOS. Sin permiso no se sabe nada del router.
    pub permiso: Permiso,
    /// Los puertos llegaban y han dejado de llegar al cambiar la dirección de este Mac.
    pub mudanza: Option<Mudanza>,
    /// El router ha abierto los puertos porque se le ha pedido.
    pub los_abre: bool,
    /// Los datos para reservarle la dirección en el router.
    pub reserva: Option<Reserva>,
    /// No es el puerto: esta red deja pasar la web y no el P2P.
    pub filtrada: bool,
    /// En el router lo tiene otro aparato: abrirlo a mano no sirve, hay que usar otro.
    pub ocupado: Option<u16>,
}

impl InformeIdAlta {
    fn con_filtro() -> Self {
        Self {
            alta: false,
            filtrada: true,
            ..Self::con_id_alta(None)
        }
    }

    /// Un servidor ha dado la ID alta: se llega desde fuera, y no hay nada que arreglar.
    #[must_use]
    pub fn con_id_alta(kad: Option<Kad>) -> Self {
        Self {
            alta: true,
            baja: false,
            pasos: Vec::new(),
            kad,
            otro_amule: None,
            guia: None,
            permiso: Permiso::Concedido,
            mudanza: None,
            los_abre: false,
            reserva: None,
            filtrada: false,
            ocupado: None,
        }
    }
}

impl EngineManager {
    /// Configura un aMule propio y aislado en `carpeta` (no arranca hasta llamar a
    /// [`activar_amule`](EngineManager::activar_amule) o añadir un enlace `ed2k://`).
    #[must_use]
    pub fn con_amule_propio(mut self, carpeta: &Path) -> Self {
        self.editar_interno(|m| {
            m.amule_propio_carpeta = Some(carpeta.to_path_buf());
        });
        self
    }

    /// Pasa a su carpeta lo que dejó en la general. Lee archivos enteros: no se espera por ello.
    fn recoger_aparte(&self) {
        let gestor = self.clone();
        tokio::spawn(async move {
            let aparte = gestor.clone();
            let movidos = tokio::task::spawn_blocking(move || aparte.recoger_lo_de_ed2k()).await;
            match movidos {
                Ok(Ok(0)) | Err(_) => {}
                Ok(Ok(_)) => {
                    if let Ok(cliente) = gestor.amule_cliente().await {
                        cliente.recargar_compartidos().await;
                    }
                }
                Ok(Err(e)) => undaload_sistema::diario::anotar("eD2k", crate::fallos::causa(&e)),
            }
        });
    }

    /// Instala (si hace falta) y arranca el aMule propio de forma idempotente.
    pub async fn activar_amule(&self, avisar: impl Fn(AvanceAmule)) -> Result<()> {
        let carpeta = self
            .inner
            .amule_propio_carpeta
            .clone()
            .ok_or(crate::manager::SIN_CARPETAS)?;
        // Guarda en la carpeta de descargas y pide sus puertos al router. Con una VPN no va a arrancar.
        if self.salida_de_la_app().is_none() {
            self.estrenar_carpeta();
            self.estrenar_red().await;
        }
        let mut guardia = self.inner.amule_propio.lock().await;
        let _arrancando = self.arrancando_ed2k();
        self.exigir_abierta()?;
        // Antes de mirar la red: si se elige una VPN mientras arranca, no llega a arrancar.
        let corte = self.corte_de_red();
        if let Some(red) = self.salida_de_la_app() {
            let cual = if undaload_sources::net::proxy::lo_es(&red) {
                "el proxy".to_owned()
            } else {
                format!("la VPN elegida ({red})")
            };
            return Err(format!("no puede ir solo por {cual}, así que queda apagado").into());
        }
        if let Some(otro) = self.el_mismo_abierto() {
            self.inner.ed2k_espera.store(true, Ordering::Relaxed);
            return Err(format!(
                "{otro} está abierto, y en la red eres la misma persona en los dos. Ciérralo y sigue solo"
            )
            .into());
        }
        self.inner.ed2k_espera.store(false, Ordering::Relaxed);
        if let Some(ref mut daemon) = *guardia
            && daemon.vivo()
            && AmlueapiClient::nueva(daemon.url_api())
                .ping()
                .await
                .unwrap_or(false)
        {
            avisar(AvanceAmule::Listo);
            return Ok(());
        }
        let general = self
            .carpeta_general()
            .unwrap_or_else(|| carpeta.join("descargas"));
        let descargas = general.join(CARPETA_ED2K);
        let cuota = self.cuotas().ed2k;
        self.preparar_filtro_amule().await?;
        // Está siempre en marcha: el único rato en que se puede cambiar por otra versión es este.
        let componentes = self.gestor_de_componentes();
        if let Some(componentes) = &componentes {
            componentes.estrenar_la_lista(Pieza::Amule).await;
        }
        let arrancar = Amuled::instalar_y_arrancar_con_opciones(
            &carpeta,
            &descargas,
            false,
            OpcionesAmule {
                elegibles: Some(general),
                interfaz: None,
                limite_bajada: cuota.bajada,
                limite_subida: cuota.subida,
            },
            |ip| self.ip_bloqueada(IpAddr::V4(ip)),
            avisar,
        );
        let daemon = tokio::select! {
            biased;
            () = corte.cancelled() => return Err("se ha elegido otra red mientras arrancaba".into()),
            arrancado = arrancar => arrancado,
        };
        let daemon = match (daemon, &componentes) {
            (Ok(daemon), _) => daemon,
            (Err(e), Some(componentes)) => {
                // Si se acaba de cambiar vuelve la de antes, y arranca en el próximo intento.
                componentes.se_ha_caido(Pieza::Amule).await;
                return Err(e);
            }
            (Err(e), None) => return Err(e),
        };
        let cliente = daemon.cliente()?;
        // Si no lo admite, se verá más tarde, pero se baja igual.
        let _ = cliente.primero_lo_que_se_ve().await;
        *self.inner.amule_cliente.lock().await = Some(cliente);
        self.vigia().estrenar(daemon.servidores().to_vec());
        self.inner.estado_ed2k.arranca(daemon.puertos().into());
        *guardia = Some(daemon);
        self.recoger_aparte();
        self.soltar_las_vacias();
        *self
            .inner
            .amule_backoff
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = BackoffAmuled::default();
        let gestor = self.clone();
        tokio::spawn(async move { gestor.acabar_altas_de_ed2k().await });
        Ok(())
    }

    /// Lo apaga sin esperar a que se despida de la red.
    pub(super) async fn apagar_amule_ya(&self) {
        self.no_aplazar_ed2k();
        *self.inner.amule_cliente.lock().await = None;
        if let Some(mut daemon) = self.inner.amule_propio.lock().await.take() {
            daemon.detener_ya().await;
        }
        if let Some(mapeo) = self.inner.amule_mapeo.lock().await.take() {
            mapeo.cerrar().await;
        }
    }

    /// Detiene el aMule propio y cierra los mapeos de puertos si estaban activos.
    pub async fn detener_amule(&self) {
        self.no_aplazar_ed2k();
        self.inner.ed2k_espera.store(false, Ordering::Relaxed);
        if let Some(mapeo) = self.inner.amule_mapeo.lock().await.take() {
            mapeo.cerrar().await;
        }
        *self.inner.amule_cliente.lock().await = None;
        if let Some(mut daemon) = self.inner.amule_propio.lock().await.take() {
            daemon.detener().await;
        }
    }

    /// Abre los tres puertos de aMule en el router, vuelve a entrar y comprueba si hay ID alta. Si no la
    /// hay, dice la causa y, si se puede hacer algo, qué.
    ///
    /// Si el router no se deja y la persona ya tenía un aMule, se prueban los puertos de ese: suelen
    /// estar redirigidos. Se quedan solo si con ellos hay ID alta.
    ///
    /// `pedida`: lo ha pedido la persona, y entonces se vuelve a mirar si la red filtra.
    pub async fn asegurar_id_alta(&self, pedida: bool) -> Result<InformeIdAlta> {
        let _turno = self.inner.ed2k_turno.lock().await;
        let cliente = self.amule_cliente().await?;
        // Con la red filtrada, ni los puertos ni la dirección tienen nada que ver.
        if self.vigia().filtrada && (!pedida || self.mirar_filtro(&cliente).await) {
            return Ok(InformeIdAlta::con_filtro());
        }
        let fin = self.sin_vpn(self.conseguir_id_alta()).await;
        if let Ok(informe) = &fin {
            let id = match (informe.alta, informe.baja) {
                (true, _) => Some(Id::Alta),
                (false, true) => Some(Id::Baja),
                (false, false) => None,
            };
            let estado = &self.inner.estado_ed2k;
            estado.mira(id, informe.kad, false, Instant::now());
            // No ha entrado en ningún sitio: o no hay Internet, o hay un filtro.
            let fuera = matches!(
                informe.kad,
                None | Some(Kad::Desconectado | Kad::Conectando)
            );
            if !informe.alta && !informe.baja && fuera && self.mirar_filtro(&cliente).await {
                return Ok(InformeIdAlta::con_filtro());
            }
        }
        self.vigia().anotar_id(fin.as_ref().is_ok_and(|i| i.alta));
        fin
    }

    async fn conseguir_id_alta(&self) -> Result<InformeIdAlta> {
        let mut informe = self.pedir_id_alta().await?;
        let Some(config) = self.config_amule() else {
            return Ok(informe);
        };
        if crate::rqbit::solo_en_este_mac() {
            return Ok(informe);
        }
        if informe.alta {
            self.apuntar_llegada(informe.los_abre).await;
            return Ok(informe);
        }
        let sitio = self.inner.casa.red.sitio().await;
        // Con macOS cortando la entrada, ni los puertos propios ni los del otro aMule dicen nada.
        let permiso = self.permiso_ed2k().await;
        informe.permiso = permiso.unwrap_or(Permiso::Concedido);
        if informe.permiso != Permiso::Concedido {
            return Ok(informe);
        }
        let ya = amuled::leer_heredados(&config);
        let Some(usados) = self.puertos_de_amule().await else {
            return Ok(informe);
        };
        let en_uso = ya.clone().filter(|h| h.vale && h.tcp == usados.tcp);
        let (mudanza, reserva) = self.direccion_de_los_puertos().await;
        if informe.los_abre {
            // Un repetidor que hace de router puede abrir los suyos, y no sirve de nada: detrás está el
            // de verdad.
            informe.mudanza = mudanza.filter(|m| !matches!(m.causa, Causa::OtraDireccion { .. }));
        } else {
            (informe.mudanza, informe.reserva) = (mudanza, reserva);
            if informe.mudanza.is_none() && en_uso.is_some() {
                informe.mudanza = sitio.as_ref().map(sin_saber_la_de_antes);
            }
            // Los abrió la persona a mano: otros tampoco llegarían.
            if en_uso.is_some() || informe.mudanza.as_ref().is_some_and(en_la_red_buena) {
                return Ok(informe);
            }
        }
        if let Some(h) = en_uso {
            // El router obedece y aun así no llegan: los tendrá dados a otro equipo. Con los propios,
            // que no son de nadie, sí puede.
            let descartados = amuled::Heredados {
                vale: false,
                sitio,
                ..h
            };
            amuled::guardar_heredados(&config, &descartados)?;
            let otro = self.con_otros_puertos().await?;
            return Ok(InformeIdAlta {
                mudanza: informe.mudanza.filter(|_| !otro.alta),
                ..otro
            });
        }
        let Some((tcp, udp)) = amuled::conf_del_otro_amule()
            .and_then(|r| std::fs::read_to_string(r).ok())
            .and_then(|t| amuled::puertos_en_conf(&t))
        else {
            return Ok(informe);
        };
        if ya.is_some_and(|h| (h.tcp, h.udp) == (tcp, udp) && (h.vale || h.sitio == sitio)) {
            return Ok(informe);
        }
        if !amuled::heredables(tcp, udp) {
            informe.otro_amule = Some(tcp);
            return Ok(informe);
        }
        let heredados = amuled::Heredados {
            tcp,
            udp,
            vale: true,
            sitio,
        };
        amuled::guardar_heredados(&config, &heredados)?;
        if let Ok(mut nuevo) = self.con_otros_puertos().await
            && nuevo.alta
        {
            // En el router pueden ser ya de otro aparato, y entonces va por otros.
            if self.puertos_de_amule().await.is_some_and(|p| p.tcp == tcp) {
                nuevo.pasos.push(Paso {
                    que: format!(
                        "Se usan los puertos de tu aMule, {tcp} y {udp}, ya abiertos en el router"
                    ),
                    bien: true,
                });
            }
            return Ok(nuevo);
        }
        // Tampoco llegaban: se vuelve a los propios. Solo se descartan del todo si consta que macOS
        // dejaba entrar; si no se pudo saber, otro día se prueban de nuevo.
        if permiso == Some(Permiso::Concedido) {
            amuled::guardar_heredados(
                &config,
                &amuled::Heredados {
                    vale: false,
                    ..heredados
                },
            )?;
        } else {
            amuled::olvidar_heredados(&config)?;
        }
        self.detener_amule().await;
        self.activar_amule(|_| {}).await?;
        Ok(informe)
    }

    /// Vuelve a arrancar con los puertos que toquen ahora y pide otra vez la ID alta.
    async fn con_otros_puertos(&self) -> Result<InformeIdAlta> {
        self.detener_amule().await;
        self.activar_amule(|_| {}).await?;
        let informe = self.pedir_id_alta().await?;
        if informe.alta {
            self.apuntar_llegada(informe.los_abre).await;
        }
        Ok(informe)
    }

    pub(super) async fn puertos_de_amule(&self) -> Option<PuertosAmule> {
        self.inner
            .amule_propio
            .lock()
            .await
            .as_ref()
            .map(Amuled::puertos)
    }

    /// La persona ha abierto su aMule y Undaload está usando los puertos de ese: se los deja y sigue con
    /// los propios. Dice si ha hecho falta.
    pub(super) async fn ceder_puertos_al_otro_amule(&self) -> bool {
        let Some(config) = self.config_amule() else {
            return false;
        };
        let Some(usados) = self.puertos_de_amule().await else {
            return false;
        };
        let suyos = amuled::leer_heredados(&config).is_some_and(|h| h.vale && h.tcp == usados.tcp);
        // Mirar los procesos tarda unos milisegundos: no se hace esperar a los demás.
        let abierto = || tokio::task::spawn_blocking(amuled::otro_amule_abierto);
        if !suyos || !abierto().await.unwrap_or(false) {
            return false;
        }
        let _turno = self.inner.ed2k_turno.lock().await;
        self.inner.estado_ed2k.cede();
        self.detener_amule().await;
        // Si no arranca, la revisión de cada minuto lo vuelve a intentar.
        self.activar_amule(|_| {}).await.is_ok()
    }

    async fn pedir_id_alta(&self) -> Result<InformeIdAlta> {
        let cliente = self.amule_cliente().await?;
        let puertos_lista = {
            let guardia = self.inner.amule_propio.lock().await;
            let daemon = guardia
                .as_ref()
                .ok_or("eD2k no está en marcha: enciéndelo antes")?;
            de_ed2k(daemon.puertos())
        };

        self.asegurar_id_alta_con(&cliente, puertos_lista).await
    }

    async fn asegurar_id_alta_con(
        &self,
        cliente: &AmlueapiClient,
        puertos_lista: Vec<(u16, Protocolo)>,
    ) -> Result<InformeIdAlta> {
        let mut pasos = Vec::new();
        let dudoso = self.inner.ed2k_dudoso.swap(false, Ordering::AcqRel);
        if !dudoso
            && let Ok(actual) = cliente.conexion().await
            && actual.ed2k == Some(Id::Alta)
            && actual.kad == Some(Kad::Abierto)
        {
            pasos.push(Paso {
                que: "Ya tienes ID alta en eD2k, y Kad está abierto".to_string(),
                bien: true,
            });
            return Ok(InformeIdAlta {
                alta: true,
                baja: false,
                kad: actual.kad,
                otro_amule: None,
                pasos,
                guia: None,
                permiso: Permiso::Concedido,
                mudanza: None,
                los_abre: self.inner.amule_mapeo.lock().await.is_some(),
                reserva: None,
                filtrada: false,
                ocupado: None,
            });
        }

        // Cerrar mapeo previo antes de reabrir para evitar duplicados.
        if let Some(previo) = self.inner.amule_mapeo.lock().await.take() {
            previo.cerrar().await;
        }
        let (diag, mapeo) = puertos::abrir(&self.inner.apuntes_router, &puertos_lista).await;
        if let Some(usados) = self.puertos_de_amule().await
            && self.buscar_otros_de_ed2k(&diag, usados).await?
        {
            self.detener_amule().await;
            self.activar_amule(|_| {}).await?;
            return Box::pin(self.pedir_id_alta()).await;
        }
        let tres_abiertos = diag.abiertos.len() == puertos_lista.len();
        if let Some(m) = mapeo {
            *self.inner.amule_mapeo.lock().await = Some(m);
        }
        if tres_abiertos {
            let metodo = diag.metodo.map_or("router", puertos::Metodo::nombre);
            pasos.push(Paso {
                que: format!("Puertos abiertos mediante {metodo}"),
                bien: true,
            });
        } else {
            let razon = describir_problema(diag.problema.as_ref());
            pasos.push(Paso {
                que: format!("No se pudieron abrir los tres puertos: {razon}"),
                bien: false,
            });
        }

        let fw = puertos::estado_cortafuegos().await;
        if let Some(estado) = fw {
            if estado.bloquear_todo {
                pasos.push(Paso {
                    que: "El Firewall de macOS bloquea todas las conexiones entrantes".to_string(),
                    bien: false,
                });
            } else if estado.activo {
                pasos.push(Paso {
                    que: "El Firewall de macOS está activo; permite conexiones a aMule si lo pide"
                        .to_string(),
                    bien: true,
                });
            } else {
                pasos.push(Paso {
                    que: "El Firewall de macOS no bloquea conexiones entrantes".to_string(),
                    bien: true,
                });
            }
        }

        // «Conectar» no hace nada si ya se está dentro, aunque sea con ID baja: aMule entra al
        // arrancar, antes de que se abran los puertos, y hay que salir y volver a entrar.
        let antes = cliente.conexion().await.ok();
        let mut entro = antes.as_ref().and_then(|c| c.desde);
        let _ = cliente.desconectar("ed2k").await;
        let kad_reciente = tres_abiertos && antes.is_some_and(|c| c.kad != Some(Kad::Abierto));
        if kad_reciente {
            // Si no, Kad no vuelve a mirar si llega gente hasta dentro de una hora.
            let _ = cliente.desconectar("kad").await;
        }
        if let Err(err) = cliente.conectar("both").await {
            pasos.push(Paso {
                que: format!(
                    "No se pudo reconectar a eD2k/Kad: {}",
                    crate::fallos::causa(&err)
                ),
                bien: false,
            });
        } else {
            pasos.push(Paso {
                que: "Reconectando a eD2k y Kad".to_string(),
                bien: true,
            });
        }

        let mut ultima_conexion = None;
        let mut limite = tokio::time::Instant::now() + ESPERA_ID_ALTA;
        let mut probados: Vec<Ipv4Addr> = Vec::new();
        let mut cambios = 0;
        let mut respuesta = None;
        loop {
            if let Ok(con) = cliente.conexion().await {
                if con.ed2k == Some(Id::Alta) && (entro.is_none() || con.desde != entro) {
                    // Kad se comprueba aparte y tarda algo más: mejor esperar que decir que no.
                    let mut kad = con.kad;
                    let limite = tokio::time::Instant::now() + ESPERA_KAD_ABIERTO;
                    while kad != Some(Kad::Abierto) && tokio::time::Instant::now() < limite {
                        tokio::time::sleep(Duration::from_secs(2)).await;
                        if let Ok(con) = cliente.conexion().await {
                            kad = con.kad;
                        }
                    }
                    pasos.push(Paso {
                        que: "eD2k concedió ID alta".to_string(),
                        bien: true,
                    });
                    return Ok(InformeIdAlta {
                        alta: true,
                        baja: false,
                        kad,
                        otro_amule: None,
                        pasos,
                        guia: None,
                        permiso: Permiso::Concedido,
                        mudanza: None,
                        los_abre: tres_abiertos,
                        reserva: None,
                        filtrada: false,
                        ocupado: None,
                    });
                }
                let contesta =
                    con.ed2k == Some(Id::Baja) && (con.desde.is_none() || con.desde != entro);
                if contesta {
                    let desde = *respuesta.get_or_insert_with(tokio::time::Instant::now);
                    if con.kad_llega == Some(true) && cambios < SERVIDORES_A_PROBAR {
                        // A la gente de Kad sí le llega: el puerto está bien y falla el servidor.
                        probados.extend(con.servidor_ip);
                        let Some(otro) = self.mejor_servidor(&probados) else {
                            break;
                        };
                        probados.push(*otro.ip());
                        cambios += 1;
                        entro = con.desde;
                        respuesta = None;
                        limite = tokio::time::Instant::now() + ESPERA_ID_ALTA;
                        if cliente.conectar_a(otro).await.is_ok() {
                            pasos.push(Paso {
                                que: "Se prueba otro servidor: a Kad sí le llega".to_string(),
                                bien: true,
                            });
                        }
                    } else if desde.elapsed() >= ESPERA_KAD_ABIERTO {
                        // Dicen que no los dos: es el puerto, y otro servidor diría lo mismo.
                        ultima_conexion = Some(con);
                        break;
                    }
                }
                ultima_conexion = Some(con);
            }
            if tokio::time::Instant::now() >= limite {
                break;
            }
            tokio::time::sleep(Duration::from_secs(if cfg!(test) { 0 } else { 2 })).await;
        }

        if cambios > 0
            && let Some(mejor) = self.mejor_servidor(&[])
        {
            // Ninguno ha dado ID alta: puestos a tenerla baja, en el que más conviene.
            let _ = cliente.conectar_a(mejor).await;
        }
        let causa = diagnosticar_causa_id_baja(
            &diag,
            fw,
            ultima_conexion
                .as_ref()
                .and_then(|c| c.ip_publica.as_deref()),
            tres_abiertos,
        );
        pasos.push(Paso {
            que: causa,
            bien: false,
        });
        let ocupado = match diag.problema {
            Some(Problema::Ocupado { consta }) => Some(consta),
            _ => None,
        };
        Ok(InformeIdAlta {
            alta: false,
            baja: ultima_conexion
                .as_ref()
                .is_some_and(|c| c.ed2k == Some(Id::Baja)),
            kad: ultima_conexion.as_ref().and_then(|c| c.kad),
            otro_amule: None,
            pasos,
            ocupado: ocupado.map(|_| puertos_lista[0].0),
            guia: (ocupado != Some(true)).then_some(Guia {
                ip_router: diag.ip_router,
                ip_local: diag.ip_local,
                puertos: puertos_lista,
            }),
            permiso: Permiso::Concedido,
            mudanza: None,
            los_abre: tres_abiertos,
            reserva: None,
            filtrada: false,
        })
    }

    /// Lo que dice el Firewall de macOS del `amuled` en marcha.
    pub async fn permiso_ed2k(&self) -> Option<Permiso> {
        let ejecutable = self
            .inner
            .amule_propio
            .lock()
            .await
            .as_ref()
            .map(|d| d.ejecutable().to_owned());
        match ejecutable {
            Some(ruta) if !crate::rqbit::solo_en_este_mac() => {
                puertos::permiso_entrante(&ruta).await
            }
            _ => Some(Permiso::Concedido),
        }
    }

    /// Quien habla con aMule, si está en marcha. Se da una copia: en un `if let`, `lock().await.clone()` no suelta el
    /// cerrojo hasta que acaba el bloque.
    pub(super) async fn amule_cliente(&self) -> Result<AmlueapiClient> {
        self.inner
            .amule_cliente
            .lock()
            .await
            .clone()
            .ok_or_else(|| "eD2k no está en marcha".into())
    }
}

/// Consta que llegaban, aunque sea de antes de que se apuntara desde dónde: no se sabe cuál era la
/// dirección, pero que haya cambiado sigue siendo lo más probable.
fn sin_saber_la_de_antes(ahora: &Sitio) -> Mudanza {
    Mudanza {
        antes: None,
        ahora: ahora.mac,
        causa: Causa::OtraDireccion { intruso: None },
    }
}

/// ¿Sigue en la red donde se abrieron los puertos? En otra podrían servir los del otro aMule.
fn en_la_red_buena(m: &Mudanza) -> bool {
    !matches!(m.causa, Causa::OtraRed { en_casa: false })
}

fn describir_problema(problema: Option<&Problema>) -> String {
    match problema {
        Some(Problema::SinRouter) => "no se encuentra el router".to_string(),
        Some(Problema::PorOtroLado) => "se descarga por una VPN o un proxy".to_string(),
        Some(Problema::SinPermiso) => "macOS no deja a Undaload usar la red local".to_string(),
        Some(Problema::RouterNoAdmite) => {
            "el router no deja que las apps abran puertos".to_string()
        }
        Some(Problema::Cgnat) => {
            "tu operador comparte la IP entre varios clientes (CG-NAT)".to_string()
        }
        Some(Problema::DobleNat) => "hay dos routers seguidos".to_string(),
        Some(Problema::Rechazado(motivo)) => {
            undaload_sistema::diario::anotar("router", motivo);
            "el router no aceptó abrir los puertos".to_string()
        }
        Some(Problema::Ocupado { .. }) => {
            "en el router ya los tiene otro aparato de la casa".to_string()
        }
        Some(Problema::CortafuegosMac) => "el Firewall de macOS bloquea las entradas".to_string(),
        None => "no se pudo abrir ningún puerto".to_string(),
    }
}

fn diagnosticar_causa_id_baja(
    diag: &puertos::Diagnostico,
    fw: Option<puertos::EstadoCortafuegos>,
    ip_publica_amule: Option<&str>,
    tres_abiertos: bool,
) -> String {
    if let Some(ip_ext) = diag.ip_externa {
        if puertos::es_cgnat(ip_ext) {
            return "Otros no pueden llegar a ti en eD2k: tu operador reparte la misma dirección entre varios clientes (CG-NAT)"
                .to_string();
        }
        if puertos::es_privada(ip_ext) {
            return "Otros no pueden llegar a ti en eD2k: hay dos routers seguidos".to_string();
        }
        if let Some(pub_str) = ip_publica_amule
            && let Ok(pub_ip) = pub_str.parse::<IpAddr>()
            && pub_ip != ip_ext
        {
            return "Otros no pueden llegar a ti en eD2k: hay dos routers seguidos".to_string();
        }
    }
    if fw.is_some_and(|e| e.bloquear_todo) {
        return "Otros no pueden llegar a ti en eD2k: el Firewall de macOS bloquea todas las conexiones entrantes"
            .to_string();
    }
    if !tres_abiertos {
        return format!(
            "Otros no pueden llegar a ti en eD2k: {}",
            describir_problema(diag.problema.as_ref())
        );
    }
    if diag.abierto_sin_ip_externa() {
        return "El router dice que ha abierto los puertos de eD2k, pero no se ha podido comprobar desde fuera"
            .to_string();
    }
    if fw.is_some_and(|e| e.activo) {
        return "Otros no pueden llegar a ti en eD2k: los puertos están abiertos, pero el Firewall de macOS está activo o el servidor no respondió"
            .to_string();
    }
    "Otros no pueden llegar a ti en eD2k: su servidor no confirmó la conexión entrante en 60 s"
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manager::pruebas::{con_ed2k_en, leer_peticion};
    use crate::rqbit::OpcionesRed;
    use crate::store::Store;
    use std::io::Write;
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    #[tokio::test]
    async fn asegurar_id_alta_pasa_de_baja_a_alta_con_stub() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let puerto = listener.local_addr().expect("addr").port();
        let conecto = Arc::new(Mutex::new(false));
        let conecto_srv = conecto.clone();
        std::thread::spawn(move || {
            for flujo in listener.incoming() {
                let Ok(mut flujo) = flujo else { continue };
                let Some(peticion) = leer_peticion(&mut flujo) else {
                    continue;
                };
                let (status, cuerpo) = if peticion.contains("POST /api/v1/auth/login") {
                    ("200 OK", r#"{"token":"tok-id","role":"admin"}"#)
                } else if peticion.contains("POST /api/v1/networks/connect") {
                    *conecto_srv.lock().expect("lock") = true;
                    ("202 Accepted", r#"{"message":"connecting"}"#)
                } else if peticion.contains("GET /api/v1/status") {
                    if *conecto_srv.lock().expect("lock") {
                        (
                            "200 OK",
                            r#"{"ed2k":{"state":"connected","high_id":true,"user_id":1234567890,"public_ip":"203.0.113.10","server_name":"Stub"},"kad":{"state":"connected","firewalled_tcp":false}}"#,
                        )
                    } else {
                        (
                            "200 OK",
                            r#"{"ed2k":{"state":"connected","high_id":false,"user_id":100,"public_ip":null,"server_name":"Stub"},"kad":{"state":"connected","firewalled_tcp":true}}"#,
                        )
                    }
                } else if peticion.contains("GET /api/v1/kad") {
                    if *conecto_srv.lock().expect("lock") {
                        (
                            "200 OK",
                            r#"{"state":"connected","firewalled_tcp":false,"firewalled_udp":false,"public_ip":"203.0.113.10"}"#,
                        )
                    } else {
                        (
                            "200 OK",
                            r#"{"state":"connected","firewalled_tcp":true,"firewalled_udp":true,"public_ip":null}"#,
                        )
                    }
                } else {
                    ("200 OK", "{}")
                };
                let _ = write!(
                    &mut flujo,
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",
                    cuerpo.len()
                );
                let _ = flujo.flush();
            }
        });

        let cliente = AmlueapiClient::nueva_con_clave(&format!("http://127.0.0.1:{puerto}"), "pw");
        let manager = EngineManager::nueva(Store::en_memoria().expect("store"));
        let informe = manager
            .asegurar_id_alta_con(
                &cliente,
                vec![
                    (24662, Protocolo::Tcp),
                    (24672, Protocolo::Udp),
                    (24665, Protocolo::Udp),
                ],
            )
            .await
            .expect("informe");
        manager.detener_amule().await;
        assert!(informe.alta, "pasos: {:?}", informe.pasos);
        assert!(informe.guia.is_none());
        assert!(*conecto.lock().expect("lock"));
    }

    /// Un aMule de mentira que hace lo que el de verdad: «conectar» estando dentro no hace nada, y la ID
    /// la da el servidor al entrar. `da_alta` dice con qué servidor (cero, el que elija él) y tras cuántas
    /// entradas; `kad`, si a su gente le llega.
    fn amule_simulado(
        kad: bool,
        da_alta: impl Fn(&str, usize) -> bool + Send + 'static,
    ) -> (AmlueapiClient, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let puerto = listener.local_addr().expect("addr").port();
        let ordenes = Arc::new(Mutex::new(Vec::new()));
        let anotar = ordenes.clone();
        std::thread::spawn(move || {
            // Al arrancar entra solo, antes de que se abran los puertos: ID baja.
            let (mut dentro, mut alta, mut entradas) = (true, false, 0);
            let mut cual = "203.0.113.1".to_owned();
            for flujo in listener.incoming() {
                let Ok(mut flujo) = flujo else { continue };
                let Some(peticion) = leer_peticion(&mut flujo) else {
                    continue;
                };
                let ruta = peticion.split(' ').nth(1).unwrap_or_default().to_owned();
                if peticion.starts_with("POST") {
                    anotar.lock().expect("lock").push(ruta.clone());
                }
                if ruta.ends_with("/networks/disconnect") && peticion.contains("ed2k") {
                    dentro = false;
                }
                let otro = ruta
                    .strip_prefix("/api/v1/servers/by-address/")
                    .and_then(|r| r.strip_suffix("/connect"));
                if otro.is_some() || ruta.ends_with("/networks/connect") && !dentro {
                    entradas += 1;
                    dentro = true;
                    alta = da_alta(otro.unwrap_or("0"), entradas);
                    if let Some((ip, _)) = otro.and_then(|o| o.split_once(':')) {
                        ip.clone_into(&mut cual);
                    }
                }
                let cuerpo = format!(
                    r#"{{"ed2k":{{"state":"{}","high_id":{alta},"server_ip":"{cual}","connected_since_at":{entradas}}},"kad":{{"state":"connected","firewalled_tcp":{}}}}}"#,
                    if dentro { "connected" } else { "disconnected" },
                    !kad
                );
                let _ = write!(
                    &mut flujo,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",
                    cuerpo.len()
                );
            }
        });
        let cliente = AmlueapiClient::nueva(&format!("http://127.0.0.1:{puerto}"));
        (cliente, ordenes)
    }

    #[tokio::test]
    async fn con_id_baja_se_sale_y_se_vuelve_a_entrar() {
        let (cliente, ordenes) = amule_simulado(true, |_, entradas| entradas == 1);
        let m = EngineManager::nueva(Store::en_memoria().expect("store"));
        let informe = m.asegurar_id_alta_con(&cliente, Vec::new()).await;
        assert!(informe.expect("informe").alta);
        let ordenes = ordenes.lock().expect("lock").clone();
        assert_eq!(
            ordenes,
            ["/api/v1/networks/disconnect", "/api/v1/networks/connect"]
        );
    }

    #[tokio::test]
    async fn si_a_kad_le_llega_se_prueba_otro_servidor_y_si_no_no() {
        let bueno = "203.0.113.2:4232";
        let sondeados =
            || crate::ed2k::servidores::de_prueba(&["203.0.113.1:4232", bueno, "203.0.113.3:4232"]);
        let (cliente, ordenes) = amule_simulado(true, move |cual, _| cual == bueno);
        let m = EngineManager::nueva(Store::en_memoria().expect("store"));
        m.vigia().servidores = sondeados();
        let informe = m.asegurar_id_alta_con(&cliente, Vec::new()).await;
        assert!(informe.expect("informe").alta);
        let hechas = ordenes.lock().expect("lock").clone();
        assert_eq!(
            hechas.len(),
            3,
            "sin volver al que acaba de decir que no: {hechas:?}"
        );

        // Nadie llega: es el puerto, y no se molesta a los demás servidores.
        let (cliente, ordenes) = amule_simulado(false, |_, _| false);
        m.vigia().servidores = sondeados();
        let informe = m
            .asegurar_id_alta_con(&cliente, Vec::new())
            .await
            .expect("informe");
        assert!(!informe.alta && informe.baja);
        let ordenes = ordenes.lock().expect("lock").clone();
        assert!(
            ordenes.iter().all(|o| !o.contains("/servers/")),
            "{ordenes:?}"
        );
    }

    /// Lo que pasó de verdad: la web iba y no contestaba ni un servidor. Se dice, aMule deja de insistir y,
    /// cuando se puede, sigue solo.
    #[tokio::test]
    async fn una_red_que_filtra_se_dice_y_se_deja_de_insistir() {
        use crate::ed2k::servidores::{PuestaAlDia, de_prueba};
        let (cliente, ordenes) = amule_simulado(false, |_, _| false);
        let m = EngineManager::nueva(Store::en_memoria().expect("store"));
        *m.inner.amule_cliente.lock().await = Some(cliente.clone());
        let mut mudos = de_prueba(&["203.0.113.1:4232", "203.0.113.2:4232", "203.0.113.3:4232"]);
        for s in &mut mudos {
            s.estado = None;
        }
        let hay = |servidores| {
            m.vigia().simulada = Some(PuestaAlDia {
                servidores,
                hay_web: true,
            });
        };
        hay(mudos);
        assert!(m.mirar_filtro(&cliente).await);
        assert!(m.mirar_filtro(&cliente).await);
        assert_eq!(
            std::mem::take(&mut *ordenes.lock().expect("lock")),
            ["/api/v1/networks/disconnect"],
            "se para una vez"
        );
        let informe = m.asegurar_id_alta(false).await.expect("informe");
        assert!(informe.filtrada && !informe.baja && informe.guia.is_none());
        let error = m.buscar_ed2k("ubuntu", &[], |_| {}).await.expect_err("no");
        assert_eq!(error.to_string(), crate::manager::RED_FILTRADA);
        assert!(!m.ed2k_pide_puertos().await, "hace nada que se miró");
        assert!(
            ordenes.lock().expect("lock").is_empty(),
            "ni una llamada más"
        );

        hay(de_prueba(&["203.0.113.1:4232"]));
        assert!(!m.mirar_filtro(&cliente).await);
        assert_eq!(*ordenes.lock().expect("lock"), ["/api/v1/networks/connect"]);
        assert_eq!(m.vigia().servidores.len(), 1);
    }

    /// Tras cambiar de red, aMule sigue diciendo que tiene ID alta en una conexión que ya no llega a
    /// nadie: hay que soltarla y volver a entrar, una sola vez.
    #[tokio::test]
    async fn con_otra_red_no_se_da_por_buena_la_id_alta_de_antes() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let puerto = listener.local_addr().expect("addr").port();
        let ordenes = Arc::new(Mutex::new(Vec::new()));
        let anotar = ordenes.clone();
        std::thread::spawn(move || {
            for flujo in listener.incoming() {
                let Ok(mut flujo) = flujo else { continue };
                let Some(peticion) = leer_peticion(&mut flujo) else {
                    continue;
                };
                for orden in ["disconnect", "connect"] {
                    if peticion.contains(&format!("/networks/{orden}")) {
                        anotar.lock().expect("lock").push(orden);
                    }
                }
                let cuerpo = r#"{"ed2k":{"state":"connected","high_id":true,"user_id":1234567890},"kad":{"state":"connected","firewalled_tcp":false}}"#;
                let _ = write!(
                    &mut flujo,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cuerpo}",
                    cuerpo.len()
                );
            }
        });
        let cliente = AmlueapiClient::nueva(&format!("http://127.0.0.1:{puerto}"));
        let manager = EngineManager::nueva(Store::en_memoria().expect("store"));
        let hechas = || std::mem::take(&mut *ordenes.lock().expect("lock"));
        let pedir = || manager.asegurar_id_alta_con(&cliente, Vec::new());
        assert!(pedir().await.expect("informe").alta);
        assert!(hechas().is_empty(), "sin cambios no se toca");
        manager.red_nueva().await;
        assert!(pedir().await.expect("informe").alta);
        assert_eq!(hechas(), ["disconnect", "connect"]);

        // Con los puertos abiertos a mano no se piden, pero también hay que volver a entrar.
        let manager = con_ed2k_en(manager.clone(), puerto).await;
        manager.reconectar_ed2k().await;
        assert!(hechas().is_empty(), "ya estaba hecho");
        manager.red_nueva().await;
        manager.reconectar_ed2k().await;
        assert_eq!(hechas(), ["disconnect", "connect"]);
        assert!(pedir().await.expect("informe").alta);
        assert!(hechas().is_empty(), "una vez basta");
    }

    #[tokio::test]
    #[ignore = "prueba en vivo: descarga e instala aMule 3.2.0, conecta a eD2k/Kad y busca ubuntu"]
    async fn en_vivo_amule_instala_conecta_busca_y_apaga() {
        let dir = std::env::temp_dir().join(format!("undaload-amule-vivo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("crear carpeta temporal");
        crate::manager::ed2k::amule_ya_instalado(&dir);

        let manager =
            EngineManager::nueva(Store::en_memoria().expect("store")).con_amule_propio(&dir);
        let ultimo_porcentaje = Arc::new(Mutex::new(0_u64));
        let ultimo_cb = ultimo_porcentaje.clone();
        manager
            .activar_amule(move |avance| match avance {
                AvanceAmule::Descargando { hechos, total } => {
                    let pct = (hechos * 100) / total.max(1);
                    let mut u = ultimo_cb.lock().expect("lock");
                    if pct >= *u + 20 || pct == 100 {
                        *u = pct;
                        println!("avance: descargando {pct}% ({hechos}/{total} B)");
                    }
                }
                otro => println!("avance: {otro:?}"),
            })
            .await
            .expect("activar_amule");

        // Esperar hasta 90 s a que eD2k o Kad conecten.
        let limite = tokio::time::Instant::now() + Duration::from_secs(90);
        let mut ultima = None;
        while tokio::time::Instant::now() < limite {
            if let Ok(con) = manager
                .inner
                .amule_cliente
                .lock()
                .await
                .clone()
                .expect("en marcha")
                .conexion()
                .await
            {
                let ed2k_ok = con.ed2k.is_some();
                let kad_ok = matches!(con.kad, Some(Kad::Abierto | Kad::Cortafuegos));
                ultima = Some(con);
                if ed2k_ok && kad_ok {
                    break;
                }
            }
            tokio::time::sleep(Duration::from_secs(3)).await;
        }
        if let Some(con) = &ultima {
            // Nunca imprimir la IP pública en la salida.
            println!(
                "conexion: ed2k={:?} kad={:?} servidor={:?} ip_publica_presente={}",
                con.ed2k,
                con.kad,
                con.servidor,
                con.ip_publica.is_some()
            );
        } else {
            println!("conexion: sin respuesta");
        }

        manager.vigia().en_vivo = true;
        let red = manager.red_ed2k().await.expect("red");
        println!("servidores: {}", red.servidores.len());
        assert!(!red.servidores.is_empty());
        let otro = red
            .servidores
            .iter()
            .find(|s| Some(&s.nombre) != red.conexion.servidor.as_ref())
            .expect("otro servidor");
        manager
            .ordenar_red_ed2k(&crate::amule::OrdenEd2k::Conectar(otro.id))
            .await
            .expect("cambiar de servidor");
        manager
            .ordenar_red_ed2k(&crate::amule::OrdenEd2k::Renovar)
            .await
            .expect("renovar");

        let resultados = manager
            .buscar_ed2k("ubuntu", &[], |n| println!("llegan {}", n.len()))
            .await;
        match resultados {
            Ok(mut lista) => {
                println!("busqueda ubuntu: {} resultados", lista.len());
                for r in lista.iter().take(5) {
                    println!("  - {} ({} B, {:?} fuentes)", r.nombre, r.tamano, r.fuentes);
                }
                // Con una imagen oficial en marcha, su ficha cuenta con qué nombres se comparte.
                lista.retain(|r| r.nombre.to_lowercase().ends_with(".iso"));
                lista.sort_by_key(|r| std::cmp::Reverse(r.fuentes));
                if let Some(iso) = lista.first() {
                    println!("se baja {}", iso.nombre);
                    manager.agregar(&iso.enlace, None).await.expect("agregar");
                    let limite = tokio::time::Instant::now() + Duration::from_secs(120);
                    while tokio::time::Instant::now() < limite {
                        let det = manager.detalle(&iso.hash).await.expect("detalle");
                        if !det.nombres.is_empty() {
                            println!("{:?}\n{:?}", det.nombres, det.opiniones);
                            break;
                        }
                        tokio::time::sleep(Duration::from_secs(5)).await;
                    }
                }
            }
            Err(err) => println!("busqueda ubuntu error: {err}"),
        }

        manager.detener_amule().await;
        tokio::time::sleep(Duration::from_millis(500)).await;

        let dir_str = dir.to_string_lossy().into_owned();
        let ps = std::process::Command::new("/bin/ps")
            .args(["-ax", "-o", "pid,command"])
            .output()
            .expect("ps");
        let ps_txt = String::from_utf8_lossy(&ps.stdout);
        let residuos_proc: Vec<&str> = ps_txt
            .lines()
            .filter(|l| l.contains(&dir_str) && (l.contains("amuled") || l.contains("amuleapi")))
            .collect();
        println!("procesos residuales: {}", residuos_proc.len());

        let mount = std::process::Command::new("/sbin/mount")
            .output()
            .expect("mount");
        let mount_txt = String::from_utf8_lossy(&mount.stdout);
        let residuos_mnt: Vec<&str> = mount_txt.lines().filter(|l| l.contains(&dir_str)).collect();
        println!("montajes residuales: {}", residuos_mnt.len());

        assert!(
            residuos_proc.is_empty(),
            "quedaron procesos: {residuos_proc:?}"
        );
        assert!(
            residuos_mnt.is_empty(),
            "quedaron montajes: {residuos_mnt:?}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn diagnostico_distingue_abierto_sin_ip_externa() {
        let diag = puertos::Diagnostico {
            ip_local: Some("192.168.1.10".parse().expect("ip")),
            ip_router: Some("192.168.1.1".parse().expect("ip")),
            ip_externa: None,
            metodo: Some(puertos::Metodo::Upnp),
            abiertos: vec![(24662, Protocolo::Tcp)],
            problema: None,
        };
        assert!(diag.abierto_sin_ip_externa());
        let msg = diagnosticar_causa_id_baja(&diag, None, None, true);
        assert!(msg.contains("no se ha podido comprobar desde fuera"));
    }

    #[tokio::test]
    async fn un_enlace_de_ed2k_arranca_el_amule_propio_si_tiene_donde() {
        let base = std::env::temp_dir().join(format!("undaload-mgr-ed2k-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("base");

        let sin_carpeta = EngineManager::nueva(Store::en_memoria().expect("store"));
        let err = sin_carpeta
            .agregar_en(
                "ed2k://|file|a.iso|1|8B54A3C20FAE9E4B9F7E0C2C8C01B6B1|/",
                None,
            )
            .await
            .expect_err("sin carpeta de aMule propio");
        assert_eq!(err.to_string(), crate::manager::SIN_CARPETAS);

        // Con carpeta propia en un archivo regular (falla al crear subcarpetas, sin red): se ha
        // intentado arrancar.
        let archivo_bloqueo = base.join("bloqueo");
        std::fs::write(&archivo_bloqueo, b"x").expect("bloqueo");
        let con_propio = EngineManager::nueva(Store::en_memoria().expect("store"))
            .con_amule_propio(&archivo_bloqueo);
        let err = con_propio
            .agregar_en(
                "ed2k://|file|a.iso|1|8B54A3C20FAE9E4B9F7E0C2C8C01B6B1|/",
                None,
            )
            .await
            .expect_err("no puede arrancar");
        assert_ne!(err.to_string(), crate::manager::SIN_CARPETAS);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn activar_amule_rechaza_interfaz_vpn_inexistente() {
        let base = std::env::temp_dir().join(format!("undaload-mgr-amvpn-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let manager = EngineManager::nueva(Store::en_memoria().expect("store"))
            .con_amule_propio(&base)
            .con_opciones_red(OpcionesRed {
                puerto: 0,
                upnp: false,
                interfaz: Some("interfaz_inexistente_undaload99".to_string()),
                ..OpcionesRed::default()
            });
        let err = manager
            .activar_amule(|_| {})
            .await
            .expect_err("debe rechazar sin interfaz VPN");
        assert!(err.to_string().contains("interfaz_inexistente_undaload99"));
        // Con un proxy, tampoco, aunque los torrents vayan por la conexión de siempre.
        manager.fijar_red(None, Some("proxy-de-la-app-de-prueba".to_owned()));
        let err = manager
            .activar_amule(|_| {})
            .await
            .expect_err("no sabe ir por él");
        assert!(err.to_string().contains("el proxy"), "{err}");
        assert!(!base.exists(), "no se ha instalado ni escrito nada");
        let _ = std::fs::remove_dir_all(&base);
    }
}
