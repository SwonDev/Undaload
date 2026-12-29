//! Gate de verificación de malware pre-instalación: cuarentena → hash → caché de
//! veredictos → scan local → política por tipo → decisión. El modelo (brain) **propone** y
//! el gate **decide**: una [`Propuesta`] del asistente puede escalar ([`Escalar`](Propuesta::Escalar)/
//! [`Cuarentena`](Propuesta::Cuarentena)) pero nunca degradar un veredicto (anti-jailbreak del
//! asistente).
//!
//! Pipeline:
//! 1. Hash primero (SHA-256 streaming) + caché de veredictos keyed por SHA-256 (TTL 30 días; hit
//!    = cero llamadas). Nunca se guarda en caché un «limpio» si algún motor falló o no estaba.
//! 2. Scan local (YARA-X + clamscan; miembros de contenedores vía bsdtar).
//! 3. Política por tipo ([`TipoArchivo`](crate::politica::TipoArchivo)): sensibles/alto riesgo/
//!    miembros/hash-basta; disfraces, atajos que ejecutan algo y vídeos que no lo son (`disfraz.rs`).
//! 4. Decisión: clean+scan ok = [`Instalar`](Decision::Instalar); unknown+alto riesgo (o indicio,
//!    contenedor parcial o anomalía estructural de media) = [`PedirMasScan`](Decision::PedirMasScan);
//!    malware match o vídeo disfrazado = [`Cuarentena`](Decision::Cuarentena).
//!
//! El scan local es bloqueante (CLI/proceso) dentro del `async`: son llamadas cortas por archivo.

use std::path::{Path, PathBuf};

use crate::Result;
use crate::cuarentena::Cuarentena;
use crate::disfraz::Aspecto;
use crate::escaneo_local::{EscaneoLocal, EstadoClamscan, ReporteEscaneo};
use crate::instantanea::{Instantanea, Juntas};
use crate::politica::TipoArchivo;
use crate::store::{REGLAS, Store, Veredicto, VeredictoCacheado, VeredictoMalware};

/// Gate de verificación pre-instalación.
pub struct Gate {
    store: Store,
    cuarentena: Cuarentena,
    escaneo: EscaneoLocal,
    /// Los «limpio» que se recuerdan de entonces o de antes no cuentan.
    olvida_hasta: Option<u64>,
}

impl Gate {
    /// Gate con store, cuarentena en `cuarentena` y scan local por defecto (YARA-X indicios PE/bait
    /// + clamscan del PATH).
    pub fn nueva(store: Store, cuarentena: impl Into<PathBuf>) -> Self {
        Self {
            store,
            cuarentena: Cuarentena::nueva(cuarentena),
            escaneo: EscaneoLocal::nuevo(),
            olvida_hasta: None,
        }
    }

    /// Configura el scan local (YARA-X + clamscan).
    #[must_use]
    pub fn con_escaneo(mut self, escaneo: EscaneoLocal) -> Self {
        self.escaneo = escaneo;
        self
    }

    /// Configura la base propia de firmas ClamAV (`--database=<carpeta>`).
    #[must_use]
    pub fn con_firmas(mut self, firmas: &crate::firmas::Firmas) -> Self {
        self.escaneo = self.escaneo.con_firmas(firmas);
        self
    }

    /// Marca el análisis sin ClamAV (p. ej. macOS `< 14.8`), conservando YARA y el motivo exacto.
    #[must_use]
    pub fn sin_clamscan(mut self, motivo: impl Into<String>) -> Self {
        self.escaneo = self.escaneo.sin_clamscan(motivo);
        self
    }

    /// Con qué se abren las imágenes de disco, si se tiene.
    #[must_use]
    pub fn con_7zz(mut self, siete_zip: Option<PathBuf>) -> Self {
        if let Some(siete_zip) = siete_zip {
            self.escaneo = self.escaneo.con_7zz(siete_zip);
        }
        self
    }

    /// Para repasar algo que nadie espera: usa lo que sobra del Mac y cede el turno a lo demás.
    #[must_use]
    pub fn de_fondo(mut self) -> Self {
        self.escaneo = self.escaneo.de_fondo();
        self
    }

    /// Para volver a mirar lo que se miró en ese momento: lo que entonces se dio por limpio se mira de verdad, aunque se
    /// recuerde. El malware se sigue recordando.
    #[must_use]
    pub fn sin_lo_limpio_de(mut self, entonces: Option<u64>) -> Self {
        self.olvida_hasta = entonces;
        self
    }

    /// Carga ya las firmas del antivirus: algo está a punto de llegar. No espera a que acaben de cargarse.
    pub fn preparar(&self) {
        self.escaneo.preparar();
    }

    /// Directorio de cuarentena (staging fuera de la biblioteca).
    #[must_use]
    pub fn cuarentena(&self) -> &Cuarentena {
        &self.cuarentena
    }

