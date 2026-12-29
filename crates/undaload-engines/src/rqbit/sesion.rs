use librqbit::ConnectionOptions;
use undaload_sources::net::proxy;

use super::*;

/// Alta de algo que ya está en `carpeta`: librqbit solo sigue con archivos que existan si se le deja
/// escribir en ellos.
pub(super) fn opciones_sobre_datos(carpeta: &Path, pausado: bool) -> Result<AddTorrentOptions> {
    Ok(AddTorrentOptions {
        paused: pausado,
        overwrite: true,
        output_folder: Some(
            carpeta
                .to_str()
                .ok_or("la carpeta no es UTF-8 válido")?
                .to_owned(),
        ),
        ..AddTorrentOptions::default()
    })
}

/// El `.torrent` con los rastreadores que tiene ahora, que pueden no ser los de su alta.
pub(super) fn bytes_con_sus_rastreadores(handle: &ManagedTorrent) -> Result<Vec<u8>> {
    let bytes = handle
        .with_metadata(|m| m.torrent_bytes.clone())
        .map_err(|_| "todavía no se sabe qué trae el torrent")?;
    let lista: Vec<String> = handle.trackers().into_iter().map(String::from).collect();
    bencode::con_rastreadores(&bytes, &lista)
}

impl RqbitEngine {
    /// Lo que hace falta para volver a tener un torrent en otro sitio: su `.torrent`, con los
    /// rastreadores que ha puesto la persona y sin los de `publicos`, que puso la app; su carpeta y
    /// los archivos elegidos.
    pub(crate) fn para_copia(
        &self,
        infohash: &str,
        publicos: &[String],
    ) -> Result<(Vec<u8>, PathBuf, Option<Vec<usize>>)> {
        let handle = self.torrent(infohash)?;
        let bytes = bytes_con_sus_rastreadores(&handle)?;
        let lista: Vec<String> = bencode::rastreadores(&bytes)?
            .into_iter()
            .filter(|u| !publicos.contains(u))
            .collect();
        let bytes = bencode::con_rastreadores(&bytes, &lista)?;
        let elegidos = handle.only_files();
        Ok((bytes, handle.output_folder().to_path_buf(), elegidos))
    }
}

/// El estado de un torrent contando solo lo elegido, sin el relleno que los v2 e híbridos llevan entre
/// archivos: con muchos pequeños ocuparía más que ellos.
pub(super) fn estadisticas(handle: &ManagedTorrent) -> TorrentStats {
    let mut stats = handle.stats();
    let elegidos: Option<HashSet<usize>> = handle.only_files().map(|e| e.into_iter().collect());
    let medido = handle.with_metadata(|meta| {
        if !meta.file_infos.iter().any(|f| f.attrs.padding) {
            return None;
        }
        let (mut hecho, mut total) = (0, 0);
        for (i, archivo) in meta.file_infos.iter().enumerate() {
            if archivo.attrs.padding || elegidos.as_ref().is_some_and(|e| !e.contains(&i)) {
                continue;
            }
            let bajado = stats.file_progress.get(i).copied().unwrap_or(0);
            total += archivo.len;
            hecho += bajado.min(archivo.len);
        }
        Some((hecho, total))
    });
    if let Ok(Some((hecho, total))) = medido {
        // Mientras comprueba el disco no dice cuánto hay de cada archivo.
        stats.progress_bytes = if stats.file_progress.is_empty() && stats.total_bytes > 0 {
            (total as f64 * stats.progress_bytes as f64 / stats.total_bytes as f64) as u64
        } else {
            hecho
        };
        stats.total_bytes = total;
    }
    stats
}

pub(super) async fn restaurar_seleccion_en_sesion(
    session: &Arc<Session>,
    handle: &Arc<ManagedTorrent>,
    previa: Option<&[usize]>,
) -> Result<()> {
    let conjunto: HashSet<usize> = match previa {
        Some(lista) => lista.iter().copied().collect(),
        None => handle
            .with_metadata(|meta| {
                meta.file_infos
                    .iter()
                    .enumerate()
                    .filter(|(_, fi)| !fi.attrs.padding)
                    .map(|(idx, _)| idx)
                    .collect::<HashSet<_>>()
            })
            .map_err(|_| "todavía no se sabe qué trae el torrent")?,
    };
    if !conjunto.is_empty() {
        // El texto de la biblioteca sube tal cual: quien llama mira si aún se estaba iniciando.
        session
            .update_only_files(handle, &conjunto)
            .await
            .map_err(|e| format!("{e:#}"))?;
    }
    Ok(())
}

