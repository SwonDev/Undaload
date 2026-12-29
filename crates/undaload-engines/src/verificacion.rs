//! Verificación del contenido de una descarga terminada: recorre sus archivos sin seguir
//! enlaces simbólicos, agrupa `clamscan` con `--file-list`, persiste el progreso para reanudar
//! análisis interrumpidos y aísla los archivos con malware sin abortar el resto.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::Result;
use crate::escaneo_local::{CarpetaTemporal, EstadoClamscan, TEMPORAL_TANDA, sin_remedio};
use crate::explicacion::{Hallazgo, Suerte};
use crate::gate::{Decision, Gate, Mirada, Previo, Reporte, limpio_de_antes_vale};
use crate::instantanea::{Instantanea, Juntas, marca};
use crate::store::{
    EstadoAnalisis, NuevoApartado, REGLAS, Store, TTL_CACHE_VEREDICTOS, Veredicto, VeredictoMalware,
};

/// Archivos que se copian y se miran juntos la primera vez. Casi todas las descargas caben aquí, y de una grande se ve
/// pronto algo.
pub const DE_UNA_VEZ: usize = 500;
/// Y las siguientes. Cada una carga las firmas otra vez, que es lo que tarda.
const TANDA: usize = 2_000;
/// Lo que pueden sumar los de cada una, después de la primera: con archivos grandes, que no se quede callado.
const TANDA_BYTES: u64 = 8 * 1024 * 1024 * 1024;
/// Cuántos comprimidos se abren juntos, y cuántos si la descarga trae muchos.
const JUNTOS: usize = 20;
const JUNTOS_DE_MUCHOS: usize = 100;
/// Cada cuántos se apunta por dónde va.
const ENTRE_APUNTES: usize = 100;
/// Una descarga con más archivos que esto se analiza hasta aquí y se dice: es una bomba, o como si lo fuera.
pub const MAX_ARCHIVOS: usize = 100_000;

/// Lo que se contesta si se pidió dejarlo.
const DEJADO: &str = "se ha dejado de analizar";

/// Por dónde va el análisis de una descarga que trae muchos archivos. Se dice al acabar cada tanda, y entre una y otra se
/// puede hacer sitio a los demás.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Avance {
    /// Los que ya se han mirado, y todos los que trae.
    pub mirados: usize,
    pub esperados: usize,
    /// De los de esta vez, los que han salido limpios: su nombre desde la carpeta de la descarga.
    pub limpios: Vec<String>,
    /// Ya se ha encontrado malware: los demás tampoco se abren hasta que se acabe y se explique.
    pub malware: bool,
    /// Quedan tandas por mirar.
    pub quedan: bool,
}

/// Resultado de verificar una descarga.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Resumen {
    /// Archivos analizados (incluye los ya verificados al reanudar y aciertos de caché).
    pub analizados: usize,
    /// Archivos de los que no se puede asegurar que estén limpios.
    pub dudosos: Vec<String>,
    /// Archivos demasiado grandes para el antivirus, si es lo único por lo que el análisis no está
    /// completo: repetirlo no cambia nada.
    pub grandes: Vec<String>,
    /// Archivos con malware, ya movidos a la cuarentena.
    pub aislados: Vec<String>,
    /// Archivos con malware que no se pudieron mover a la cuarentena, con el motivo.
    pub sin_aislar: Vec<String>,
    /// Archivos que no se pudieron analizar, con el motivo.
    pub sin_analizar: Vec<String>,
    /// Motores y fuentes que miraron (sin duplicados, ordenados).
    pub motores: Vec<String>,
    /// `true` si el análisis quedó incompleto o algún motor, archivo o aislamiento falló.
    pub parcial: bool,
    /// Motivo breve cuando el análisis no pudo usar ClamAV (p. ej. macOS anterior a 14.8).
    pub motivo_parcial: Option<String>,
    /// Los que se apartaron y la persona decidió recuperar: siguen sin ser de fiar.
    pub recuperados: Vec<String>,
    /// Cuándo se miró y de cuándo eran las firmas de virus, en segundos Unix.
    pub mirado: Option<u64>,
    pub firmas: Option<u64>,
    /// De cada archivo que no se da por bueno, qué se vio y qué se hizo.
    pub hallazgos: Vec<Hallazgo>,
}

impl Resumen {
    /// ¿Hace tanto que se miró que conviene repetirlo? Las firmas de ahora conocen lo que las de entonces
    /// no. Es lo que dura también lo que se recuerda de cada archivo.
    #[must_use]
    pub fn caducado(&self) -> bool {
        self.mirado
            .is_none_or(|m| ahora().saturating_sub(m) > TTL_CACHE_VEREDICTOS.unsigned_abs())
    }

    /// ¿Se miró con una lista de virus de más de un día, y la que hay ahora llegó después? `llegada` es la de
    /// [`crate::firmas::Firmas::llegada`].
    #[must_use]
    pub fn con_lista_vieja(&self, llegada: Option<u64>) -> bool {
        let (Some(mirado), Some(firmas), Some(llegada)) = (self.mirado, self.firmas, llegada)
        else {
            return false;
        };
        mirado.saturating_sub(firmas) >= crate::firmas::EDAD_MAX_FIRMAS && firmas < llegada
    }
}

/// Verifica todos los archivos de `raiz` (archivo o carpeta) para la descarga `infohash`.
///
/// # Errors
/// Si es algo que la persona comparte suyo, no hay ningún archivo, se quita la descarga mientras tanto o
/// no se puede leer o guardar.
pub async fn verificar_contenido(gate: &Gate, infohash: &str, raiz: &Path) -> Result<Resumen> {
    verificar_contenido_contando(gate, infohash, raiz, async |_| true).await
}

/// Lo mismo, diciendo por dónde va si son muchos. Si `contar` contesta que no, se deja ahí: lo mirado queda apuntado.
///
/// # Errors
/// Como [`verificar_contenido`].
pub async fn verificar_contenido_contando(
    gate: &Gate,
    infohash: &str,
    raiz: &Path,
    contar: impl AsyncFnMut(Avance) -> bool,
) -> Result<Resumen> {
    let mut archivos = Vec::new();
    recorrer(raiz, &mut archivos)?;
    verificar_en(gate, infohash, raiz, archivos, None, contar).await
}

/// Verifica `archivos`, que son los de la descarga `infohash` en `ruta` (archivo o carpeta), comprobando tras
/// canonicalizar que nada queda fuera de la carpeta permitida `raiz`. En `ruta` puede haber cosas que no son de
/// la descarga: ni se miran ni se tocan.
///
/// # Errors
/// Como [`verificar_contenido`], y si `ruta` está fuera de `raiz`.
pub async fn verificar_archivos_en(
    gate: &Gate,
    infohash: &str,
    ruta: &Path,
    archivos: &[PathBuf],
    raiz: &Path,
) -> Result<Resumen> {
    verificar_archivos_contando(gate, infohash, ruta, archivos, raiz, async |_| true).await
}

/// Lo mismo, diciendo por dónde va si son muchos. Si `contar` contesta que no, se deja ahí: lo mirado queda apuntado.
///
/// # Errors
/// Como [`verificar_archivos_en`].
pub async fn verificar_archivos_contando(
    gate: &Gate,
    infohash: &str,
    ruta: &Path,
    archivos: &[PathBuf],
    raiz: &Path,
    contar: impl AsyncFnMut(Avance) -> bool,
) -> Result<Resumen> {
    let (real, _) = dentro_de(ruta, raiz)?;
    let mut suyos = Vec::new();
    for archivo in archivos {
        let relativa = archivo
            .strip_prefix(ruta)
            .map_err(|_| "sus archivos ya no están en su carpeta")?;
        let suyo = if relativa.as_os_str().is_empty() {
            real.clone()
        } else {
            real.join(relativa)
        };
        // Lo que se eligió no bajar no está.
        if suyo.symlink_metadata().is_ok_and(|m| m.is_file()) {
            recorrer(&suyo, &mut suyos)?;
        }
    }
    // Por una carpeta que sea un enlace no se sale a otra.
    let limite = if real.is_dir() {
        real.as_path()
    } else {
        real.parent().unwrap_or(&real)
    };
    verificar_en(gate, infohash, &real, suyos, Some(limite), contar).await
}

/// `ruta` y `raiz` de verdad, si la primera está dentro de la segunda.
fn dentro_de(ruta: &Path, raiz: &Path) -> Result<(PathBuf, PathBuf)> {
    let raiz = std::fs::canonicalize(raiz)?;
    let ruta = std::fs::canonicalize(ruta)?;
    if !ruta.starts_with(&raiz) {
        return Err(format!(
            "ruta fuera de la carpeta permitida ({}): {}",
            raiz.display(),
            ruta.display()
        )
        .into());
    }
    Ok((ruta, raiz))
}