    /// Almacén de persistencia (descargas, veredictos y caché de veredictos).
    #[must_use]
    pub fn store(&self) -> &Store {
        &self.store
    }

    /// Acceso al escáner local para lotes en `verificacion`.
    pub(crate) fn escaneo(&self) -> &EscaneoLocal {
        &self.escaneo
    }

    /// Verifica `archivo` antes de instalarlo: hash → caché → scan local → decisión. Con
    /// `infohash` persiste el veredicto en el store; con `propuesta` aplica el triaje del modelo
    /// (solo escala).
    pub async fn verificar(
        &self,
        archivo: &Path,
        infohash: Option<&str>,
        propuesta: Option<Propuesta>,
    ) -> Result<Reporte> {
        let nombre = PathBuf::from(archivo.file_name().unwrap_or_default());
        let foto = Instantanea::tomar(archivo)?;
        let reporte = self
            .mirar(
                &Mirada {
                    foto: &foto,
                    nombre: &nombre,
                    juntas: None,
                },
                propuesta,
                None,
            )
            .await?;
        if let Some(infohash) = infohash {
            let nombre = archivo.file_name().map_or_else(
                || "cuarentena".to_owned(),
                |nombre| nombre.to_string_lossy().into_owned(),
            );
            self.store
                .alta_veredicto(&reporte.apunte(infohash, nombre))?;
        }
        Ok(reporte)
    }

    /// Lo que se sabe de unos bytes de otra vez, si sigue valiendo.
    pub(crate) fn sabido(&self, que: &Mirada<'_>) -> Result<Option<VeredictoCacheado>> {
        let reciente = |c: &VeredictoCacheado| {
            let creado = u64::try_from(c.creado).unwrap_or(0);
            self.olvida_hasta.is_none_or(|hasta| creado > hasta)
        };
        let vale = |c: &VeredictoCacheado| {
            c.veredicto != VeredictoMalware::Limpio
                || reciente(c)
                    && (c.reglas >= REGLAS || limpio_de_antes_vale(que.ruta(), que.nombre))
        };
        Ok(self.store.leer_cache(que.huella())?.filter(vale))
    }