/// Lo que se espera a que otro Undaload que se está cerrando acabe de guardar.
const ESPERA_SESION: Duration = Duration::from_secs(20);

/// Las sesiones que tiene abiertas este proceso. macOS las suelta solo si el proceso desaparece.
static ABIERTAS: Mutex<Option<HashMap<PathBuf, std::fs::File>>> = Mutex::new(None);

/// Se queda con la carpeta de la sesión. Dos procesos con la misma se pisarían lo guardado, y al cerrar la
/// app sigue guardando un momento sin que se vea: si se abre otra vez, la nueva espera a que acabe.
pub(super) async fn tomar_sesion(carpeta: &Path) -> Result<()> {
    if candado(&ABIERTAS)
        .as_ref()
        .is_some_and(|a| a.contains_key(carpeta))
    {
        return Ok(());
    }
    std::fs::create_dir_all(carpeta)?;
    let archivo = std::fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(carpeta.join("en-uso"))?;
    let limite = tokio::time::Instant::now() + ESPERA_SESION;
    while let Err(e) = archivo.try_lock() {
        // Hay discos que no saben bloquear: ahí no se puede saber, y no es motivo para no abrir.
        if !matches!(e, std::fs::TryLockError::WouldBlock) {
            break;
        }
        if tokio::time::Instant::now() >= limite {
            return Err("hay otra copia de Undaload abierta con las mismas descargas".into());
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    candado(&ABIERTAS)
        .get_or_insert_default()
        .insert(carpeta.to_path_buf(), archivo);
    Ok(())
}

pub(super) fn soltar_sesion(carpeta: &Path) {
    if let Some(abiertas) = candado(&ABIERTAS).as_mut() {
        abiertas.remove(carpeta);
    }
}

/// Las direcciones en las que no se busca un rastreador: las de este Mac y su red.
fn es_de_casa(ip: std::net::IpAddr) -> bool {
    #[cfg(test)]
    if crate::banco::EN_MARCHA.load(std::sync::atomic::Ordering::Relaxed) && ip.is_loopback() {
        return false;
    }
    undaload_sources::net::ip_es_local(ip)
}

/// Con quién no se habla de torrents aunque alguien lo nombre: un rastreador, la DHT, otra persona o un
/// magnet pueden dar la dirección del router. Los que se encuentran en la propia red los exceptúa el motor.
pub(super) fn par_de_casa(ip: std::net::IpAddr) -> bool {
    undaload_sources::net::ip_es_local(ip) || es_de_mi_enlace(ip)
}

/// Lo mismo, dejando fuera este Mac.
fn par_de_casa_y_no_de_este_mac(ip: std::net::IpAddr) -> bool {
    !ip.is_loopback() && par_de_casa(ip)
}

/// Con IPv6, los aparatos de casa tienen direcciones públicas, y quien ve la de este Mac sabe cómo empiezan
/// las demás.
fn es_de_mi_enlace(ip: std::net::IpAddr) -> bool {
    /// Cada cuánto se mira: cambia al cambiar de red.
    const VALE: Duration = Duration::from_secs(10);
    static MIA: Mutex<Option<(std::time::Instant, Option<Ipv6Addr>)>> = Mutex::new(None);
    let std::net::IpAddr::V6(ip) = ip else {
        return false;
    };
    let mut mia = candado(&MIA);
    if mia.is_none_or(|(cuando, _)| cuando.elapsed() >= VALE) {
        *mia = Some((std::time::Instant::now(), mi_ipv6()));
    }
    mia.and_then(|(_, yo)| yo)
        .is_some_and(|yo| mismo_enlace(yo, ip))
}

pub(super) fn mismo_enlace(una: Ipv6Addr, otra: Ipv6Addr) -> bool {
    una.segments()[..4] == otra.segments()[..4]
}

/// La dirección con la que este Mac sale por IPv6. Conectar un socket UDP solo la elige: no envía nada.
fn mi_ipv6() -> Option<Ipv6Addr> {
    let socket = std::net::UdpSocket::bind((Ipv6Addr::UNSPECIFIED, 0)).ok()?;
    socket
        .connect((
            Ipv6Addr::new(0x2606, 0x4700, 0x4700, 0, 0, 0, 0, 0x1111),
            443,
        ))
        .ok()?;
    match socket.local_addr().ok()?.ip() {
        std::net::IpAddr::V6(ip) if !ip.is_unspecified() => Some(ip),
        _ => None,
    }
}

/// En las pruebas, con él la sesión no arranca. Uno ocupado no sirve para probarlo: se pasa al siguiente.
#[cfg(test)]
pub(crate) const PUERTO_QUE_NO_ARRANCA: u16 = 1;

/// Crea una sesión librqbit con escucha entrante activa, salvo con `sin_escuchar`, y reintento si el puerto está ocupado.
/// Si se especifica `interfaz` y no existe, falla de inmediato sin arrancar nada.
pub(super) async fn crear_sesion_con_red(
    carpeta: &Path,
    sesion_dir: Option<PathBuf>,
    red: &OpcionesRed,
    blocklist_url: Option<String>,
    corte: Option<CancellationToken>,
    propios: Option<OwnFiles>,
) -> Result<(Arc<Session>, Option<Adaptador>)> {
    #[cfg(test)]
    if red.puerto == PUERTO_QUE_NO_ARRANCA {
        return Err("con este puerto no arranca".into());
    }
    // Los torrents llenan la línea y la cola del router, y lo demás de la casa espera detrás. Así, mientras
    // hay cola, se apartan; y solos van igual de deprisa.
    librqbit::courtesy::give_way(true);
    // Por un proxy solo va lo que conecta: ni DHT, ni gente de la red local, ni quien quiera llamar.
    let por_proxy = red.interfaz.as_deref().filter(|p| proxy::lo_es(p));
    let paso = match por_proxy {
        Some(por) => Some(
            proxy::para_torrents(por).ok_or("los torrents esperan a que se pueda usar el proxy")?,
        ),
        None => None,
    };
    let interfaz = red.interfaz.as_deref().filter(|_| por_proxy.is_none());
    let adaptador = interfaz.map(Adaptador::actual).transpose()?;
    let direccion = adaptador.as_ref().map(|a| (a.ipv4, a.ipv6));
    let mut puertos = Vec::new();
    if red.puerto == 0 || red.sin_escuchar {
        puertos.push(0);
    } else {
        puertos.push(red.puerto);
        for salto in 1..=10u16 {
            if let Some(siguiente) = red.puerto.checked_add(salto)
                && siguiente != 0
            {
                puertos.push(siguiente);
            }
        }
        puertos.push(0);
    }

    let arranque_dht = match interfaz {
        Some(interfaz) => Some(nodos_de_arranque(interfaz).await),
        None => None,
    };
    let mut ultimo_error = String::new();
    for puerto in puertos {
        // En macOS, un socket dual-stack `[::]:P` puede enlazar aunque `0.0.0.0:P` ya esté
        // ocupado por otro proceso. Evitamos pisar un puerto IPv4 en uso cuando no hay interfaz.
        if red.interfaz.is_none() && puerto != 0 && puerto_ipv4_ocupado(puerto) {
            ultimo_error = format!("el puerto {puerto} ya está en uso");
            continue;
        }
        const IPV4: (std::net::IpAddr, bool) = (std::net::IpAddr::V4(Ipv4Addr::UNSPECIFIED), true);
        const IPV6: (std::net::IpAddr, bool) = (std::net::IpAddr::V6(Ipv6Addr::UNSPECIFIED), false);
        let anfitriones: &[(std::net::IpAddr, bool)] = match direccion {
            // Atada a una interfaz se escucha en una de sus direcciones, y casi toda la gente llega
            // por IPv4.
            Some((Some(_), _)) => &[IPV4],
            Some((None, _)) => &[IPV6],
            None if solo_en_este_mac() => &[(std::net::IpAddr::V4(Ipv4Addr::LOCALHOST), true)],
            None => &[IPV6, IPV4],
        };
        // Una interfaz de verdad no se puede escuchar solo desde este Mac.
        let solo_bucle = direccion.is_none_or(|(ipv4, _)| ipv4.is_some_and(|ip| ip.is_loopback()));
        let escucha = !solo_en_este_mac() || solo_bucle;
        // La DHT y el descubrimiento en la red local escuchan en todas las interfaces, así que el
        // cortafuegos preguntaría igual: en este modo se quedan apagados, salvo la DHT atada a `lo0`,
        // que se queda en 127.0.0.1. Quien quiera resolver un magnet sin rastreadores al
        // desarrollar los enciende con `UNDALOAD_CON_DHT=1`. Los rastreadores tampoco se usan: serían los de
        // Internet, que los de este Mac ya no se admiten.
        let aislada =
            solo_en_este_mac() && solo_bucle && std::env::var_os("UNDALOAD_CON_DHT").is_none();
        for &(ip, ipv4_only) in anfitriones {
            let opciones = SessionOptions {
                udp_on_loopback: aislada,
                udp_only_answers: red.sin_escuchar,
                disable_trackers: aislada && interfaz.is_none() && paso.is_none(),
                dht: (paso.is_none()
                    && !red.solo_rastreadores
                    && !red.sin_escuchar
                    && (!aislada || interfaz.is_some()))
                .then(|| DhtSessionConfig {
                    persistence: None,
                    bootstrap_addrs: arranque_dht.clone(),
                    ..DhtSessionConfig::default()
                }),
                disable_local_service_discovery: aislada
                    || red.sin_casa
                    || red.solo_rastreadores
                    || red.sin_escuchar
                    || paso.is_some(),
                connect: paso.clone().map(|paso| ConnectionOptions {
                    proxy_url: Some(paso),
                    ..ConnectionOptions::default()
                }),
                disable_pex: red.solo_rastreadores,
                encryption: if red.solo_rastreadores {
                    EncryptionMode::Require
                } else {
                    EncryptionMode::Prefer
                },
                magnets_ask_dht: true,
                // Los rastreadores los elige quien creó el torrent. Con una VPN, tanto el anuncio como
                // la pregunta por su nombre salen por ella (`bound_net` en la copia de librqbit).
                refused_tracker_ip: Some(es_de_casa),
                refused_peer_ip: Some(if red.pares_de_este_mac {
                    par_de_casa_y_no_de_este_mac
                } else {
                    par_de_casa
                }),
                web_seed_transport: Some(Arc::new(SemillasWeb::nuevas(red.interfaz.clone()))),
                own_files: propios.clone(),
                bind_device_name: interfaz.map(str::to_owned),
                blocklist_url: blocklist_url.clone(),
                // Cada intento, el suyo: al soltar uno que falla se cancela.
                cancellation_token: corte.as_ref().map(CancellationToken::child_token),
                fastresume: sesion_dir.is_some(),
                persistence: sesion_dir
                    .as_ref()
                    .map(|dir| SessionPersistenceConfig::Json {
                        folder: Some(dir.clone()),
                    }),
                // Las VPN suelen dar solo IPv4: pedir allí un socket IPv6 sería un error.
                ipv4_only: matches!(direccion, Some((_, None))),
                // Quien pide que a la gente se la conozca solo por los rastreadores no quiere que otro
                // la presente.
                introductions: !red.solo_rastreadores,
                listen: (escucha && paso.is_none() && !red.sin_escuchar).then(|| ListenerOptions {
                    // El uTP es para las presentaciones y para nada más: perdiendo paquetes va mucho peor
                    // que TCP.
                    mode: if red.solo_rastreadores {
                        ListenerMode::TcpOnly
                    } else {
                        ListenerMode::TcpAndUtp
                    },
                    listen_addr: SocketAddr::new(ip, puerto),
                    enable_upnp_port_forwarding: red.upnp,
                    ipv4_only,
                    ..ListenerOptions::default()
                }),
                runtime_worker_threads: Some(LECTURAS),
                peer_limit: red.conexiones_por_torrent,
                max_connected_peers: red.conexiones_totales,
                i2p: red.puente.map(|sam_port| librqbit::i2p::I2pOptions {
                    sam_port,
                    key_file: sesion_dir.as_ref().map(|dir| dir.join("i2p.key")),
                    ..librqbit::i2p::I2pOptions::default()
                }),
                ..SessionOptions::default()
            };
            #[cfg(test)]
            let opciones = crate::banco::con_su_ventana(opciones);
            match Session::new_with_opts(carpeta.to_path_buf(), opciones).await {
                // Sin DHT, un torrent sin rastreadores que contesten no encontraría a nadie por la VPN.
                Ok(session)
                    if adaptador.is_some()
                        && !red.solo_rastreadores
                        && !red.sin_escuchar
                        && session.get_dht().is_none() =>
                {
                    session.stop().await;
                    return Err(formatear_error_sesion(
                        red.interfaz.as_deref(),
                        "la DHT no ha podido arrancar",
                    ));
                }
                Ok(session) => return Ok((session, adaptador)),
                Err(err) => {
                    // Con toda la cadena de causas: el puerto ocupado no está en la primera.
                    let texto = format!("{err:#}");
                    let puerto_ocupado = es_error_puerto(&texto);
                    let motivo = motivo_de_sesion(&texto);
                    if es_error_interfaz(&texto) || red.interfaz.is_some() && !puerto_ocupado {
                        return Err(formatear_error_sesion(red.interfaz.as_deref(), motivo));
                    }
                    ultimo_error = motivo.to_owned();
                    if puerto_ocupado {
                        break;
                    }
                }
            }
        }
    }
    Err(format!("los torrents no han podido arrancar: {ultimo_error}").into())
}

/// Nodos conocidos de la DHT, con la dirección que tienen desde hace años por si el DoH no responde.
pub(super) const NODOS_DHT: [(&str, u16, [u8; 4]); 4] = [
    ("router.bittorrent.com", 6881, [67, 215, 246, 10]),
    ("dht.transmissionbt.com", 6881, [87, 98, 162, 88]),
    ("router.utorrent.com", 6881, [82, 221, 103, 244]),
    ("dht.libtorrent.org", 25401, [185, 157, 221, 247]),
];

/// Direcciones para arrancar la DHT sin preguntar nada al DNS del sistema.
pub(super) async fn nodos_de_arranque(interfaz: &str) -> Vec<String> {
    let mut consultas = tokio::task::JoinSet::new();
    for (nombre, puerto, conocida) in NODOS_DHT {
        let interfaz = interfaz.to_owned();
        consultas.spawn(async move {
            undaload_sources::net::resolver_por_doh_en_interfaz(
                nombre,
                puerto,
                &interfaz,
                Duration::from_secs(4),
            )
            .await
            .unwrap_or_else(|_| SocketAddr::from((conocida, puerto)))
            .to_string()
        });
    }
    consultas.join_all().await
}

/// Dirección IPv4 en la que se escucha.
pub(crate) fn anfitrion() -> &'static str {
    if solo_en_este_mac() {
        "127.0.0.1"
    } else {
        "0.0.0.0"
    }
}

pub(super) fn puerto_ipv4_ocupado(puerto: u16) -> bool {
    matches!(
        std::net::TcpListener::bind((anfitrion(), puerto)),
        Err(err) if err.kind() == std::io::ErrorKind::AddrInUse
    )
}

pub(super) fn es_error_interfaz(texto: &str) -> bool {
    let min = texto.to_ascii_lowercase();
    min.contains("bind device") || min.contains("no such device") || min.contains("interface")
}

pub(super) fn es_error_puerto(texto: &str) -> bool {
    let min = texto.to_ascii_lowercase();
    min.contains("address already in use")
        || min.contains("os error 48")
        || min.contains("os error 98")
}

/// Por qué no arrancó la sesión, en palabras de la app; el texto de la biblioteca va al diario.
pub(super) fn motivo_de_sesion(texto: &str) -> &'static str {
    undaload_sistema::diario::anotar("motor", texto);
    if es_error_puerto(texto) {
        "el puerto está ocupado por otro programa"
    } else if es_error_interfaz(texto) {
        "no se puede usar esa conexión"
    } else {
        "algo ha fallado dentro de Undaload. Vuelve a intentarlo"
    }
}

pub(super) fn formatear_error_sesion(
    interfaz: Option<&str>,
    motivo: &str,
) -> Box<dyn std::error::Error + Send + Sync> {
    match interfaz {
        Some(por) if proxy::lo_es(por) => {
            format!("los torrents no pueden salir por el proxy: {motivo}").into()
        }
        Some(nombre) => {
            format!("los torrents no pueden salir por la VPN elegida ({nombre}): {motivo}").into()
        }
        None => motivo.to_owned().into(),
    }
}