async fn verificar_en(
    gate: &Gate,
    infohash: &str,
    origen: &Path,
    mut archivos: Vec<PathBuf>,
    permitida: Option<&Path>,
    mut contar: impl AsyncFnMut(Avance) -> bool,
) -> Result<Resumen> {
    let vez = gate.store().vez(infohash);
    // Mirar un archivo le quita el permiso de ejecución y puede apartarlo.
    if gate.store().es_compartido_propio(infohash)? {
        return Err("es algo tuyo que compartes: no se analiza ni se toca".into());
    }
    let analisis_previo = gate.store().analisis(infohash)?;
    let DeAntes {
        apartados: ya_apartados,
        sin_apartar,
    } = de_antes(gate, infohash, origen, analisis_previo.as_ref())?;
    if archivos.is_empty() && ya_apartados.is_empty() {
        return Err("no se ha encontrado ninguno de sus archivos".into());
    }

    let sobran = archivos.len() > MAX_ARCHIVOS;
    archivos.truncate(MAX_ARCHIVOS);
    let esperados = archivos.len() + usize::from(sobran);
    let mut resumen = Resumen::default();
    let mut motores: BTreeSet<String> = BTreeSet::new();
    // Hasta volver a mirarlo, lo que tenía malware y sigue en su sitio lo sigue teniendo.
    let mut errores = sin_apartar;
    let habia_sin_aislar = !errores.is_empty();
    let mut solo_por_tamano = true;
    if sobran {
        let mensaje = format!("trae más de {MAX_ARCHIVOS} archivos, y los demás no se miran");
        resumen.sin_analizar.push(mensaje.clone());
        errores.push(mensaje);
        resumen.parcial = true;
    }

    // De cuándo es la lista con la que se empieza: mirar pide renovarla, y la nueva puede llegar antes de acabar.
    let de_cuando = gate
        .escaneo()
        .firmas()
        .and_then(crate::firmas::Firmas::fecha);
    let firmas_al_dia = gate
        .escaneo()
        .firmas()
        .is_some_and(crate::firmas::Firmas::tiene_base);
    let reanudar = analisis_previo.as_ref().is_some_and(|a| !a.terminado);
    let previos: HashMap<String, Veredicto> = if reanudar {
        gate.store()
            .veredictos(infohash)?
            .into_iter()
            .map(|v| (v.archivo.clone(), v))
            .collect()
    } else {
        HashMap::new()
    };
    let marcas = if reanudar {
        gate.store().marcas(infohash)?
    } else {
        HashMap::new()
    };

    let mut pendientes: Vec<(PathBuf, String)> = Vec::new();
    let mut mirados = 0usize;
    // Se cuentan los que se pueden abrir ya, sin esperar a los demás.
    let mut limpios: Vec<String> = Vec::new();
    // Cómo era cada uno cuando se miró, no cuando se acabe con todos.
    let mut eran = serde_json::Map::new();

    for archivo in archivos {
        let nombre = nombre_relativo(origen, &archivo);

        if let Some(raiz_real) = permitida {
            match std::fs::canonicalize(&archivo) {
                Ok(real) if real.starts_with(raiz_real) => {}
                Ok(_) => {
                    let msg = format!("{nombre}: ruta fuera de la carpeta permitida");
                    resumen.sin_analizar.push(msg.clone());
                    errores.push(msg);
                    resumen.parcial = true;
                    continue;
                }
                Err(error) => {
                    let msg = format!("{nombre}: {}", crate::fallos::causa(&error));
                    resumen.sin_analizar.push(msg.clone());
                    errores.push(msg);
                    resumen.parcial = true;
                    continue;
                }
            }
        }

        // Al reanudar un análisis cortado o parcial, los archivos ya verificados como limpios
        // (y con clamscan si ahora hay firmas al día) no se repiten; los parciales se reanalizan.
        // Si no consta que sea el mismo que se miró, se mira.
        let limpio_completo = prev_limpio_completo(previos.get(&nombre), firmas_al_dia)
            && marcas
                .get(&nombre)
                .is_some_and(|m| Some(m) == marca(&archivo).as_ref())
            && vale_de_antes(origen, &nombre);
        if reanudar && limpio_completo {
            let prev = &previos[&nombre];
            eran.insert(nombre.clone(), Value::from(marcas[&nombre].as_str()));
            resumen.analizados += 1;
            mirados += 1;
            limpios.extend(archivo.to_str().is_some().then(|| nombre.clone()));
            for motor in prev.escaner.split(',').filter(|m| !m.is_empty()) {
                motores.insert(motor.to_string());
            }
            continue;
        }

        pendientes.push((archivo, nombre));
    }

    // Guarda el estado inicial antes de iniciar el barrido (si se cierra la app, queda pendiente).
    gate.store().apuntar_analisis(
        vez,
        &EstadoAnalisis {
            infohash: infohash.to_string(),
            terminado: false,
            esperados,
            mirados,
            errores: errores.clone(),
        },
    )?;

    // Garantiza com.apple.quarantine y sin permiso de ejecución antes de cualquier análisis.
    let mut asegurados: Vec<(PathBuf, String)> = Vec::with_capacity(pendientes.len());
    for (archivo, nombre) in pendientes {
        if let Err(error) = gate.cuarentena().asegurar_si_falta(&archivo) {
            let msg = format!(
                "{nombre}: no se pudo asegurar cuarentena: {}",
                crate::fallos::causa(&error)
            );
            resumen.sin_analizar.push(msg.clone());
            errores.push(msg);
            resumen.parcial = true;
            continue;
        }
        asegurados.push((archivo, nombre));
    }
    let tandas = en_tandas(asegurados);
    let son_muchos = esperados > DE_UNA_VEZ;
    let cuantas = tandas.len();
    if son_muchos {
        let avance = Avance {
            mirados,
            esperados,
            limpios: std::mem::take(&mut limpios),
            malware: habia_sin_aislar || !ya_apartados.is_empty(),
            quedan: cuantas > 0,
        };
        if !contar(avance).await {
            return Err(DEJADO.into());
        }
    }

    for (vuelta, pendientes) in tandas.into_iter().enumerate() {
        if vuelta > 0 {
            // Lo que se ve pronto ya está: el resto, con lo que sobre del Mac.
            gate.escaneo().sin_prisa();
        }
        // Desde aquí se mira la foto de cada uno: el lote, las reglas y la huella ven los mismos bytes aunque en su
        // sitio pongan otra cosa.
        let de_paso = CarpetaTemporal::crear(TEMPORAL_TANDA)?;
        let mut de_paso_de: HashMap<PathBuf, PathBuf> = HashMap::new();
        let fotos: Vec<Result<Instantanea>> = pendientes
            .iter()
            .map(|(archivo, _)| {
                let suya = archivo.parent().unwrap_or(Path::new(""));
                let cuantas = de_paso_de.len();
                let donde = de_paso_de
                    .entry(suya.to_owned())
                    .or_insert_with(|| de_paso.ruta().join(cuantas.to_string()));
                std::fs::create_dir_all(&donde)?;
                Instantanea::tomar_en(archivo, donde)
            })
            .collect();

        let ajenos = de_otras(&pendientes);
        let grupos = Grupos::de(&pendientes, &fotos, &ajenos);

        // Agrupa clamscan en lote (--file-list) para los archivos regulares pendientes no cacheados.
        let mut clamscan_lote: HashMap<usize, EstadoClamscan> = HashMap::new();
        let mut lote_indices: Vec<usize> = Vec::new();
        let mut lote_rutas: Vec<PathBuf> = Vec::new();
        let mut paquetes = std::collections::VecDeque::new();
        for (idx, (foto, (_, nombre))) in fotos.iter().zip(&pendientes).enumerate() {
            let Ok(foto) = foto else { continue };
            // De los trozos de uno partido habla el primero, por todos.
            if grupos.sigue_a_otro(idx) {
                continue;
            }
            let juntas = grupos.juntas(idx);
            let que = Mirada {
                foto,
                nombre: &nombre_entero(origen, nombre),
                juntas,
            };
            // Lo que ya se sabe no hace falta pasarlo a clamscan.
            if gate.sabido(&que)?.is_some() {
                continue;
            }
            let ruta = juntas.map_or_else(|| foto.ruta(), Juntas::ruta);
            if gate.escaneo().por_dentro(ruta) {
                paquetes.push_back((idx, ruta.to_owned()));
                continue;
            }
            lote_indices.push(idx);
            lote_rutas.push(foto.ruta().to_owned());
        }
        if !lote_rutas.is_empty()
            && let Some(resultado_lote) = gate.escaneo().escanear_clamscan_lote(&lote_rutas)
        {
            match resultado_lote {
                Ok(estados) => {
                    for (idx, estado) in lote_indices.into_iter().zip(estados) {
                        clamscan_lote.insert(idx, estado);
                    }
                }
                Err(error)
                    if error
                        .downcast_ref::<std::io::Error>()
                        .is_some_and(|io| io.kind() == std::io::ErrorKind::NotFound) =>
                {
                    for idx in lote_indices {
                        clamscan_lote.insert(
                            idx,
                            EstadoClamscan::NoAnalizado(
                                crate::escaneo_local::NOTA_SIN_INSTALAR.to_string(),
                            ),
                        );
                    }
                }
                Err(error) => {
                    undaload_sistema::diario::anotar("antivirus", &error);
                    let motivo = crate::escaneo_local::NOTA_SIN_ANTIVIRUS.to_owned();
                    for idx in lote_indices {
                        clamscan_lote.insert(idx, EstadoClamscan::NoAnalizado(motivo.clone()));
                    }
                }
            }
        }

        let mut por_dentro: HashMap<usize, _> = HashMap::new();

        let mut de_grupos: HashMap<usize, Reporte> = HashMap::new();
        let cuantos = pendientes.len();
        for (idx, ((archivo, nombre), foto)) in pendientes.into_iter().zip(&fotos).enumerate() {
            // Por tandas: juntos cargan las firmas una vez, y si se cierra la app solo se repite la última.
            if paquetes.front().is_some_and(|(i, _)| *i == idx) {
                let juntos = if son_muchos { JUNTOS_DE_MUCHOS } else { JUNTOS };
                let tanda: Vec<_> = paquetes.drain(..paquetes.len().min(juntos)).collect();
                let rutas: Vec<&Path> = tanda.iter().map(|(_, r)| r.as_path()).collect();
                let vistos = gate.escaneo().escanear_varios_por_dentro(&rutas);
                por_dentro.extend(tanda.iter().map(|(i, _)| *i).zip(vistos));
            }
            let previo = match por_dentro.remove(&idx) {
                Some(Ok(reporte)) => Some(Previo::PorDentro(reporte)),
                // Se intenta otra vez él solo, y si falla se dice de él.
                Some(Err(_)) => None,
                None => clamscan_lote.remove(&idx).map(Previo::Clamscan),
            };
            let foto = match foto {
                Ok(foto) => foto,
                Err(error) => {
                    sin_mirar(
                        &mut resumen,
                        &mut errores,
                        nombre,
                        &crate::fallos::causa(error),
                    );
                    continue;
                }
            };
            eran.insert(nombre.clone(), Value::from(foto.marca()));
            let entero = nombre_entero(origen, &nombre);
            let mirada = Mirada {
                foto,
                nombre: &entero,
                juntas: grupos.juntas(idx),
            };
            let mirado = match grupos.cabeza(idx).and_then(|c| de_grupos.get(&c)) {
                Some(suyo) => Ok(suyo.clone()),
                None => gate.mirar(&mirada, None, previo).await,
            };
            // De los trozos se sigue leyendo hasta acabar con todos.
            if grupos.cabeza(idx).is_none() {
                foto.soltar();
            }
            // Cada trozo consta con su huella, y lo que se sabe es de todos.
            let mirado = mirado.map(|suyo| match grupos.cabeza(idx) {
                Some(cabeza) => {
                    let de_todos = de_grupos.entry(cabeza).or_insert(suyo);
                    Reporte {
                        archivo: archivo.clone(),
                        sha256: foto.sha256().to_owned(),
                        ..de_todos.clone()
                    }
                }
                None => suyo,
            });
            match mirado {
                Ok(mut reporte) => {
                    let recuperado = reporte.decision == Decision::Cuarentena
                        && gate.store().se_recupero(&reporte.sha256)?;
                    if recuperado {
                        reporte.veredicto = VeredictoMalware::Desconocido;
                    }
                    // Si ha cambiado mientras se miraba, la próxima vez se mira otra vez.
                    let igual = marca(&archivo).filter(|m| m == foto.marca());
                    gate.store().apuntar_veredicto(
                        vez,
                        &reporte.apunte(infohash, nombre.clone()),
                        igual.as_deref(),
                    )?;
                    let suyo = EstadoAnalisis::sin_aislar(&nombre);
                    if habia_sin_aislar {
                        errores.retain(|e| !e.starts_with(&suyo));
                    }
                    resumen.analizados += 1;
                    mirados += 1;
                    let sin_clamscan = !reporte.fuentes.iter().any(|f| f == "clamscan");
                    let sin_lista = reporte.sin_lista();
                    motores.extend(reporte.fuentes);
                    if reporte.parcial {
                        resumen.parcial = true;
                        if reporte.notas.iter().any(|n| sin_remedio(n)) {
                            resumen.grandes.push(nombre.clone());
                        } else {
                            solo_por_tamano = false;
                            if resumen.motivo_parcial.is_none()
                                && sin_clamscan
                                && let Some(motivo) = reporte.por_que.first()
                            {
                                resumen.motivo_parcial = Some(motivo.clone());
                            }
                        }
                    } else if reporte.decision == Decision::PedirMasScan {
                        solo_por_tamano = false;
                    }
                    // Si su nombre no se puede escribir, podría confundirse con el de otro.
                    if reporte.decision == Decision::Instalar
                        && reporte.veredicto == VeredictoMalware::Limpio
                        && !reporte.parcial
                        && igual.is_some()
                        && archivo.to_str().is_some()
                    {
                        limpios.push(nombre.clone());
                    }
                    let mut suerte = match reporte.decision {
                        Decision::Instalar if sin_lista && !reporte.parcial => {
                            Some(Suerte::SinLista)
                        }
                        Decision::Instalar => None,
                        Decision::PedirMasScan => Some(Suerte::Dudoso),
                        Decision::Cuarentena if recuperado => Some(Suerte::Recuperado),
                        Decision::Cuarentena => Some(Suerte::Apartado),
                    };
                    let suyo_es = nombre.clone();
                    match reporte.decision {
                        _ if recuperado => {
                            solo_por_tamano = false;
                            resumen.recuperados.push(nombre);
                        }
                        Decision::Instalar => {}
                        Decision::PedirMasScan => resumen.dudosos.push(nombre),
                        Decision::Cuarentena => match gate.cuarentena().aislar(&archivo) {
                            Ok(sitio) => {
                                // Ya está apartado: sin ficha se ve igual, pero no se sabe de dónde salió.
                                if let Err(e) = gate.store().apuntar_apartado(&NuevoApartado {
                                    infohash,
                                    archivo: &nombre,
                                    origen: &archivo,
                                    sitio: &sitio,
                                    motivo: &reporte.por_que.join(". "),
                                    sha256: &reporte.sha256,
                                    fecha: i64::try_from(ahora()).unwrap_or(i64::MAX),
                                }) {
                                    undaload_sistema::diario::anotar("cuarentena", e);
                                }
                                resumen.aislados.push(nombre);
                            }
                            Err(error) => {
                                suerte = Some(Suerte::SinApartar);
                                let msg = format!("{nombre}: {}", crate::fallos::causa(&error));
                                resumen.sin_aislar.push(msg.clone());
                                errores.push(format!("{}{}", suyo, crate::fallos::causa(&error)));
                                resumen.parcial = true;
                            }
                        },
                    }
                    resumen.hallazgos.extend(suerte.map(|suerte| Hallazgo {
                        archivo: suyo_es,
                        suerte,
                        por_que: reporte.por_que,
                    }));
                }
                Err(error) => sin_mirar(
                    &mut resumen,
                    &mut errores,
                    nombre,
                    &crate::fallos::causa(&error),
                ),
            }
            // Con pocos, cada uno: con miles, apuntarlo costaría más que mirarlos.
            if !son_muchos || idx % ENTRE_APUNTES == 0 || idx + 1 == cuantos {
                gate.store().apuntar_analisis(
                    vez,
                    &EstadoAnalisis {
                        infohash: infohash.to_string(),
                        terminado: false,
                        esperados,
                        mirados,
                        errores: errores.clone(),
                    },
                )?;
            }
        }
        if son_muchos {
            let avance = Avance {
                mirados,
                esperados,
                limpios: std::mem::take(&mut limpios),
                malware: habia_sin_aislar
                    || !ya_apartados.is_empty()
                    || !resumen.aislados.is_empty()
                    || !resumen.sin_aislar.is_empty(),
                quedan: vuelta + 1 < cuantas,
            };
            if !contar(avance).await {
                return Err(DEJADO.into());
            }
        }
    }

    for sigue in errores
        .iter()
        .filter_map(|e| e.strip_prefix(EstadoAnalisis::SIN_AISLAR))
    {
        if !resumen.sin_aislar.iter().any(|s| s == sigue) {
            resumen.sin_aislar.push(sigue.to_owned());
            resumen.parcial = true;
        }
    }
    for previo in ya_apartados {
        if resumen.aislados.contains(&previo.archivo) {
            continue;
        }
        // El motor puede haber puesto uno vacío en su sitio: no dice nada del que se apartó.
        gate.store().apuntar_veredicto(vez, &previo, None)?;
        resumen.dudosos.retain(|n| *n != previo.archivo);
        resumen.aislados.push(previo.archivo);
    }

    if !solo_por_tamano || !resumen.sin_analizar.is_empty() {
        resumen.grandes.clear();
    }
    if mirados == esperados {
        gate.store().repasada(infohash)?;
    }
    resumen.motores = motores.into_iter().collect();
    resumen.mirado = Some(ahora());
    resumen.firmas = de_cuando.filter(|_| resumen.motores.iter().any(|m| m == "clamscan"));
    let siempre_igual = !resumen.grandes.is_empty()
        && !sobran
        && resumen.aislados.is_empty()
        && resumen.sin_aislar.is_empty();
    let terminado = !sobran
        && !resumen.parcial
        && mirados == esperados
        && resumen.sin_analizar.is_empty()
        && resumen.sin_aislar.is_empty();
    gate.store().apuntar_analisis(
        vez,
        &EstadoAnalisis {
            infohash: infohash.to_string(),
            terminado,
            esperados,
            mirados,
            errores,
        },
    )?;
    // Lo que se dirá al volver a abrir la app sin leerlo todo otra vez. Con malware se dice siempre por lo
    // que se apartó.
    let vale = (terminado || siempre_igual) && resumen.aislados.is_empty();
    gate.store().guardar_resultado(
        vez,
        infohash,
        vale.then(|| en_json(&resumen, eran)).as_deref(),
    )?;
    Ok(resumen)
}