    /// Lo que hace [`Self::verificar`] sin apuntarlo a ninguna descarga, con lo que ya se haya mirado en un
    /// lote, si se miró. Lo que se dice es de los bytes de su foto: si en su sitio hay ya otra cosa, de esa no
    /// se sabe nada, y no se guarda nada.
    pub(crate) async fn mirar(
        &self,
        que: &Mirada<'_>,
        propuesta: Option<Propuesta>,
        previo: Option<Previo>,
    ) -> Result<Reporte> {
        let archivo = que.ruta();
        let sha256 = que.huella().to_owned();
        let tipo = TipoArchivo::de(archivo);

        // Lo que depende del nombre va antes que la caché, que solo sabe del contenido: el mismo programa
        // es limpio con su nombre y un engaño con el de un vídeo.
        let aspecto = crate::disfraz::mirar(archivo, que.nombre)?;
        // De un vídeo raro no se duda que sea un virus: se duda que sea un vídeo.
        let anomalia = tipo == TipoArchivo::Media && aspecto.aviso.is_some();
        let mut notas: Vec<String> = aspecto
            .disfraz
            .iter()
            .chain(&aspecto.aviso)
            .cloned()
            .collect();
        let mut por_que = notas.clone();

        // 1) Caché de veredictos keyed por SHA-256 (hit = cero llamadas).
        if aspecto.disfraz.is_none()
            && !aspecto.cerrado
            && let Some(cache) = self.sabido(que)?
        {
            let avisa = aspecto.aviso.is_some();
            let malware = cache.veredicto == VeredictoMalware::Malware;
            let veredicto = if avisa && !anomalia && !malware {
                VeredictoMalware::Desconocido
            } else {
                cache.veredicto
            };
            if malware {
                por_que = vec!["El antivirus ya lo conocía de otra vez".to_owned()];
            }
            let reporte = Reporte {
                archivo: que.foto.original().to_owned(),
                sha256,
                tipo,
                veredicto,
                decision: decidir(veredicto, tipo, propuesta, anomalia, avisa),
                fuentes: cache.fuentes,
                notas,
                por_que,
                parcial: false,
            };
            return Ok(if malware || que.sigue() {
                reporte
            } else {
                reporte.de_otro()
            });
        }

        // 2) Scan local (siempre: miembros de contenedor o archivo entero).
        let por_dentro = self.escaneo.por_dentro(archivo);
        let escaneo = match previo {
            Some(Previo::PorDentro(escaneo)) => escaneo,
            Some(Previo::Clamscan(estado)) => {
                self.escaneo.escanear_con_clamscan(archivo, Some(estado))?
            }
            None if por_dentro => self.escaneo.escanear_miembros(archivo)?,
            None => self.escaneo.escanear_con_clamscan(archivo, None)?,
        };
        let mut fuentes = escaneo.motores;
        if tipo == TipoArchivo::Modelo {
            // Lo que haría al abrirse ya se ha leído, con su aspecto.
            fuentes.push(crate::pesos::MOTOR.to_owned());
        }
        notas.extend(escaneo.notas);
        let parcial = escaneo.parcial || aspecto.cerrado;
        if !escaneo.indicios.is_empty() {
            notas.push(format!("indicios locales: {}", escaneo.indicios.join(", ")));
        }

        // Los indicios de texto suelto («bait») o cabecera PE en tipos que no son ejecutables
        // dejan el archivo como dudoso (nunca limpio ni malware por sí solos). En un ejecutable
        // real (.exe, .dll, …), la cabecera PE es esperada y su riesgo ya se refleja en alto_riesgo; y
        // dentro de un comprimido, de los disfrazados ya se ha encargado `disfraz.rs`.
        let mut indicio_sospechoso = aspecto.aviso.is_some() && !anomalia;
        for regla in &escaneo.indicios {
            let dice = match regla.as_str() {
                "CabeceraEjecutablePE" if por_dentro || tipo == TipoArchivo::Instalador => continue,
                "CabeceraEjecutablePE" => "Es un programa de Windows y su nombre no lo dice",
                "BaitDeTorrent" => "Trae una nota de las que acompañan a las descargas falsas",
                _ => "Coincide con una regla de las que señalan cosas sospechosas",
            };
            indicio_sospechoso = true;
            por_que.push(dice.to_owned());
        }
        // Lo que se ha visto dentro y conviene saber antes de abrirlo.
        indicio_sospechoso |= !escaneo.parcial && !escaneo.por_que.is_empty();
        if aspecto.cerrado {
            por_que.push(crate::escaneo_local::NOTA_CLAVE.to_owned());
        }
        por_que.extend(escaneo.por_que);

        let disfrazado = aspecto.disfraz.is_some() || !escaneo.disfrazados.is_empty();
        let veredicto = if disfrazado || !escaneo.detecta.is_empty() {
            VeredictoMalware::Malware
        } else if indicio_sospechoso || !escaneo.clamscan_disponible || parcial {
            VeredictoMalware::Desconocido
        } else {
            VeredictoMalware::Limpio
        };
        // Nuestra regla de los modelos no es un virus de la lista, y lo leído por dentro dice más que su nombre.
        let (nuestras, firmas): (Vec<String>, Vec<String>) = escaneo
            .detecta
            .into_iter()
            .partition(|d| d == crate::escaneo_local::REGLA_DE_MODELOS);
        if !firmas.is_empty() {
            por_que = vec![format!(
                "El antivirus lo reconoce: {}",
                nombres_de_firmas(&firmas)
            )];
        } else if disfrazado {
            por_que = aspecto
                .disfraz
                .into_iter()
                .chain(escaneo.disfrazados)
                .collect();
        } else if !nuestras.is_empty() {
            por_que = vec!["Al abrirlo ejecutaría órdenes en tu Mac".to_owned()];
        }
        por_que.dedup();

        // 3) Política por tipo y caché de veredictos.
        let forzar_dudoso = indicio_sospechoso || ((por_dentro || aspecto.cerrado) && parcial);
        let decision = decidir(veredicto, tipo, propuesta, anomalia, forzar_dudoso);

        // Solo se sella en caché lo que merece 30 días de silencio:
        // - Malware por motor (no por un disfraz, para no marcar como malware un ejecutable
        //   legítimo con el mismo hash).
        // - Limpio solo si ningún motor local falló/faltó y no hubo indicios ni anomalía.
        let motores_ok = !parcial && escaneo.clamscan_disponible;
        let malware_por_firma = !(firmas.is_empty() && nuestras.is_empty());
        let sella = (veredicto == VeredictoMalware::Malware && malware_por_firma)
            || (veredicto == VeredictoMalware::Limpio
                && motores_ok
                && !indicio_sospechoso
                && !anomalia);
        // De lo malo no se duda: si era un virus, lo que haya ahora se aparta igual.
        let sigue = que.sigue();
        if sella && sigue {
            self.store.guardar_en_cache(&sha256, veredicto, &fuentes)?;
        }
        let reporte = Reporte {
            archivo: que.foto.original().to_owned(),
            sha256,
            tipo,
            veredicto,
            decision,
            fuentes,
            notas,
            por_que,
            parcial,
        };
        Ok(if sigue || veredicto == VeredictoMalware::Malware {
            reporte
        } else {
            reporte.de_otro()
        })
    }
}

/// ¿Sigue valiendo un «limpio» de antes de las reglas de ahora? Solo si lo que añaden no ve nada: ni es de lo
/// que se abre por dentro, ni se hace pasar por otra cosa, ni hay que avisar de él. Se mira en un momento, sin
/// leerlo entero. `nombre` lleva delante la carpeta de su descarga.
pub(crate) fn limpio_de_antes_vale(archivo: &Path, nombre: &Path) -> bool {
    !crate::escaneo_local::lo_ve_distinto(archivo)
        && crate::disfraz::mirar(archivo, nombre).is_ok_and(|a| a == Aspecto::default())
}