/// Reparte lo que hay que mirar en tandas. Los trozos de un mismo comprimido van en la misma: de uno solo no se sabe nada.
fn en_tandas(pendientes: Vec<(PathBuf, String)>) -> Vec<Vec<(PathBuf, String)>> {
    if pendientes.len() <= DE_UNA_VEZ {
        return if pendientes.is_empty() {
            Vec::new()
        } else {
            vec![pendientes]
        };
    }
    // De cada trozo, con quiénes va.
    let rutas: Vec<&Path> = pendientes.iter().map(|(r, _)| r.as_path()).collect();
    let puestos: HashMap<&Path, usize> = rutas.iter().zip(0..).map(|(r, i)| (*r, i)).collect();
    let mut con_quien: HashMap<usize, Vec<usize>> = HashMap::new();
    for c in crate::trozos::juntar(&rutas) {
        let suyos: Vec<usize> = c
            .trozos
            .iter()
            .filter_map(|t| puestos.get(t.as_path()).copied())
            .collect();
        if let Some(primero) = suyos.iter().min() {
            con_quien.insert(*primero, suyos);
        }
    }
    let llevados: std::collections::HashSet<usize> = con_quien
        .iter()
        .flat_map(|(p, suyos)| suyos.iter().filter(move |s| *s != p))
        .copied()
        .collect();
    let mut sueltos: Vec<Option<(PathBuf, String)>> = pendientes.into_iter().map(Some).collect();
    let mut tandas: Vec<Vec<(PathBuf, String)>> = vec![Vec::new()];
    let mut suman = 0;
    for i in 0..sueltos.len() {
        if llevados.contains(&i) {
            continue;
        }
        let van = con_quien.remove(&i).unwrap_or_else(|| vec![i]);
        let caben = if tandas.len() == 1 { DE_UNA_VEZ } else { TANDA };
        let llena = tandas
            .last()
            .is_some_and(|t| !t.is_empty() && (t.len() + van.len() > caben || suman > TANDA_BYTES));
        if llena {
            tandas.push(Vec::new());
            suman = 0;
        }
        let Some(tanda) = tandas.last_mut() else {
            break;
        };
        for v in van {
            if let Some(suyo) = sueltos[v].take() {
                suman += suyo.0.symlink_metadata().map_or(0, |m| m.len());
                tanda.push(suyo);
            }
        }
    }
    tandas
}

/// Los de una descarga ya analizada que salieron limpios y siguen igual, por su nombre desde su carpeta.
#[must_use]
pub fn limpios_guardados(store: &Store, infohash: &str, origen: &Path) -> Vec<String> {
    let (Ok(veredictos), Ok(marcas)) = (store.veredictos(infohash), store.marcas(infohash)) else {
        return Vec::new();
    };
    veredictos
        .into_iter()
        .filter(|v| prev_limpio_completo(Some(v), true))
        // Lo que no se pudo escribir bien no se sabe cuál es.
        .filter(|v| !v.archivo.contains(char::REPLACEMENT_CHARACTER))
        .filter(|v| {
            let era = marcas.get(&v.archivo);
            era.is_some() && marca(&ruta_de(origen, &v.archivo)).as_ref() == era
        })
        .map(|v| v.archivo)
        .collect()
}

/// Los demás trozos de lo que se va a mirar que han llegado en otra descarga: cada parte suele bajar por su
/// lado. No se apunta nada de ellos, pero sin ellos no hay qué abrir.
pub(crate) fn de_otras(pendientes: &[(PathBuf, String)]) -> Vec<Instantanea> {
    let mut faltan = BTreeSet::new();
    let posibles: BTreeSet<&Path> = pendientes
        .iter()
        .map(|(r, _)| r.as_path())
        .filter(|r| crate::trozos::puede_ser_trozo(r))
        .collect();
    // Cada carpeta se lee una vez: con miles de comprimidos, leerla por cada uno tardaría horas.
    let carpetas: BTreeSet<&Path> = posibles.iter().filter_map(|r| r.parent()).collect();
    for carpeta in carpetas {
        for c in crate::trozos::los_de(carpeta) {
            if c.trozos.iter().any(|t| posibles.contains(t.as_path())) {
                faltan.extend(c.trozos);
            }
        }
    }
    for (ruta, _) in pendientes {
        faltan.remove(ruta);
    }
    faltan
        .iter()
        .filter_map(|r| Instantanea::tomar(r).ok())
        .collect()
}

/// Los comprimidos partidos que hay entre lo que se va a mirar.
pub(crate) struct Grupos<'a> {
    /// De cada trozo, el primero de los suyos que se mira.
    cabezas: HashMap<usize, usize>,
    /// Lo que se abre de cada uno, por su cabeza.
    juntas: HashMap<usize, Juntas<'a>>,
}

impl<'a> Grupos<'a> {
    pub(crate) fn de(
        pendientes: &[(PathBuf, String)],
        fotos: &'a [Result<Instantanea>],
        ajenos: &'a [Instantanea],
    ) -> Self {
        let mut suyos = Self {
            cabezas: HashMap::new(),
            juntas: HashMap::new(),
        };
        let rutas: Vec<&Path> = pendientes.iter().map(|(r, _)| r.as_path()).collect();
        let todas: Vec<&Path> = rutas
            .iter()
            .copied()
            .chain(ajenos.iter().map(Instantanea::original))
            .collect();
        for c in crate::trozos::juntar(&todas) {
            let puesto = |t: &PathBuf| todas.iter().position(|r| *r == t.as_path());
            let hay: Vec<&Instantanea> = c
                .trozos
                .iter()
                .filter_map(puesto)
                .filter_map(|i| match fotos.get(i) {
                    Some(suya) => suya.as_ref().ok(),
                    None => ajenos.get(i - fotos.len()),
                })
                .collect();
            let cuales: Vec<usize> = c
                .trozos
                .iter()
                .filter_map(puesto)
                .filter(|i| *i < rutas.len())
                .collect();
            let Some(cabeza) = cuales.iter().min().copied() else {
                continue;
            };
            // Si alguno no se puede leer, cada uno dice lo suyo.
            if hay.len() != c.trozos.len() {
                continue;
            }
            let Ok(juntas) = Juntas::nueva(hay, c.primero()) else {
                continue;
            };
            suyos.juntas.insert(cabeza, juntas);
            suyos
                .cabezas
                .extend(cuales.into_iter().map(|i| (i, cabeza)));
        }
        suyos
    }

    fn cabeza(&self, cual: usize) -> Option<usize> {
        self.cabezas.get(&cual).copied()
    }

    pub(crate) fn sigue_a_otro(&self, cual: usize) -> bool {
        self.cabeza(cual).is_some_and(|c| c != cual)
    }

    pub(crate) fn juntas(&self, cual: usize) -> Option<&Juntas<'a>> {
        self.juntas.get(&cual)
    }
}

/// Apunta un archivo que no se ha podido leer.
fn sin_mirar(resumen: &mut Resumen, errores: &mut Vec<String>, nombre: String, causa: &str) {
    let msg = format!("{nombre}: {causa}");
    resumen.hallazgos.push(Hallazgo {
        archivo: nombre,
        suerte: Suerte::SinMirar,
        por_que: vec![format!("No se ha podido leer: {causa}")],
    });
    resumen.sin_analizar.push(msg.clone());
    errores.push(msg);
    resumen.parcial = true;
}

/// En segundos Unix.
fn ahora() -> u64 {
    let desde = SystemTime::now().duration_since(UNIX_EPOCH);
    desde.map_or(0, |d| d.as_secs())
}

/// Lo que otros análisis encontraron en una descarga.
struct DeAntes {
    /// Lo que se apartó.
    apartados: Vec<Veredicto>,
    /// Los errores de lo que no se pudo apartar y sigue en su sitio.
    sin_apartar: Vec<String>,
}

/// De paso olvida lo que tenía malware, no se pudo apartar y ya no está.
fn de_antes(
    gate: &Gate,
    infohash: &str,
    origen: &Path,
    analisis: Option<&EstadoAnalisis>,
) -> Result<DeAntes> {
    let mut apartados = Vec::new();
    let mut sin_apartar = Vec::new();
    for v in gate.store().veredictos(infohash)? {
        if v.resultado != VeredictoMalware::Malware {
            continue;
        }
        match analisis.and_then(|a| a.no_se_aislo(&v.archivo)) {
            None => apartados.push(v),
            Some(error) if tamano_en(origen, &v.archivo).is_some() => {
                sin_apartar.push(error.to_owned());
            }
            Some(_) => gate.store().olvidar_veredicto(infohash, &v.archivo)?,
        }
    }
    Ok(DeAntes {
        apartados,
        sin_apartar,
    })
}

/// Lo que se sabe de una descarga en la que el análisis encontró malware: qué se apartó y qué sigue en su
/// sitio. Nada si no lo encontró.
#[must_use]
pub fn malware_guardado(store: &Store, infohash: &str) -> Option<Resumen> {
    let veredictos = store.veredictos(infohash).ok()?;
    let analisis = store.analisis(infohash).ok()?;
    let mut resumen = Resumen {
        analizados: veredictos.len(),
        ..Resumen::default()
    };
    for v in &veredictos {
        if v.resultado != VeredictoMalware::Malware {
            continue;
        }
        let error = analisis.as_ref().and_then(|a| a.no_se_aislo(&v.archivo));
        if let Some(error) = error {
            resumen.parcial = true;
            let que = error.strip_prefix(EstadoAnalisis::SIN_AISLAR);
            resumen.sin_aislar.push(que.unwrap_or(error).to_owned());
        } else {
            resumen.aislados.push(v.archivo.clone());
        }
    }
    resumen.aislados.sort();
    resumen.sin_aislar.sort();
    (resumen.aislados.len() + resumen.sin_aislar.len() > 0).then_some(resumen)
}

/// El resultado de otra sesión, si sus archivos son los mismos que se miraron y siguen igual: repetirlo
/// lleva minutos y no cambia nada. Es el mismo que se dijo entonces, también lo que no se pudo dar por
/// bueno. Con `archivos`, solo cuentan esos: en `origen` puede haber cosas de otros.
#[must_use]
pub fn resultado_guardado(
    store: &Store,
    infohash: &str,
    origen: &Path,
    archivos: Option<&[PathBuf]>,
) -> Option<Resumen> {
    let guardado: Value = serde_json::from_str(&store.resultado(infohash).ok()??).ok()?;
    let lista = |clave: &str| -> Option<Vec<String>> {
        guardado[clave]
            .as_array()?
            .iter()
            .map(|n| Some(n.as_str()?.to_owned()))
            .collect()
    };
    let marcas = guardado["marcas"].as_object()?;
    let ahora = los_que_hay(origen, archivos)?;
    // Uno que haya llegado después no lo ha mirado nadie.
    let iguales = !ahora.is_empty()
        && ahora.len() == marcas.len()
        && marcas.iter().all(|(nombre, antes)| {
            let ahora = marca(&ruta_de(origen, nombre));
            ahora.is_some() && ahora.as_deref() == antes.as_str()
        })
        && (guardado["reglas"].as_i64().unwrap_or(0) >= REGLAS
            || marcas.keys().all(|nombre| vale_de_antes(origen, nombre)));
    let grandes = lista("grandes")?;
    iguales.then_some(Resumen {
        analizados: usize::try_from(guardado["analizados"].as_u64()?).ok()?,
        dudosos: lista("dudosos")?,
        motores: lista("motores")?,
        recuperados: lista("recuperados")?,
        parcial: !grandes.is_empty(),
        hallazgos: crate::explicacion::leer(&guardado["hallazgos"]),
        grandes,
        mirado: guardado["mirado"].as_u64(),
        firmas: guardado["firmas"].as_u64(),
        ..Resumen::default()
    })
}

/// Lo que se dijo de una descarga en otra sesión.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeEntonces {
    pub resumen: Resumen,
    /// Hace mucho, o ha llegado una lista de virus que sabe más: vale mientras se mira otra vez por detrás, que ya consta como
    /// pendiente.
    pub repetir: bool,
}

/// El [`resultado_guardado`], si aún vale. Nada si hay que mirarla ahora. `llegada` es la de la lista de virus que hay.
#[must_use]
pub fn lo_de_entonces(
    store: &Store,
    infohash: &str,
    origen: &Path,
    archivos: Option<&[PathBuf]>,
    llegada: Option<u64>,
) -> Option<DeEntonces> {
    let resumen = resultado_guardado(store, infohash, origen, archivos)?;
    let caducado = resumen.caducado();
    let repetir = (caducado || resumen.con_lista_vieja(llegada))
        && store.volver_a_repasar(infohash).unwrap_or(false);
    (!caducado || repetir).then_some(DeEntonces { resumen, repetir })
}

/// Lo de una versión anterior, que solo guardaba los veredictos: vale si todos son buenos y lo que se ha
/// aprendido a ver desde entonces no ve nada en ninguno.
#[must_use]
pub fn resultado_de_antes(
    store: &Store,
    infohash: &str,
    origen: &Path,
    archivos: Option<&[PathBuf]>,
) -> Option<Resumen> {
    let veredictos = store.veredictos(infohash).ok()?;
    let mirado = |a: &PathBuf| {
        let nombre = nombre_relativo(origen, a);
        a == origen || veredictos.iter().any(|v| v.archivo == nombre)
    };
    let limpios = !veredictos.is_empty()
        && los_que_hay(origen, archivos)?.iter().all(mirado)
        && veredictos
            .iter()
            .all(|v| v.resultado == VeredictoMalware::Limpio && vale_de_antes(origen, &v.archivo));
    limpios.then(|| Resumen {
        analizados: veredictos.len(),
        ..Resumen::default()
    })
}

/// `marcas` dice cómo era cada archivo al mirarlo.
fn en_json(resumen: &Resumen, marcas: serde_json::Map<String, Value>) -> String {
    json!({
        "analizados": resumen.analizados,
        "dudosos": resumen.dudosos,
        "motores": resumen.motores,
        "grandes": resumen.grandes,
        "recuperados": resumen.recuperados,
        "hallazgos": crate::explicacion::en_json(&resumen.hallazgos),
        "mirado": resumen.mirado,
        "firmas": resumen.firmas,
        "reglas": REGLAS,
        "marcas": marcas,
    })
    .to_string()
}

/// ¿Vale todavía un «limpio» que se dijo de este archivo antes de las reglas de ahora?
fn vale_de_antes(origen: &Path, nombre: &str) -> bool {
    limpio_de_antes_vale(&ruta_de(origen, nombre), &nombre_entero(origen, nombre))
}

/// Un [`nombre_relativo`] con la carpeta de la descarga delante, que también cuenta: puede ser ella la que se
/// hace pasar por un vídeo.
fn nombre_entero(origen: &Path, nombre: &str) -> PathBuf {
    if origen.is_dir() {
        Path::new(origen.file_name().unwrap_or_default()).join(nombre)
    } else {
        PathBuf::from(nombre)
    }
}

/// Los archivos de una descarga que están en el disco. Nada si no se puede leer su carpeta.
fn los_que_hay(origen: &Path, archivos: Option<&[PathBuf]>) -> Option<Vec<PathBuf>> {
    let mut hay = Vec::new();
    for archivo in archivos.unwrap_or(&[origen.to_owned()]) {
        if archivo.symlink_metadata().is_ok() {
            recorrer(archivo, &mut hay).ok()?;
        }
    }
    Some(hay)
}

/// Dónde está un archivo por su [`nombre_relativo`].
fn ruta_de(origen: &Path, nombre: &str) -> PathBuf {
    if origen.is_dir() {
        origen.join(nombre)
    } else {
        origen.to_path_buf()
    }
}

/// Lo que ocupa un archivo por su [`nombre_relativo`].
fn tamano_en(origen: &Path, nombre: &str) -> Option<u64> {
    Some(std::fs::metadata(ruta_de(origen, nombre)).ok()?.len())
}

fn prev_limpio_completo(prev: Option<&Veredicto>, firmas_al_dia: bool) -> bool {
    let Some(prev) = prev else {
        return false;
    };
    if prev.resultado != VeredictoMalware::Limpio || prev.escaner.is_empty() {
        return false;
    }
    if firmas_al_dia && !prev.escaner.split(',').any(|m| m == "clamscan") {
        return false;
    }
    true
}

fn nombre_relativo(origen: &Path, archivo: &Path) -> String {
    archivo
        .strip_prefix(origen)
        .ok()
        .filter(|relativa| !relativa.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new(archivo.file_name().unwrap_or_default()))
        .display()
        .to_string()
}

/// Archivos normales bajo `ruta`. No sigue enlaces simbólicos: un torrent podría traer uno que
/// apunte fuera de su carpeta. Para en cuanto hay uno más de los que se miran.
fn recorrer(ruta: &Path, salida: &mut Vec<PathBuf>) -> Result<()> {
    recorrer_hasta(ruta, salida, MAX_ARCHIVOS)
}