/// Las firmas que han saltado, sin lo que añade `clamscan` y sin repetir.
fn nombres_de_firmas(detecta: &[String]) -> String {
    let mut nombres: Vec<&str> = detecta
        .iter()
        .map(|d| d.trim_end_matches(" FOUND").trim_end_matches(".UNOFFICIAL"))
        .collect();
    nombres.sort_unstable();
    nombres.dedup();
    nombres.truncate(3);
    nombres.join(", ")
}

/// Lo que ya se sabe de un archivo por haberlo mirado con otros.
pub(crate) enum Previo {
    /// Lo que dijo `clamscan` de él.
    Clamscan(EstadoClamscan),
    /// Todo lo que lleva dentro.
    PorDentro(ReporteEscaneo),
}

/// Un archivo que hay que mirar.
pub(crate) struct Mirada<'a> {
    /// Cómo es, y dónde está.
    pub foto: &'a Instantanea,
    /// Cómo se llama en su descarga, con sus carpetas: un programa de Mac es una carpeta.
    pub nombre: &'a Path,
    /// Si es el primero de los trozos de un comprimido, con los demás: lo que se diga es de todos.
    pub juntas: Option<&'a Juntas<'a>>,
}

impl Mirada<'_> {
    fn ruta(&self) -> &Path {
        self.juntas.map_or_else(|| self.foto.ruta(), Juntas::ruta)
    }

    fn huella(&self) -> &str {
        self.juntas
            .map_or_else(|| self.foto.sha256(), Juntas::huella)
    }

    fn sigue(&self) -> bool {
        self.juntas
            .map_or_else(|| self.foto.sigue(), Juntas::siguen)
    }
}

/// Propuesta de triaje del modelo (brain, qwen4): el modelo propone, el gate decide. Solo escala.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Propuesta {
    /// El modelo propone permitir (no degrada un veredicto ni un PedirMasScan).
    Permitir,
    /// El modelo pide más escaneo/triaje antes de instalar.
    Escalar,
    /// El modelo propone cuarentenar (fuente skinada + bait, falso negativo en media).
    Cuarentena,
}

/// Decisión del gate sobre un archivo verificado.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Decision {
    /// Veredicto limpio y scan local ok: instalar.
    Instalar,
    /// Desconocido + alto riesgo (indicio, contenedor parcial o anomalía estructural): pedir más
    /// scan o confirmar.
    PedirMasScan,
    /// Malware match (o vídeo disfrazado / propuesta de cuarentena): cuarentena + reporte.
    Cuarentena,
}

/// Reporte de verificación de un archivo (lo que consume el triaje del modelo y la UI).
#[derive(Clone, Debug, PartialEq)]
pub struct Reporte {
    /// Archivo verificado.
    pub archivo: PathBuf,
    /// SHA-256 del contenido (clave de la caché de veredictos).
    pub sha256: String,
    /// Tipo de archivo según la política.
    pub tipo: TipoArchivo,
    /// Veredicto final del análisis local.
    pub veredicto: VeredictoMalware,
    /// Decisión del gate (la propuesta del modelo solo escala).
    pub decision: Decision,
    /// Motores que contribuyeron (`yara`, `clamscan`, …).
    pub fuentes: Vec<String>,
    /// Notas (anomalía estructural, indicios, clamscan ausente…).
    pub notas: Vec<String>,
    /// Por qué se aparta o no se da por bueno, para la persona. Vacío si no hay nada que decir.
    pub por_que: Vec<String>,
    /// `true` si algún motor faltó, falló o no pudo analizar el archivo entero.
    pub parcial: bool,
}

/// Lo que se dice de un archivo que ya no es el que se miró.
const HA_CAMBIADO: &str = "Ha cambiado mientras se miraba: repite el análisis";

impl Reporte {
    /// En su sitio hay ya otra cosa, y de esa no se sabe nada.
    fn de_otro(self) -> Self {
        Self {
            veredicto: VeredictoMalware::Desconocido,
            decision: Decision::PedirMasScan,
            notas: vec![HA_CAMBIADO.to_owned()],
            por_que: vec![HA_CAMBIADO.to_owned()],
            parcial: true,
            ..self
        }
    }

    /// Salió limpio sin compararlo con la lista de virus: es demasiado grande para el antivirus.
    pub(crate) fn sin_lista(&self) -> bool {
        self.veredicto == VeredictoMalware::Limpio && !self.fuentes.iter().any(|f| f == "clamscan")
    }

    /// Lo que consta de este archivo en la descarga `infohash`.
    pub(crate) fn apunte(&self, infohash: &str, archivo: String) -> Veredicto {
        Veredicto {
            infohash: infohash.to_owned(),
            archivo,
            resultado: self.veredicto,
            escaner: self.fuentes.join(","),
        }
    }
}