fn recorrer_hasta(ruta: &Path, salida: &mut Vec<PathBuf>, tope: usize) -> Result<()> {
    if salida.len() > tope {
        return Ok(());
    }
    let m = std::fs::symlink_metadata(ruta)?;
    let tipo = m.file_type();
    if crate::restos::es_resto(&m) {
        // De un archivo que se quitó: no se puede abrir y volverá a mirarse si se baja otra vez.
    } else if tipo.is_file() {
        salida.push(ruta.to_path_buf());
    } else if tipo.is_dir() {
        let mut hijos = std::fs::read_dir(ruta)?
            .map(|entrada| entrada.map(|entrada| entrada.path()))
            .collect::<std::io::Result<Vec<_>>>()?;
        hijos.sort();
        for hijo in hijos {
            recorrer_hasta(&hijo, salida, tope)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::MetadataExt as _;

    /// Una carpeta de descarga con algo que el analizador aparta por su nombre y una nota.
    fn con_malo(que: &str) -> (PathBuf, PathBuf, Store, Gate) {
        let base = std::env::temp_dir().join(format!("undaload-{que}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let raiz = base.join("obra");
        std::fs::create_dir_all(&raiz).expect("raiz");
        std::fs::write(raiz.join("nota.txt"), "hola").expect("nota");
        std::fs::write(raiz.join(MALO), b"MZ\x90\0 programa").expect("malo");
        let store = Store::en_memoria().expect("store");
        let gate = Gate::nueva(store.clone(), base.join("cuarentena"));
        (base, raiz, store, gate)
    }

    const MALO: &str = "vídeo.mp4.exe";

    #[tokio::test]
    async fn lo_que_se_aislo_no_se_olvida_al_mirar_otra_vez() {
        let (base, raiz, store, gate) = con_malo("no-se-olvida");
        let primero = verificar_contenido(&gate, "ih", &raiz).await.expect("uno");
        assert_eq!(primero.aislados, [MALO]);
        let segundo = verificar_contenido(&gate, "ih", &raiz).await.expect("dos");
        assert_eq!(segundo.aislados, [MALO], "ya no está en la carpeta");
        store.olvidar_analisis("ih").expect("olvidar");
        // El motor pone uno vacío en el sitio del que falta: no dice nada del que se apartó.
        std::fs::write(raiz.join(MALO), "").expect("hueco");
        let tercero = verificar_contenido(&gate, "ih", &raiz).await.expect("tres");
        assert_eq!(tercero.aislados, [MALO]);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Un antivirus de mentira que da por malo lo que diga «MALO» y después hace `luego`.
    fn antivirus(base: &Path, luego: &str) -> crate::escaneo_local::EscaneoLocal {
        let guion = base.join("clamscan");
        std::fs::write(
            &guion,
            format!(
                "#!/bin/sh\nfin=0\nver() {{ if grep -q MALO \"$1\"; then echo \"$1: Malo FOUND\"; fin=1; \
                 else echo \"$1: OK\"; fi; }}\nfor a; do case \"$a\" in --file-list=*) while read -r r; \
                 do ver \"$r\"; done < \"${{a#*=}}\";; -*) ;; *) ver \"$a\";; esac; done\n{luego}\nexit $fin\n"
            ),
        )
        .expect("guion");
        std::fs::set_permissions(&guion, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .expect("chmod");
        crate::escaneo_local::EscaneoLocal::nuevo().con_clamscan(
            crate::escaneo_local::EscaneoClamscan::nueva(guion.display().to_string()).sin_caja(),
        )
    }

    /// Lo que se miró con una lista de más de un día se vuelve a mirar de verdad cuando llega otra, y solo entonces.
    #[tokio::test]
    async fn lo_mirado_con_una_lista_vieja_se_repite_cuando_llega_otra() {
        const DIA: u64 = 24 * 60 * 60;
        let base =
            std::env::temp_dir().join(format!("undaload-lista-vieja-{}", std::process::id()));
        let raiz = base.join("obra");
        std::fs::create_dir_all(&raiz).expect("raiz");
        std::fs::write(raiz.join("nota.txt"), "algo que hoy no se conoce").expect("nota");
        let store = Store::en_memoria().expect("store");
        let con =
            |escaneo| Gate::nueva(store.clone(), base.join("cuarentena")).con_escaneo(escaneo);
        let limpio = verificar_contenido(&con(antivirus(&base, "")), "ih", &raiz)
            .await
            .expect("uno");
        assert!(limpio.aislados.is_empty() && !limpio.parcial, "{limpio:?}");

        let mirado = limpio.mirado.expect("cuándo");
        let con_la_de = |firmas: u64| {
            let json = store.resultado("ih").expect("leer").expect("hay");
            let mut guardado: Value = serde_json::from_str(&json).expect("json");
            guardado["firmas"] = firmas.into();
            store
                .guardar_resultado(store.vez("ih"), "ih", Some(&guardado.to_string()))
                .expect("guardar");
        };
        let repite = |llegada: Option<u64>| {
            let apuntada =
                llegada.is_some_and(|l| store.con_lista_vieja(l).expect("leer").contains("ih"));
            let dicho = lo_de_entonces(&store, "ih", &raiz, None, llegada).expect("vale");
            assert_eq!(dicho.repetir, apuntada, "{llegada:?}");
            dicho.repetir
        };
        // Con la de ese día no hay nada que repetir, llegue la que llegue.
        con_la_de(mirado - DIA + 60);
        assert!(!repite(Some(mirado + 5)));
        // Con una más vieja, tampoco mientras no haya otra.
        let vieja = mirado - 2 * DIA;
        con_la_de(vieja);
        assert!(!repite(None) && !repite(Some(vieja)));
        assert!(store.por_repasar().expect("leer").is_empty());
        // La nueva puede llegar mientras se miraba con la otra.
        assert!(repite(Some(mirado)));
        assert!(store.por_repasar().expect("leer").contains("ih"));

        // La lista nueva ya lo conoce, y lo que se recordaba de ese archivo no lo tapa.
        let guion = base.join("clamscan");
        let sabe = || {
            let escaneo = antivirus(&base, "");
            let dice = std::fs::read_to_string(&guion).expect("guion");
            std::fs::write(&guion, dice.replace("grep -q MALO", "grep -q conoce")).expect("guion");
            escaneo
        };
        let de_memoria = verificar_contenido(&con(sabe()), "ih", &raiz)
            .await
            .expect("dos");
        assert!(
            de_memoria.aislados.is_empty(),
            "sin pedirlo, sale de lo recordado"
        );
        let otra_vez = con(sabe()).sin_lo_limpio_de(Some(mirado));
        let malo = verificar_contenido(&otra_vez, "ih", &raiz)
            .await
            .expect("tres");
        assert_eq!(malo.aislados, ["nota.txt"]);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Una descarga de más archivos de los que se miran de una vez, y un antivirus de mentira que cuenta las veces.
    fn una_grande(que: &str, cuantos: usize) -> (PathBuf, PathBuf, Store, Gate) {
        let base = std::env::temp_dir().join(format!("undaload-{que}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let raiz = base.join("obra");
        std::fs::create_dir_all(&raiz).expect("raiz");
        for i in 0..cuantos {
            std::fs::write(raiz.join(format!("{i:04}.txt")), format!("nota {i}")).expect("nota");
        }
        let store = Store::en_memoria().expect("store");
        let luego = format!("echo una >> '{}'", base.join("veces").display());
        let gate = Gate::nueva(store.clone(), base.join("cuarentena"))
            .con_escaneo(antivirus(&base, &luego));
        (base, raiz, store, gate)
    }

    fn veces(base: &Path) -> usize {
        std::fs::read_to_string(base.join("veces")).map_or(0, |v| v.lines().count())
    }

    #[tokio::test]
    async fn una_grande_va_por_tandas_y_lo_limpio_se_sabe_antes_de_acabar() {
        let cuantos = DE_UNA_VEZ + 60;
        let (base, raiz, store, gate) = una_grande("por-tandas", cuantos);
        let malo = format!("{:04}.txt", cuantos - 1);
        std::fs::write(raiz.join(&malo), "MALO").expect("malo");
        let mut avances = Vec::new();
        let r = verificar_contenido_contando(&gate, "ih", &raiz, async |a: Avance| {
            // Aún no ha acabado, y lo mirado ya consta.
            assert!(
                !store
                    .analisis("ih")
                    .expect("leer")
                    .expect("consta")
                    .terminado
            );
            avances.push(a);
            true
        })
        .await
        .expect("análisis");
        assert_eq!((r.analizados, r.aislados), (cuantos, vec![malo.clone()]));
        let van: Vec<_> = avances
            .iter()
            .map(|a| (a.mirados, a.limpios.len(), a.malware, a.quedan))
            .collect();
        assert_eq!(
            van,
            [
                (0, 0, false, true),
                (DE_UNA_VEZ, DE_UNA_VEZ, false, true),
                (cuantos, 59, true, false)
            ]
        );
        assert!(
            avances
                .iter()
                .all(|a| a.esperados == cuantos && !a.limpios.contains(&malo))
        );
        assert_eq!(veces(&base), 2, "las firmas se cargan una vez por tanda");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn una_grande_que_se_deja_a_medias_sigue_por_donde_iba() {
        let cuantos = DE_UNA_VEZ + 60;
        let (base, raiz, store, gate) = una_grande("a-medias", cuantos);
        let mut quedan = 2;
        let dejada = verificar_contenido_contando(&gate, "ih", &raiz, async |_| {
            quedan -= 1;
            quedan > 0
        })
        .await;
        assert!(dejada.is_err() && veces(&base) == 1, "{dejada:?}");
        assert_eq!(limpios_guardados(&store, "ih", &raiz).len(), DE_UNA_VEZ);
        // Uno cambia entre medias: a ese hay que volver a mirarlo.
        std::fs::write(raiz.join("0000.txt"), "otra cosa").expect("cambiado");
        assert_eq!(limpios_guardados(&store, "ih", &raiz).len(), DE_UNA_VEZ - 1);
        let mut primero = None;
        let r = verificar_contenido_contando(&gate, "ih", &raiz, async |a: Avance| {
            primero.get_or_insert(a);
            true
        })
        .await
        .expect("seguir");
        assert_eq!((r.analizados, r.parcial), (cuantos, false), "{r:?}");
        assert_eq!(primero.expect("avisa").limpios.len(), DE_UNA_VEZ - 1);
        assert_eq!(veces(&base), 2, "solo lo que faltaba");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn una_pequena_no_cuenta_nada_y_se_decide_entera() {
        let (base, raiz, _store, gate) = una_grande("pequena", 30);
        let r = verificar_contenido_contando(&gate, "ih", &raiz, async |a: Avance| {
            panic!("no hacía falta: {a:?}")
        })
        .await
        .expect("análisis");
        assert_eq!((r.analizados, veces(&base)), (30, 1));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn los_trozos_de_uno_van_en_la_misma_tanda() {
        let de = |n: String| (Path::new("/obra").join(&n), n);
        let mut lista: Vec<_> = (0..DE_UNA_VEZ - 1)
            .map(|i| de(format!("a{i:04}.txt")))
            .collect();
        lista.extend((1..=3).map(|i| de(format!("b.part{i}.rar"))));
        lista.extend((0..TANDA).map(|i| de(format!("c{i:05}.txt"))));
        let total = lista.len();
        let tandas = en_tandas(lista);
        let de_quien = |n: &str| tandas.iter().position(|t| t.iter().any(|(_, x)| x == n));
        assert_eq!(de_quien("b.part1.rar"), Some(1));
        assert_eq!(de_quien("b.part2.rar"), Some(1));
        assert_eq!(de_quien("b.part3.rar"), Some(1));
        assert_eq!(
            tandas.iter().map(Vec::len).sum::<usize>(),
            total,
            "no se pierde ninguno"
        );
        assert_eq!(tandas[0].len(), DE_UNA_VEZ - 1);
        assert!(tandas.iter().all(|t| t.len() <= TANDA));
    }

    #[test]
    fn una_bomba_de_archivos_no_se_recorre_entera() {
        let base = std::env::temp_dir().join(format!("undaload-bomba-{}", std::process::id()));
        for d in 0..5 {
            std::fs::create_dir_all(base.join(format!("{d}"))).expect("carpeta");
            for i in 0..10 {
                std::fs::write(base.join(format!("{d}/{i}")), "").expect("archivo");
            }
        }
        let mut hay = Vec::new();
        recorrer_hasta(&base, &mut hay, 20).expect("recorrer");
        assert_eq!(hay.len(), 21, "uno más, para saber que sobran");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// El antivirus dice que A está limpio y, antes de sacar conclusiones, en su sitio hay ya B.
    #[tokio::test]
    async fn el_limpio_de_uno_no_vale_para_el_que_pongan_en_su_sitio() {
        for (caso, otro, poner) in [
            (
                "encima",
                "MALO",
                "touch -r \"$A\" \"$F\"; cat \"$B\" > \"$A\"; touch -r \"$F\" \"$A\"",
            ),
            (
                "cambiado",
                "MALO",
                "touch -r \"$A\" \"$B\"; mv \"$B\" \"$A\"",
            ),
            ("mayor", "MALO y más largo", "mv \"$B\" \"$A\""),
        ] {
            let base =
                std::env::temp_dir().join(format!("undaload-otro-{caso}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&base);
            let raiz = base.join("obra");
            std::fs::create_dir_all(&raiz).expect("raiz");
            let (a, b) = (raiz.join("nota.txt"), base.join("b"));
            std::fs::write(&a, "hola").expect("a");
            std::fs::write(raiz.join("vecina.txt"), "nada").expect("vecina");
            std::fs::write(&b, otro).expect("b");
            let era = marca(&a);
            let store = Store::en_memoria().expect("store");
            let luego = format!(
                "A='{}' B='{}' F='{}'\n[ -e \"$B\" ] && {{ {poner}; }}",
                a.display(),
                b.display(),
                base.join("fecha").display()
            );
            let gate = Gate::nueva(store.clone(), base.join("cuarentena"))
                .con_escaneo(antivirus(&base, &luego));
            let r = verificar_contenido(&gate, "ih", &raiz)
                .await
                .expect("primero");
            assert_eq!(std::fs::read_to_string(&a).expect("leer"), otro, "{caso}");
            if caso != "mayor" {
                assert_eq!(marca(&a), era, "{caso}: por fuera es el mismo");
            }
            assert_eq!(r.dudosos, ["nota.txt"], "{caso}: {r:?}");
            assert!(r.parcial && r.hallazgos[0].por_que[0].contains("Ha cambiado"));
            let limpios: Vec<String> = store
                .veredictos("ih")
                .expect("veredictos")
                .into_iter()
                .filter(|v| v.resultado == VeredictoMalware::Limpio)
                .map(|v| v.archivo)
                .collect();
            assert_eq!(limpios, ["vecina.txt"], "{caso}: el otro sigue valiendo");
            for bytes in ["hola", otro] {
                let sha = crate::hash::sha256_bytes(bytes.as_bytes());
                assert!(store.leer_cache(&sha).expect("caché").is_none(), "{caso}");
            }
            assert_eq!(resultado_guardado(&store, "ih", &raiz, None), None);
            assert_eq!(resultado_de_antes(&store, "ih", &raiz, None), None);

            // Al repetirlo se mira el que hay.
            let r = verificar_contenido(&gate, "ih", &raiz)
                .await
                .expect("segundo");
            assert_eq!(r.aislados, ["nota.txt"], "{caso}: {r:?}");
            let _ = std::fs::remove_dir_all(&base);
        }
    }

    /// Un análisis cortado después de mirar el primero, que alguien cambia antes de seguir.
    #[tokio::test]
    async fn al_reanudar_solo_vale_lo_del_archivo_que_se_miro() {
        let (base, raiz, store, gate) = con_malo("reanudar-cambiado");
        std::fs::remove_file(raiz.join(MALO)).expect("fuera");
        let nota = raiz.join("nota.txt");
        let cortado = |marca: Option<&str>| {
            let vez = store.vez("ih");
            let visto = Veredicto {
                infohash: "ih".into(),
                archivo: "nota.txt".into(),
                resultado: VeredictoMalware::Limpio,
                escaner: "de antes".into(),
            };
            store.apuntar_veredicto(vez, &visto, marca).expect("visto");
            let a_medias = EstadoAnalisis {
                infohash: "ih".into(),
                terminado: false,
                esperados: 1,
                mirados: 1,
                errores: Vec::new(),
            };
            store.guardar_analisis(&a_medias).expect("a medias");
        };
        let de_antes = "de antes".to_owned();
        let era = marca(&nota).expect("marca");

        cortado(Some(&era));
        let igual = verificar_contenido(&gate, "ih", &raiz)
            .await
            .expect("igual");
        assert_eq!(igual.motores, std::slice::from_ref(&de_antes));

        // Del mismo tamaño, con otra fecha; y uno del que no se apuntó cómo era.
        std::fs::write(&nota, "hoy!").expect("otro");
        for guardada in [Some(era.as_str()), None] {
            cortado(guardada);
            let otro = verificar_contenido(&gate, "ih", &raiz).await.expect("otro");
            assert!(!otro.motores.contains(&de_antes), "{guardada:?}: {otro:?}");
            assert_eq!(otro.analizados, 1);
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Lo que descubra el análisis de una que se ha quitado no se apunta ni toca nada, aunque se haya
    /// vuelto a añadir.
    #[tokio::test]
    async fn quitarla_mientras_se_analiza_lo_deja_sin_efecto() {
        let (base, raiz, store, gate) = con_malo("quitada");
        // Un antivirus que tarda hasta que se le deja seguir.
        let (empieza, sigue) = (base.join("empieza"), base.join("sigue"));
        let guion = base.join("clamscan");
        std::fs::write(
            &guion,
            format!(
                "#!/bin/sh\ntouch '{}'\nwhile [ ! -e '{}' ]; do sleep 0.05; done\nexit 0\n",
                empieza.display(),
                sigue.display()
            ),
        )
        .expect("guion");
        std::fs::set_permissions(&guion, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .expect("chmod");
        let clamscan =
            crate::escaneo_local::EscaneoClamscan::nueva(guion.display().to_string()).sin_caja();
        let gate =
            gate.con_escaneo(crate::escaneo_local::EscaneoLocal::nuevo().con_clamscan(clamscan));
        let quitar = {
            let store = store.clone();
            std::thread::spawn(move || {
                while !empieza.exists() {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                store.quitar("ih").expect("quitar");
                std::fs::write(sigue, "").expect("seguir");
            })
        };
        let fin = verificar_contenido(&gate, "ih", &raiz).await;
        quitar.join().expect("quitada");
        assert!(fin.is_err(), "{fin:?}");
        assert!(store.veredictos("ih").expect("veredictos").is_empty());
        assert!(store.analisis("ih").expect("análisis").is_none());
        assert!(raiz.join(MALO).is_file(), "ya no es cosa suya apartarlo");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn de_un_torrent_solo_se_miran_sus_archivos() {
        let (base, raiz, _, gate) = con_malo("solo-los-suyos");
        std::fs::write(raiz.join("otra.txt"), "suya").expect("otra");
        std::fs::set_permissions(
            raiz.join(MALO),
            std::os::unix::fs::PermissionsExt::from_mode(0o755),
        )
        .expect("chmod");
        let de = |nombres: &[&str]| nombres.iter().map(|n| raiz.join(n)).collect::<Vec<_>>();
        let mirar = async |id: &str, nombres: &[&str]| {
            verificar_archivos_en(&gate, id, &raiz, &de(nombres), &base).await
        };
        let suyos = mirar("limpio", &["nota.txt", "otra.txt", "sin bajar.txt"])
            .await
            .expect("suyos");
        assert_eq!((suyos.analizados, suyos.aislados.len()), (2, 0));
        let ajeno = std::fs::metadata(raiz.join(MALO)).expect("sigue ahí");
        assert_eq!(ajeno.mode() & 0o777, 0o755);
        assert!(
            gate.cuarentena()
                .marca(&raiz.join(MALO))
                .expect("marca")
                .is_none()
        );

        // Y al revés: el malo es el suyo y el de al lado se queda como está.
        std::fs::set_permissions(
            raiz.join("otra.txt"),
            std::os::unix::fs::PermissionsExt::from_mode(0o755),
        )
        .expect("chmod");
        let malo = mirar("malo", &["nota.txt", MALO]).await.expect("malo");
        assert_eq!(malo.aislados, [MALO]);
        let vecino = std::fs::metadata(raiz.join("otra.txt")).expect("vecino");
        assert_eq!(vecino.mode() & 0o777, 0o755);
        assert!(mirar("ninguno", &["sin bajar.txt"]).await.is_err());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Lo que no se pudo apartar sigue siendo malware aunque la próxima vez no se pueda leer.
    #[tokio::test]
    async fn lo_que_no_se_pudo_apartar_no_pasa_por_un_fallo() {
        use std::os::unix::fs::PermissionsExt as _;
        let (base, raiz, store, gate) = con_malo("sin-apartar");
        let malo = Veredicto {
            infohash: "ih".into(),
            archivo: MALO.into(),
            resultado: VeredictoMalware::Malware,
            escaner: "yara".into(),
        };
        store.alta_veredicto(&malo).expect("malo");
        let dicho = format!("{MALO}: disco de solo lectura");
        let a_medias = EstadoAnalisis {
            infohash: "ih".into(),
            terminado: false,
            esperados: 2,
            mirados: 2,
            errores: vec![format!("{}{dicho}", EstadoAnalisis::SIN_AISLAR)],
        };
        store.guardar_analisis(&a_medias).expect("a medias");
        let permiso = |modo| {
            let permisos = std::fs::Permissions::from_mode(modo);
            std::fs::set_permissions(raiz.join(MALO), permisos).expect("chmod");
        };
        permiso(0o000);
        let otra = verificar_contenido(&gate, "ih", &raiz).await.expect("otra");
        assert_eq!(otra.sin_aislar, std::slice::from_ref(&dicho), "{otra:?}");
        let guardado = malware_guardado(&store, "ih").expect("consta");
        assert_eq!(guardado.sin_aislar, [dicho]);
        assert!(guardado.aislados.is_empty(), "sigue en su sitio");

        permiso(0o644);
        let al_fin = verificar_contenido(&gate, "ih", &raiz)
            .await
            .expect("al fin");
        assert_eq!((al_fin.aislados.len(), al_fin.sin_aislar.len()), (1, 0));
        let guardado = malware_guardado(&store, "ih").expect("consta");
        assert_eq!(guardado.aislados, [MALO]);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn sin_ningun_archivo_no_hay_nada_limpio() {
        let (base, _, _, gate) = con_malo("sin-archivos");
        let vacia = base.join("vacia");
        std::fs::create_dir_all(&vacia).expect("vacía");
        assert!(verificar_contenido(&gate, "ih", &vacia).await.is_err());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn lo_propio_no_se_analiza_lo_pida_quien_lo_pida() {
        let (base, raiz, store, gate) = con_malo("propio");
        store
            .registrar_compartido_propio("ih", None, None)
            .expect("propio");
        assert!(verificar_contenido(&gate, "ih", &raiz).await.is_err());
        assert!(raiz.join(MALO).is_file(), "se ha movido");
        // Sin poder saber si lo es, tampoco.
        store.sin_tabla("compartidos_propios");
        assert!(store.es_compartido_propio("otra").is_err());
        assert!(verificar_contenido(&gate, "otra", &raiz).await.is_err());
        assert!(raiz.join(MALO).is_file(), "se ha movido");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn no_se_mira_nada_fuera_de_la_carpeta() {
        let base =
            std::env::temp_dir().join(format!("undaload-verificacion-raiz-{}", std::process::id()));
        let permitida = base.join("permitida");
        let fuera = base.join("fuera");
        std::fs::create_dir_all(&permitida).expect("permitida");
        std::fs::create_dir_all(&fuera).expect("fuera");
        std::fs::write(fuera.join("ajeno.txt"), b"fuera").expect("ajeno");
        std::fs::write(permitida.join("ok.txt"), b"dentro").expect("ok");
        let escape = permitida.join("escape");
        std::os::unix::fs::symlink(&fuera, &escape).expect("symlink");

        let store = Store::en_memoria().expect("store");
        let gate = Gate::nueva(store, base.join("cuarentena"));
        assert!(
            verificar_archivos_en(&gate, "ih", &fuera, &[fuera.join("ajeno.txt")], &permitida)
                .await
                .is_err()
        );
        assert!(
            verificar_archivos_en(
                &gate,
                "ih",
                &escape,
                &[escape.join("ajeno.txt")],
                &permitida
            )
            .await
            .is_err()
        );
        let ok = verificar_archivos_en(
            &gate,
            "ih",
            &permitida,
            &[permitida.join("ok.txt")],
            &permitida,
        )
        .await
        .expect("dentro");
        assert_eq!(ok.analizados, 1);
        std::fs::remove_dir_all(&base).expect("teardown");
    }

    #[tokio::test]
    async fn continua_si_falla_aislar_y_registra_sin_aislar() {
        let base = std::env::temp_dir().join(format!(
            "undaload-verificacion-sin-aislar-{}",
            std::process::id()
        ));
        let raiz = base.join("descarga");
        std::fs::create_dir_all(&raiz).expect("raiz");
        // Archivo regular donde debería ir la carpeta de cuarentena: impide crear cuarentena.
        let cuarentena_rota = base.join("cuarentena-archivo");
        std::fs::write(&cuarentena_rota, b"bloquea").expect("bloquea");
        // Vídeo con cabecera PE real (debe ir a cuarentena) y un txt normal.
        let mut pe = vec![0u8; 0x90];
        pe[0..4].copy_from_slice(&[0x4D, 0x5A, 0x90, 0x00]);
        pe[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        std::fs::write(raiz.join("a-falso.mkv"), &pe).expect("pe");
        std::fs::write(raiz.join("b-normal.txt"), b"hola").expect("txt");

        let store = Store::en_memoria().expect("store");
        let gate = Gate::nueva(store, &cuarentena_rota);
        let resumen = verificar_contenido(&gate, "ih-sin-aislar", &raiz)
            .await
            .expect("verificar");
        assert_eq!(resumen.analizados, 2);
        assert_eq!(resumen.sin_aislar.len(), 1);
        assert!(resumen.parcial);
        assert!(!resumen.motores.is_empty());
        std::fs::remove_dir_all(&base).expect("teardown");
    }

    #[tokio::test]
    async fn cache_hit_cuenta_como_mirado_y_guarda_veredicto() {
        let base = std::env::temp_dir().join(format!(
            "undaload-verificacion-cache-{}",
            std::process::id()
        ));
        let raiz = base.join("descarga");
        std::fs::create_dir_all(&raiz).expect("raiz");
        let contenido = b"contenido repetido limpio";
        let sha = crate::hash::sha256_bytes(contenido);
        std::fs::write(raiz.join("uno.txt"), contenido).expect("uno");
        std::fs::write(raiz.join("dos.txt"), contenido).expect("dos");

        let store = Store::en_memoria().expect("store");
        store
            .guardar_en_cache(
                &sha,
                VeredictoMalware::Limpio,
                &["yara".to_string(), "clamscan".to_string()],
            )
            .expect("cache");
        let escaneo = crate::escaneo_local::EscaneoLocal::nuevo().con_clamscan(
            crate::escaneo_local::EscaneoClamscan::nueva("undaload-no-existe-xyz"),
        );
        let gate = Gate::nueva(store.clone(), base.join("cuarentena")).con_escaneo(escaneo);
        let resumen = verificar_contenido(&gate, "ih-cache", &raiz)
            .await
            .expect("verificar");
        assert_eq!(resumen.analizados, 2);
        assert_eq!(resumen.sin_analizar.len(), 0);
        assert!(!resumen.parcial);
        assert_eq!(
            resumen.motores,
            vec!["clamscan".to_string(), "yara".to_string()]
        );
        assert_eq!(store.veredictos("ih-cache").expect("v").len(), 2);
        let estado = store.analisis("ih-cache").expect("a").expect("existe");
        assert!(estado.terminado);
        assert_eq!(estado.esperados, 2);
        assert_eq!(estado.mirados, 2);
        std::fs::remove_dir_all(&base).expect("teardown");
    }

    #[tokio::test]
    async fn lo_demasiado_grande_se_recuerda_mientras_no_cambie() {
        let base =
            std::env::temp_dir().join(format!("undaload-sin-remedio-{}", std::process::id()));
        let raiz = base.join("descarga");
        std::fs::create_dir_all(&raiz).expect("raiz");
        std::fs::write(raiz.join("léeme.txt"), b"hola").expect("nota");
        let dmg = raiz.join("sistema.dmg");
        let alargar = |bytes| {
            let archivo = std::fs::File::create(&dmg).expect("crear");
            archivo.set_len(bytes).expect("alargar");
        };
        alargar(2_000);
        let clamscan = base.join("clamscan");
        std::fs::write(
            &clamscan,
            "#!/bin/sh\nfor a; do case \"$a\" in --file-list=*) lista=${a#*=};; esac; done\n\
             while read -r r; do case \"$r\" in\n\
             *.dmg) echo \"$r: Heuristics.Limits.Exceeded.MaxFiles FOUND\";;\n\
             *) echo \"$r: OK\";; esac; done < \"$lista\"\nexit 2\n",
        )
        .expect("guion");
        std::fs::set_permissions(
            &clamscan,
            std::os::unix::fs::PermissionsExt::from_mode(0o755),
        )
        .expect("chmod");
        let store = Store::en_memoria().expect("store");
        let clamscan =
            crate::escaneo_local::EscaneoClamscan::nueva(clamscan.display().to_string()).sin_caja();
        let gate = Gate::nueva(store.clone(), base.join("cuarentena"))
            .con_escaneo(crate::escaneo_local::EscaneoLocal::nuevo().con_clamscan(clamscan));
        assert_eq!(resultado_guardado(&store, "ih", &raiz, None), None);
        let resumen = verificar_contenido(&gate, "ih", &raiz)
            .await
            .expect("resumen");
        assert_eq!(resumen.grandes, ["sistema.dmg"]);
        assert_eq!(resumen.dudosos, ["sistema.dmg"]);
        assert_eq!(resultado_guardado(&store, "ih", &raiz, None), Some(resumen));
        // Si se cambia por otro o se pide otra vez, se mira de nuevo.
        alargar(1_000);
        assert_eq!(resultado_guardado(&store, "ih", &raiz, None), None);
        std::fs::write(raiz.join("léeme.txt"), b"hola otra vez").expect("nota");
        store.olvidar_analisis("ih").expect("olvidar");
        let otra = verificar_contenido(&gate, "ih", &raiz).await.expect("otra");
        assert_eq!(resultado_guardado(&store, "ih", &raiz, None), Some(otra));
        store.olvidar_analisis("ih").expect("olvidar");
        assert_eq!(resultado_guardado(&store, "ih", &raiz, None), None);
        std::fs::remove_dir_all(&base).expect("teardown");
    }

    /// B1: al reabrir se dice lo de entonces sin leer nada, y un vídeo raro no pasa a ser bueno por ello.
    #[tokio::test]
    async fn lo_ya_mirado_se_recuerda_tal_cual_mientras_no_cambie() {
        let base = std::env::temp_dir().join(format!("undaload-recuerda-{}", std::process::id()));
        let raiz = base.join("descarga");
        std::fs::create_dir_all(&raiz).expect("raiz");
        std::fs::write(raiz.join("nota.txt"), "hola").expect("nota");
        let clamscan = base.join("clamscan");
        std::fs::write(
            &clamscan,
            "#!/bin/sh\nfor a; do case \"$a\" in --file-list=*) lista=${a#*=};; -*) ;; *) \
             echo \"$a: OK\";; esac; done\n[ -n \"$lista\" ] && while read -r r; do echo \"$r: OK\"; \
             done < \"$lista\"\nexit 0\n",
        )
        .expect("guion");
        std::fs::set_permissions(
            &clamscan,
            std::os::unix::fs::PermissionsExt::from_mode(0o755),
        )
        .expect("chmod");
        let store = Store::en_memoria().expect("store");
        let clamscan =
            crate::escaneo_local::EscaneoClamscan::nueva(clamscan.display().to_string()).sin_caja();
        let gate = Gate::nueva(store.clone(), base.join("cuarentena"))
            .con_escaneo(crate::escaneo_local::EscaneoLocal::nuevo().con_clamscan(clamscan));

        let limpio = verificar_contenido(&gate, "ih", &raiz).await.expect("uno");
        assert!(!limpio.parcial && limpio.dudosos.is_empty(), "{limpio:?}");
        assert_eq!(resultado_guardado(&store, "ih", &raiz, None), Some(limpio));

        // Con las firmas de hace más de un mes no basta: se dice y se repite por detrás.
        let vez = store.vez("ih");
        let mut guardado: Value =
            serde_json::from_str(&store.resultado("ih").expect("leer").expect("hay"))
                .expect("json");
        assert!(
            !lo_de_entonces(&store, "ih", &raiz, None, None)
                .expect("vale")
                .repetir
        );
        guardado["mirado"] = (ahora() - 31 * 24 * 60 * 60).into();
        let viejo = guardado.to_string();
        store
            .guardar_resultado(vez, "ih", Some(&viejo))
            .expect("viejo");
        assert!(store.por_repasar().expect("leer").is_empty());
        assert!(
            lo_de_entonces(&store, "ih", &raiz, None, None)
                .expect("vale")
                .repetir
        );
        assert!(store.por_repasar().expect("leer").contains("ih"));
        verificar_contenido(&gate, "ih", &raiz)
            .await
            .expect("repaso");
        assert!(store.por_repasar().expect("leer").is_empty());
        assert!(
            !lo_de_entonces(&store, "ih", &raiz, None, None)
                .expect("vale")
                .repetir
        );

        std::fs::write(raiz.join("clip.mp4"), "esto no es un vídeo").expect("raro");
        store.olvidar_analisis("ih").expect("olvidar");
        let raro = verificar_contenido(&gate, "ih", &raiz).await.expect("dos");
        assert_eq!(raro.dudosos, ["clip.mp4"]);
        assert_eq!(resultado_guardado(&store, "ih", &raiz, None), Some(raro));
        // Por sus veredictos parecería bueno: por eso no se reconstruye con ellos.
        assert!(
            store
                .veredictos("ih")
                .expect("leer")
                .iter()
                .all(|v| v.resultado == VeredictoMalware::Limpio)
        );
        assert_eq!(resultado_de_antes(&store, "ih", &raiz, None), None);

        // Con uno más, que no ha mirado nadie, tampoco vale; si es de otra descarga, sí.
        let suyos = [raiz.join("nota.txt"), raiz.join("clip.mp4")];
        std::fs::write(raiz.join("nuevo.bin"), "recién llegado").expect("nuevo");
        assert_eq!(resultado_guardado(&store, "ih", &raiz, None), None);
        assert!(resultado_guardado(&store, "ih", &raiz, Some(&suyos)).is_some());
        let con_el_nuevo = [suyos.as_slice(), &[raiz.join("nuevo.bin")]].concat();
        assert_eq!(
            resultado_guardado(&store, "ih", &raiz, Some(&con_el_nuevo)),
            None
        );
        std::fs::remove_file(raiz.join("nuevo.bin")).expect("quitar");

        std::fs::write(raiz.join("nota.txt"), "otra").expect("cambia");
        assert_eq!(resultado_guardado(&store, "ih", &raiz, None), None);
        std::fs::remove_dir_all(&base).expect("teardown");
    }

    /// Ningún «limpio» de antes de estas reglas se conserva sin pasarlas: ni el resultado que se guardó, ni el
    /// que se saca de los veredictos, ni el de un análisis a medias.
    #[tokio::test]
    async fn un_limpio_de_antes_solo_vale_si_las_reglas_de_ahora_no_ven_nada() {
        let base = std::env::temp_dir().join(format!("undaload-de-antes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let mkv = [0x1A, 0x45, 0xDF, 0xA3, 0, 0, 0, 0];
        let casos: [(&str, &str, &[u8], bool); 7] = [
            ("video", "peli.mkv", &mkv, true),
            ("texto", "nota.txt", b"hola", true),
            ("imagen", "app.dmg", b"koly", false),
            ("comprimido", "cosas.zip", b"PK\x05\x06", false),
            ("disfraz", "foto.jpg.command", b"echo hola", false),
            ("guion", "peli.srt", b"#!/bin/sh\nrm -rf x", false),
            ("Peli.mkv.app", "Info.plist", b"<plist/>", false),
        ];
        for (carpeta, nombre, bytes, vale) in casos {
            let raiz = base.join(carpeta);
            std::fs::create_dir_all(&raiz).expect("raiz");
            let archivo = raiz.join(nombre);
            std::fs::write(&archivo, bytes).expect("archivo");
            let store = Store::en_memoria().expect("store");
            let vez = store.vez("ih");
            let era = marca(&archivo).expect("marca");
            let visto = Veredicto {
                infohash: "ih".into(),
                archivo: nombre.into(),
                resultado: VeredictoMalware::Limpio,
                escaner: "de antes".into(),
            };
            store
                .apuntar_veredicto(vez, &visto, Some(&era))
                .expect("visto");
            assert_eq!(
                resultado_de_antes(&store, "ih", &raiz, None).is_some(),
                vale,
                "{nombre}: por sus veredictos"
            );

            let marcas = [(nombre.to_owned(), Value::from(era))];
            let guardar = |reglas: Option<i64>| {
                let resumen = Resumen {
                    analizados: 1,
                    ..Resumen::default()
                };
                let mut json: Value =
                    serde_json::from_str(&en_json(&resumen, marcas.clone().into_iter().collect()))
                        .expect("json");
                match reglas {
                    Some(reglas) => json["reglas"] = reglas.into(),
                    None => drop(json.as_object_mut().expect("objeto").remove("reglas")),
                }
                store
                    .guardar_resultado(vez, "ih", Some(&json.to_string()))
                    .expect("guardar");
                resultado_guardado(&store, "ih", &raiz, None).is_some()
            };
            assert_eq!(guardar(None), vale, "{nombre}: guardado sin reglas");
            assert_eq!(guardar(Some(REGLAS - 1)), vale, "{nombre}: de otras");
            assert!(guardar(Some(REGLAS)), "{nombre}: con las de ahora");

            store
                .guardar_analisis(&EstadoAnalisis {
                    infohash: "ih".into(),
                    terminado: false,
                    esperados: 1,
                    mirados: 1,
                    errores: Vec::new(),
                })
                .expect("a medias");
            let gate = Gate::nueva(store.clone(), base.join("cuarentena"))
                .con_escaneo(antivirus(&base, ""));
            let r = verificar_contenido(&gate, "ih", &raiz)
                .await
                .expect("seguir");
            assert_eq!(
                r.motores.contains(&"de antes".to_owned()),
                vale,
                "{nombre}: al seguir: {r:?}"
            );
        }
        std::fs::remove_dir_all(&base).expect("teardown");
    }

    #[tokio::test]
    async fn parcial_se_reanaliza_cuando_firmas_pasan_a_al_dia() {
        use std::os::unix::fs::PermissionsExt;
        let base = std::env::temp_dir().join(format!(
            "undaload-verificacion-reanaliza-firmas-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        let raiz = base.join("descarga");
        let db = base.join("db");
        let bin_dir = base.join("bin");
        std::fs::create_dir_all(&raiz).expect("raiz");
        std::fs::create_dir_all(&bin_dir).expect("bin");
        std::fs::write(raiz.join("nota.txt"), b"contenido normal").expect("nota");

        let fake_clam = bin_dir.join("clamscan");
        let fake_fresh = bin_dir.join("freshclam");
        std::fs::write(&fake_clam, "#!/bin/sh\necho \"$1: OK\"\nexit 0\n").expect("clam");
        std::fs::set_permissions(&fake_clam, std::fs::Permissions::from_mode(0o755))
            .expect("chmod");
        std::fs::write(
            &fake_fresh,
            "#!/bin/sh\n\
datadir=\"\"\n\
for arg in \"$@\"; do\n\
  case \"$arg\" in\n\
    --datadir=*) datadir=\"${arg#--datadir=}\" ;;\n\
  esac\n\
done\n\
echo main > \"$datadir/main.cvd\"\n\
echo daily > \"$datadir/daily.cvd\"\n\
exit 0\n",
        )
        .expect("fresh");
        std::fs::set_permissions(&fake_fresh, std::fs::Permissions::from_mode(0o755))
            .expect("chmod");

        let store = Store::en_memoria().expect("store");
        // 1) Sin firmas todavía: el análisis queda parcial y no terminado.
        // Un guion no corre en la caja, que no deja lanzar su intérprete.
        let con_guion = |firmas: &crate::firmas::Firmas| {
            Gate::nueva(store.clone(), base.join("cuarentena")).con_escaneo(
                crate::escaneo_local::EscaneoLocal::nuevo()
                    .con_firmas(firmas)
                    .con_guion(),
            )
        };
        let sin_base = crate::firmas::Firmas::con_binarios(&db, Some(fake_clam.clone()), None);
        let gate_parcial = con_guion(&sin_base);
        let r1 = verificar_contenido(&gate_parcial, "ih-firmas", &raiz)
            .await
            .expect("r1");
        assert!(r1.parcial);
        assert!(!r1.motores.contains(&"clamscan".to_string()));
        let est1 = store.analisis("ih-firmas").expect("a1").expect("existe");
        assert!(!est1.terminado);
        assert_eq!(
            store.veredictos("ih-firmas").expect("v1")[0].resultado,
            VeredictoMalware::Desconocido
        );

        // 2) Llegan las firmas: se vuelve a analizar y queda completo/limpio.
        let con_base =
            crate::firmas::Firmas::con_binarios(&db, Some(fake_clam.clone()), Some(fake_fresh));
        // Como en la app: espera a `freshclam` en un hilo de los que pueden.
        let suyas = con_base.clone();
        let estado = tokio::task::spawn_blocking(move || suyas.actualizar_bloqueante());
        assert!(matches!(
            estado.await.expect("acaba"),
            crate::firmas::EstadoFirmas::AlDia { .. }
        ));
        let gate_ok = con_guion(&con_base);
        let r2 = verificar_contenido(&gate_ok, "ih-firmas", &raiz)
            .await
            .expect("r2");
        assert!(!r2.parcial);
        assert!(r2.motores.contains(&"clamscan".to_string()));
        let est2 = store.analisis("ih-firmas").expect("a2").expect("existe");
        assert!(est2.terminado);
        assert_eq!(
            store.veredictos("ih-firmas").expect("v2")[0].resultado,
            VeredictoMalware::Limpio
        );
        std::fs::remove_dir_all(&base).expect("teardown");
    }

    #[tokio::test]
    async fn guarda_estado_analisis_y_reanuda_interrumpido() {
        let base = std::env::temp_dir().join(format!(
            "undaload-verificacion-reanudar-{}",
            std::process::id()
        ));
        let raiz = base.join("descarga");
        std::fs::create_dir_all(&raiz).expect("raiz");
        std::fs::write(raiz.join("a.txt"), b"uno").expect("a");
        std::fs::write(raiz.join("b.txt"), b"dos").expect("b");
        std::fs::write(raiz.join("c.txt"), b"tres").expect("c");

        let store = Store::en_memoria().expect("store");
        // Simula corte previo tras 1 de 3 archivos.
        store
            .alta_veredicto(&crate::store::Veredicto {
                infohash: "ih-res".to_string(),
                archivo: "a.txt".to_string(),
                resultado: crate::store::VeredictoMalware::Limpio,
                escaner: "yara,clamscan".to_string(),
            })
            .expect("veredicto");
        store
            .guardar_analisis(&crate::store::EstadoAnalisis {
                infohash: "ih-res".to_string(),
                terminado: false,
                esperados: 3,
                mirados: 1,
                errores: Vec::new(),
            })
            .expect("analisis");

        let gate = Gate::nueva(store.clone(), base.join("cuarentena"));
        let resumen = verificar_contenido(&gate, "ih-res", &raiz)
            .await
            .expect("verificar");
        assert_eq!(resumen.analizados, 3);
        let estado = store.analisis("ih-res").expect("leer").expect("existe");
        assert_eq!(estado.esperados, 3);
        assert_eq!(estado.mirados, 3);
        std::fs::remove_dir_all(&base).expect("teardown");
    }

    #[tokio::test]
    async fn analiza_la_carpeta_sin_seguir_enlaces() {
        let base =
            std::env::temp_dir().join(format!("undaload-verificacion-{}", std::process::id()));
        let raiz = base.join("descarga");
        std::fs::create_dir_all(raiz.join("sub")).expect("carpeta");
        std::fs::write(base.join("ajeno.txt"), "no es de la descarga").expect("ajeno");
        std::fs::write(raiz.join("leeme.txt"), "hola").expect("archivo");
        std::fs::write(raiz.join("sub/notas.txt"), "nada raro").expect("archivo");
        std::os::unix::fs::symlink(base.join("ajeno.txt"), raiz.join("enlace.txt"))
            .expect("enlace");

        let store = Store::en_memoria().expect("store");
        let gate = Gate::nueva(store.clone(), base.join("cuarentena"));
        let resumen = verificar_contenido(&gate, "abc", &raiz)
            .await
            .expect("verificar");

        assert_eq!(resumen.analizados + resumen.sin_analizar.len(), 2);
        assert!(resumen.aislados.is_empty());
        // El gate comparte el almacén: sus veredictos se ven desde fuera.
        assert_eq!(
            store.veredictos("abc").expect("veredictos").len(),
            resumen.analizados
        );
        std::fs::remove_dir_all(&base).expect("teardown");
    }

    #[tokio::test]
    async fn sin_antivirus_compatible_queda_parcial_con_motivo_y_sin_cache_limpia() {
        let base = std::env::temp_dir().join(format!("undaload-sin-av-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("carpeta");
        let video = base.join("sintel.mkv");
        std::fs::write(&video, b"\x1A\x45\xDF\xA3contenido-de-prueba").expect("video");

        let motivo = "El antivirus (ClamAV 1.5.5) necesita macOS 14.8 o posterior y este Mac tiene macOS 13.6.";
        let store = Store::en_memoria().expect("store");
        let gate = Gate::nueva(store.clone(), base.join("cuarentena")).sin_clamscan(motivo);
        let resumen = verificar_contenido(&gate, "ih-sin-av", &video)
            .await
            .expect("verificar");

        assert_eq!(resumen.analizados, 1);
        assert!(resumen.parcial);
        assert_eq!(resumen.motivo_parcial.as_deref(), Some(motivo));
        assert!(resumen.dudosos.is_empty(), "un vídeo normal se puede usar");
        assert!(resumen.aislados.is_empty());
        assert!(resumen.motores.contains(&"yara".to_string()));
        assert!(!resumen.motores.contains(&"clamscan".to_string()));

        let sha = crate::hash::sha256_archivo(&video).expect("sha");
        assert!(
            store.leer_cache(&sha).expect("cache").is_none(),
            "sin ClamAV no debe sellarse como limpio en caché"
        );
        let _ = std::fs::remove_dir_all(&base);
    }
}