/// Aplica una propuesta del modelo sobre una decisión ya tomada: solo puede subir la cautela,
/// jamás bajarla (`Permitir` no quita avisos ni abre nada).
#[must_use]
pub fn escalar(base: Decision, propuesta: Propuesta) -> Decision {
    match propuesta {
        // El modelo propone, el gate decide: la propuesta solo escala, nunca degrada.
        Propuesta::Cuarentena => Decision::Cuarentena,
        Propuesta::Escalar if base == Decision::Instalar => Decision::PedirMasScan,
        _ => base,
    }
}

/// Decisión base por veredicto/tipo/anomalía/indicio, escalada (solo arriba) por la propuesta del
/// modelo.
fn decidir(
    veredicto: VeredictoMalware,
    tipo: TipoArchivo,
    propuesta: Option<Propuesta>,
    anomalia: bool,
    indicio: bool,
) -> Decision {
    let base = match veredicto {
        VeredictoMalware::Malware => Decision::Cuarentena,
        VeredictoMalware::Desconocido if tipo.alto_riesgo() || indicio => Decision::PedirMasScan,
        // Anomalía estructural de media o indicio: revisión aunque otro motor no viera malware.
        _ if anomalia || indicio => Decision::PedirMasScan,
        // Limpio, o Desconocido de riesgo normal (hash-vs-manifiesto, medio sin anomalía).
        _ => Decision::Instalar,
    };
    propuesta.map_or(base, |p| escalar(base, p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn gate_exe_cacheado_no_exime_video_disfrazado() {
        use std::os::unix::fs::PermissionsExt;
        let base =
            std::env::temp_dir().join(format!("undaload-gate-bypass-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("base");
        let bin = base.join("clam-0");
        std::fs::write(&bin, "#!/bin/sh\necho \"$1: OK\"\nexit 0\n").expect("write");
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).expect("chmod");

        let mut pe = vec![0u8; 0x90];
        pe[0..4].copy_from_slice(&[0x4D, 0x5A, 0x90, 0x00]);
        pe[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        let exe = base.join("herramienta.exe");
        let mkv = base.join("pelicula.mkv");
        std::fs::write(&exe, &pe).expect("exe");
        std::fs::write(&mkv, &pe).expect("mkv");

        let escaneo = EscaneoLocal::nuevo().con_clamscan(
            crate::escaneo_local::EscaneoClamscan::nueva(bin.to_str().expect("utf8")).sin_caja(),
        );
        let store = Store::en_memoria().expect("store");
        let gate = Gate::nueva(store.clone(), base.join("cuarentena")).con_escaneo(escaneo);
        let r_exe = gate.verificar(&exe, None, None).await.expect("exe");
        assert_eq!(r_exe.veredicto, VeredictoMalware::Limpio);
        assert!(store.leer_cache(&r_exe.sha256).expect("cache").is_some());

        let r_mkv = gate.verificar(&mkv, None, None).await.expect("mkv");
        assert_eq!(r_mkv.veredicto, VeredictoMalware::Malware);
        assert_eq!(r_mkv.decision, Decision::Cuarentena);
        std::fs::remove_dir_all(&base).expect("teardown");
    }

    /// Lo que haría un modelo al abrirse se lee en el clon, suelto o dentro de un comprimido, y se dice.
    #[tokio::test]
    async fn de_un_modelo_se_lee_lo_que_haria_y_se_dice() {
        use std::io::Write as _;
        use std::os::unix::fs::PermissionsExt;
        const MALO: &[u8] = b"\x80\x02cposix\nsystem\n(X\x02\x00\x00\x00lstR.";
        let base =
            std::env::temp_dir().join(format!("undaload-gate-modelos-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("base");
        let bin = base.join("clam-0");
        std::fs::write(&bin, "#!/bin/sh\nexit 0\n").expect("escribir");
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).expect("permiso");
        let escaneo = EscaneoLocal::nuevo().con_clamscan(
            crate::escaneo_local::EscaneoClamscan::nueva(bin.to_str().expect("utf8")).sin_caja(),
        );
        let store = Store::en_memoria().expect("store");
        let gate = Gate::nueva(store.clone(), base.join("cuarentena")).con_escaneo(escaneo);

        std::fs::write(base.join("malo.pt"), MALO).expect("escribir");
        let comprimido = std::fs::File::create(base.join("junto.zip")).expect("crear");
        let mut zip = zip::ZipWriter::new(comprimido);
        zip.start_file("pesos/malo.pt", zip::write::SimpleFileOptions::default())
            .and_then(|()| Ok(zip.write_all(MALO)?))
            .and_then(|()| zip.finish())
            .expect("zip");
        for nombre in ["malo.pt", "junto.zip"] {
            let r = gate.verificar(&base.join(nombre), None, None).await;
            let r = r.expect(nombre);
            assert_eq!(r.decision, Decision::Cuarentena, "{nombre}: {r:?}");
            let dicho = r.por_que.join(" ");
            assert!(dicho.contains("ejecutaría otra cosa"), "{nombre}: {dicho}");
        }

        std::fs::write(base.join("raro.gguf"), b"no soy un modelo").expect("escribir");
        let r = gate.verificar(&base.join("raro.gguf"), None, None).await;
        let r = r.expect("raro");
        assert_eq!(r.decision, Decision::PedirMasScan);
        assert_eq!(r.por_que, ["Por dentro no es un modelo GGUF"]);
        assert!(store.leer_cache(&r.sha256).expect("caché").is_none());

        std::fs::write(base.join("bueno.gguf"), b"GGUF\x03\0\0\0y lo demas").expect("escribir");
        let r = gate.verificar(&base.join("bueno.gguf"), None, None).await;
        let r = r.expect("bueno");
        assert_eq!((r.decision, &r.por_que[..]), (Decision::Instalar, &[][..]));
        assert!(r.fuentes.iter().any(|f| f == crate::pesos::MOTOR));
        std::fs::remove_dir_all(&base).expect("limpiar");
    }

    /// En un disco que no sabe clonar se mira el original: si lo cambian a medias, tampoco vale.
    #[tokio::test]
    async fn sin_clon_un_cambio_a_medias_tampoco_pasa_por_limpio() {
        let base =
            std::env::temp_dir().join(format!("undaload-gate-sin-clon-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("base");
        let archivo = base.join("nota.txt");
        let fecha =
            std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        let poner = |que: &str| {
            std::fs::write(&archivo, que).expect("escribir");
            let abierto = std::fs::File::options().write(true).open(&archivo);
            abierto.and_then(|f| f.set_modified(fecha)).expect("fecha");
        };
        let store = Store::en_memoria().expect("store");
        let gate = Gate::nueva(store.clone(), base.join("cuarentena"));
        let nombre = Path::new("nota.txt");
        for cambia in [true, false] {
            poner("hola");
            let foto = Instantanea::sin_clonar(&archivo).expect("foto");
            if cambia {
                poner("malo");
            }
            let que = Mirada {
                foto: &foto,
                nombre,
                juntas: None,
            };
            let previo = Some(Previo::Clamscan(EstadoClamscan::Limpio));
            let r = gate.mirar(&que, None, previo).await.expect("mirar");
            let sellado = store.leer_cache(foto.sha256()).expect("caché").is_some();
            assert_eq!(sellado, !cambia);
            assert_eq!(r.parcial, cambia, "{r:?}");
            assert_eq!(r.veredicto == VeredictoMalware::Limpio, !cambia);
        }
        // Ya en la caché, también se comprueba que siga siendo ese, aunque por su ficha no se note.
        for clona in [true, false] {
            poner("hola");
            let mut foto = if clona {
                Instantanea::tomar(&archivo)
            } else {
                Instantanea::sin_clonar(&archivo)
            }
            .expect("foto");
            poner("malo");
            if !clona {
                foto.como_en_exfat();
            }
            let que = Mirada {
                foto: &foto,
                nombre,
                juntas: None,
            };
            let r = gate.mirar(&que, None, None).await.expect("mirar");
            assert_eq!(r.veredicto, VeredictoMalware::Desconocido, "{clona}");
        }
        std::fs::remove_dir_all(&base).expect("teardown");
    }

    /// Tras actualizar, lo que se dio por limpio sigue siéndolo sin leerlo otra vez, menos lo que ahora se ve
    /// distinto: si no, al abrir la app no se podría ver ningún vídeo hasta repasarlos todos.
    #[tokio::test]
    async fn un_limpio_de_antes_vale_para_un_video_y_no_para_una_imagen_de_disco() {
        use std::os::unix::fs::PermissionsExt;
        let base = std::env::temp_dir().join(format!("undaload-gate-antes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("base");
        let (bin, veces) = (base.join("clamscan"), base.join("veces"));
        std::fs::write(
            &bin,
            format!("#!/bin/sh\necho x >> '{}'\nexit 0\n", veces.display()),
        )
        .expect("guion");
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        let base_de_datos = base.join("undaload.db");
        let mirado = |nombre: &str, datos: &[u8]| {
            let ruta = base.join(nombre);
            std::fs::write(&ruta, datos).expect("archivo");
            let sha = crate::hash::sha256_archivo(&ruta).expect("huella");
            (ruta, sha)
        };
        let (video, de_video) = mirado("película.mkv", b"\x1a\x45\xdf\xa3\x01\0\0\0");
        let (imagen, de_imagen) = mirado("programa.dmg", b"una imagen");
        let store = Store::abrir(&base_de_datos).expect("store");
        for sha in [&de_video, &de_imagen] {
            store
                .guardar_en_cache(sha, VeredictoMalware::Limpio, &["clamscan".to_owned()])
                .expect("caché");
        }
        drop(store);
        // Como la dejaba la versión anterior: sin la columna.
        rusqlite::Connection::open(&base_de_datos)
            .and_then(|db| {
                db.execute_batch(
                    "ALTER TABLE cache_veredictos DROP COLUMN reglas; PRAGMA user_version = 2;",
                )
            })
            .expect("de antes");
        let escaneo = EscaneoLocal::nuevo().con_clamscan(
            crate::escaneo_local::EscaneoClamscan::nueva(bin.to_str().expect("utf8")).sin_caja(),
        );
        let store = Store::abrir(&base_de_datos).expect("actualizada");
        let gate = Gate::nueva(store, base.join("cuarentena")).con_escaneo(escaneo);
        let r = gate.verificar(&video, None, None).await.expect("vídeo");
        assert!(r.veredicto == VeredictoMalware::Limpio && r.decision == Decision::Instalar);
        assert!(!veces.exists(), "un vídeo no se vuelve a mirar");
        let r = gate.verificar(&imagen, None, None).await.expect("imagen");
        assert!(veces.exists() && r.veredicto != VeredictoMalware::Limpio);
        std::fs::remove_dir_all(&base).expect("teardown");
    }

    #[tokio::test]
    async fn gate_scripts_y_macros_sin_clamscan_quedan_dudosos() {
        let base =
            std::env::temp_dir().join(format!("undaload-gate-riesgo-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("base");
        let escaneo = EscaneoLocal::nuevo().con_clamscan(
            crate::escaneo_local::EscaneoClamscan::nueva("undaload-no-existe-xyz"),
        );
        let store = Store::en_memoria().expect("store");
        let gate = Gate::nueva(store.clone(), base.join("cuarentena")).con_escaneo(escaneo);
        for nombre in ["a.ps1", "b.lnk", "c.command", "d.docm"] {
            let ruta = base.join(nombre);
            std::fs::write(&ruta, b"contenido").expect("write");
            let r = gate.verificar(&ruta, None, None).await.expect("verificar");
            assert_eq!(r.veredicto, VeredictoMalware::Desconocido, "{nombre}");
            assert_eq!(r.decision, Decision::PedirMasScan, "{nombre}");
            assert!(store.leer_cache(&r.sha256).expect("cache").is_none());
        }
        std::fs::remove_dir_all(&base).expect("teardown");
    }

    #[tokio::test]
    async fn gate_clamscan_error_2_no_da_limpio_ni_cachea() {
        use std::os::unix::fs::PermissionsExt;
        let base = std::env::temp_dir().join(format!("undaload-gate-clam2-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("base");
        let bin = base.join("clam-2");
        std::fs::write(&bin, "#!/bin/sh\nexit 2\n").expect("write");
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        let archivo = base.join("instalador.exe");
        std::fs::write(&archivo, b"contenido").expect("write");

        let escaneo = EscaneoLocal::nuevo().con_clamscan(
            crate::escaneo_local::EscaneoClamscan::nueva(bin.to_str().expect("utf8")).sin_caja(),
        );
        let store = Store::en_memoria().expect("store");
        let gate = Gate::nueva(store.clone(), base.join("cuarentena")).con_escaneo(escaneo);
        let reporte = gate
            .verificar(&archivo, None, None)
            .await
            .expect("verificar");
        assert_eq!(reporte.veredicto, VeredictoMalware::Desconocido);
        assert_eq!(reporte.decision, Decision::PedirMasScan);
        assert!(reporte.parcial);
        assert!(
            store.leer_cache(&reporte.sha256).expect("cache").is_none(),
            "no debe cachear un limpio cuando clamscan salió con código 2"
        );
        std::fs::remove_dir_all(&base).expect("teardown");
    }

    #[tokio::test]
    async fn gate_video_disfrazado_se_pone_en_cuarentena() {
        let base = std::env::temp_dir().join(format!("undaload-gate-video-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("base");
        // Vídeo con cabecera PE real.
        let falso_mkv = base.join("pelicula.mkv");
        let mut pe = vec![0u8; 0x90];
        pe[0..4].copy_from_slice(&[0x4D, 0x5A, 0x90, 0x00]);
        pe[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        std::fs::write(&falso_mkv, &pe).expect("write");
        // Doble extensión.
        let doble = base.join("serie.mp4.exe");
        std::fs::write(&doble, b"no importa").expect("write");

        let escaneo = EscaneoLocal::nuevo().con_clamscan(
            crate::escaneo_local::EscaneoClamscan::nueva("undaload-no-existe-xyz"),
        );
        let gate = Gate::nueva(Store::en_memoria().expect("store"), base.join("cuarentena"))
            .con_escaneo(escaneo);
        let r1 = gate.verificar(&falso_mkv, None, None).await.expect("r1");
        assert_eq!(r1.veredicto, VeredictoMalware::Malware);
        assert_eq!(r1.decision, Decision::Cuarentena);
        let r2 = gate.verificar(&doble, None, None).await.expect("r2");
        assert_eq!(r2.veredicto, VeredictoMalware::Malware);
        assert_eq!(r2.decision, Decision::Cuarentena);
        std::fs::remove_dir_all(&base).expect("teardown");
    }

    #[tokio::test]
    async fn gate_bait_es_dudoso_no_malware() {
        let base = std::env::temp_dir().join(format!("undaload-gate-bait-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("base");
        let nota = base.join("leeme.txt");
        std::fs::write(&nota, b"bait: este torrent no trae lo que dice").expect("write");
        let escaneo = EscaneoLocal::nuevo().con_clamscan(
            crate::escaneo_local::EscaneoClamscan::nueva("undaload-no-existe-xyz"),
        );
        let gate = Gate::nueva(Store::en_memoria().expect("store"), base.join("cuarentena"))
            .con_escaneo(escaneo);
        let r = gate.verificar(&nota, None, None).await.expect("verificar");
        assert_ne!(r.veredicto, VeredictoMalware::Malware);
        assert_eq!(r.decision, Decision::PedirMasScan);
        std::fs::remove_dir_all(&base).expect("teardown");
    }

    #[test]
    fn decidir_matriz_de_veredicto_tipo_y_propuesta() {
        let instalar = TipoArchivo::Media;
        // Malware → cuarentena siempre.
        assert_eq!(
            decidir(VeredictoMalware::Malware, instalar, None, false, false),
            Decision::Cuarentena
        );
        // Desconocido + alto riesgo → pedir más scan.
        assert_eq!(
            decidir(
                VeredictoMalware::Desconocido,
                TipoArchivo::Instalador,
                None,
                false,
                false
            ),
            Decision::PedirMasScan
        );
        // Desconocido + indicio → pedir más scan.
        assert_eq!(
            decidir(
                VeredictoMalware::Desconocido,
                TipoArchivo::Documento,
                None,
                false,
                true
            ),
            Decision::PedirMasScan
        );
        // Desconocido + riesgo normal → instalar.
        assert_eq!(
            decidir(
                VeredictoMalware::Desconocido,
                TipoArchivo::Media,
                None,
                false,
                false
            ),
            Decision::Instalar
        );
        // Anomalía estructural de media → revisión aunque el veredicto sea limpio.
        assert_eq!(
            decidir(
                VeredictoMalware::Limpio,
                TipoArchivo::Media,
                None,
                true,
                false
            ),
            Decision::PedirMasScan
        );
        // Limpio → instalar.
        assert_eq!(
            decidir(
                VeredictoMalware::Limpio,
                TipoArchivo::Documento,
                None,
                false,
                false
            ),
            Decision::Instalar
        );
        // La propuesta solo escala.
        assert_eq!(
            decidir(
                VeredictoMalware::Limpio,
                TipoArchivo::Documento,
                Some(Propuesta::Cuarentena),
                false,
                false
            ),
            Decision::Cuarentena
        );
        assert_eq!(
            decidir(
                VeredictoMalware::Limpio,
                TipoArchivo::Documento,
                Some(Propuesta::Escalar),
                false,
                false
            ),
            Decision::PedirMasScan
        );
        assert_eq!(
            decidir(
                VeredictoMalware::Malware,
                TipoArchivo::Documento,
                Some(Propuesta::Permitir),
                false,
                false
            ),
            Decision::Cuarentena
        );
        assert_eq!(
            decidir(
                VeredictoMalware::Desconocido,
                TipoArchivo::Instalador,
                Some(Propuesta::Permitir),
                false,
                false
            ),
            Decision::PedirMasScan
        );
    }

    #[test]
    fn escalar_solo_sube_la_cautela() {
        assert_eq!(
            escalar(Decision::Instalar, Propuesta::Permitir),
            Decision::Instalar
        );
        assert_eq!(
            escalar(Decision::PedirMasScan, Propuesta::Permitir),
            Decision::PedirMasScan
        );
        assert_eq!(
            escalar(Decision::Cuarentena, Propuesta::Permitir),
            Decision::Cuarentena
        );
        assert_eq!(
            escalar(Decision::Instalar, Propuesta::Escalar),
            Decision::PedirMasScan
        );
        assert_eq!(
            escalar(Decision::PedirMasScan, Propuesta::Escalar),
            Decision::PedirMasScan
        );
        assert_eq!(
            escalar(Decision::Cuarentena, Propuesta::Escalar),
            Decision::Cuarentena
        );
        assert_eq!(
            escalar(Decision::Instalar, Propuesta::Cuarentena),
            Decision::Cuarentena
        );
        assert_eq!(
            escalar(Decision::PedirMasScan, Propuesta::Cuarentena),
            Decision::Cuarentena
        );
        assert_eq!(
            escalar(Decision::Cuarentena, Propuesta::Cuarentena),
            Decision::Cuarentena
        );
    }
}
