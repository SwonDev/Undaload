use std::sync::atomic::AtomicUsize;

use tokio::net::TcpListener;

use super::*;
use crate::directa::pruebas::{dir_temporal, esperar_estado, leer_peticion_http};

const TOTAL: usize = 1_000_000;
const ETAG: &str = "\"v1\"";
const FECHA: &str = "Mon, 01 Jan 2024 00:00:00 GMT";

type Rango = Option<(usize, Option<usize>)>;

/// Lo que contesta el servidor de una prueba.
#[derive(Clone)]
struct Respuesta {
    estado: &'static str,
    cabeceras: String,
    cuerpo: Vec<u8>,
    /// Corta la conexión tras estos bytes del cuerpo.
    corte: Option<usize>,
}

fn texto(estado: &'static str, tipo: &str, cuerpo: &str) -> Respuesta {
    Respuesta {
        estado,
        cabeceras: format!("Content-Type: {tipo}\r\n"),
        cuerpo: cuerpo.as_bytes().to_vec(),
        corte: None,
    }
}

/// Un servidor que admite rangos.
fn archivo(datos: &[u8], rango: Rango, validador: &str) -> Respuesta {
    let mut r = Respuesta {
        estado: "200 OK",
        cabeceras: format!(
            "Content-Type: application/octet-stream\r\nAccept-Ranges: bytes\r\n{validador}\r\n"
        ),
        cuerpo: datos.to_vec(),
        corte: None,
    };
    if let Some((inicio, fin)) = rango {
        if inicio >= datos.len() {
            r.estado = "416 Range Not Satisfiable";
            r.cuerpo.clear();
            return r;
        }
        let fin = fin.unwrap_or(datos.len() - 1).min(datos.len() - 1);
        r.estado = "206 Partial Content";
        r.cabeceras += &format!("Content-Range: bytes {inicio}-{fin}/{}\r\n", datos.len());
        r.cuerpo = datos[inicio..=fin].to_vec();
    }
    r
}

/// Servidor en este equipo. Devuelve su dirección y las peticiones que recibe (`ruta desde`).
async fn servir(
    contestar: impl Fn(&str, Rango) -> Respuesta + Send + Sync + 'static,
) -> (String, Arc<Mutex<Vec<(String, Rango)>>>) {
    let escucha = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let base = format!("http://{}", escucha.local_addr().expect("addr"));
    let pedidas = Arc::new(Mutex::new(Vec::new()));
    let (apuntar, contestar) = (Arc::clone(&pedidas), Arc::new(contestar));
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = escucha.accept().await {
            let (apuntar, contestar) = (Arc::clone(&apuntar), Arc::clone(&contestar));
            tokio::spawn(async move {
                let peticion = leer_peticion_http(&mut sock).await;
                let ruta = peticion.split(' ').nth(1).unwrap_or("/").to_owned();
                let rango = peticion.lines().find_map(|l| {
                    let (clave, valor) = l.split_once(':')?;
                    let valor = clave.eq_ignore_ascii_case("range").then(|| valor.trim())?;
                    let (inicio, fin) = valor.strip_prefix("bytes=")?.split_once('-')?;
                    Some((inicio.parse().ok()?, fin.parse().ok()))
                });
                let r = contestar(&ruta, rango);
                bloquear(&apuntar).push((ruta, rango));
                let cabecera = format!(
                    "HTTP/1.1 {}\r\n{}Content-Length: {}\r\nConnection: close\r\n\r\n",
                    r.estado,
                    r.cabeceras,
                    r.cuerpo.len()
                );
                let _ = sock.write_all(cabecera.as_bytes()).await;
                let hasta = r.corte.unwrap_or(r.cuerpo.len()).min(r.cuerpo.len());
                let _ = sock.write_all(&r.cuerpo[..hasta]).await;
            });
        }
    });
    (base, pedidas)
}

fn datos() -> Vec<u8> {
    (0..TOTAL as u64)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 11) as u8)
        .collect()
}

fn etag() -> String {
    format!("ETag: {ETAG}")
}

/// Una descarga a medias, escrita en el disco como la dejaría la app.
struct AMedias {
    estado: PathBuf,
    destino: PathBuf,
    id: String,
    en_disco: Vec<u8>,
}

impl AMedias {
    fn nueva(url: &str, por_partes: bool, cambios: Value) -> Self {
        let (estado, destino) = (dir_temporal("relevo"), dir_temporal("relevo-dest"));
        let datos = datos();
        let (en_disco, partes) = if por_partes {
            let mut partes = dividir_en_partes(TOTAL as u64, MAX_PARTES);
            let mut disco = vec![0; TOTAL];
            for (parte, bajado) in partes.iter_mut().zip([250_000, 100_000, 0, 70_000]) {
                parte.descargado = bajado;
                parte.terminada = bajado == parte.longitud();
                let (desde, hasta) = (parte.inicio as usize, parte.siguiente_byte() as usize);
                disco[desde..hasta].copy_from_slice(&datos[desde..hasta]);
            }
            (disco, partes)
        } else {
            (datos[..700_000].to_vec(), Vec::new())
        };
        let ruta_final = destino.join("disco.iso");
        std::fs::write(ruta_parcial_de(&ruta_final), &en_disco).expect("parcial");
        let id = id_para_url(url);
        let mut entrada = json!({
            "id": id,
            "url": url,
            "nombre": "disco.iso",
            "carpeta": destino,
            "ruta_final": ruta_final,
            "estado": "pausada",
            "tamano": TOTAL,
            "descargado": 700_000,
            "etag": ETAG,
            "partes": partes.iter().map(ParteDirecta::a_json).collect::<Vec<_>>(),
        });
        for (clave, valor) in cambios.as_object().into_iter().flatten() {
            entrada[clave] = valor.clone();
        }
        let lista =
            serde_json::to_vec(&json!({ "version": 1, "descargas": [entrada] })).expect("json");
        std::fs::write(estado.join(ARCHIVO_ESTADO), lista).expect("estado");
        Self {
            estado,
            destino,
            id,
            en_disco,
        }
    }

    fn abrir(&self) -> Directas {
        Directas::nueva_para_pruebas(&self.estado)
    }

    fn parcial(&self) -> Vec<u8> {
        std::fs::read(ruta_parcial_de(&self.destino.join("disco.iso"))).expect("parcial")
    }

    #[track_caller]
    fn sigue_intacto(&self, caso: &str) {
        assert!(
            self.parcial() == self.en_disco,
            "{caso}: se ha tocado lo bajado"
        );
    }

    async fn completa(&self, d: &Directas) {
        let t = esperar_estado(d, &self.id, EstadoDescarga::Completada).await;
        assert!(std::fs::read(t.ruta.expect("ruta")).expect("leer") == datos());
        assert_eq!(t.nombre, "disco.iso");
    }
}

impl Drop for AMedias {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.estado);
        let _ = std::fs::remove_dir_all(&self.destino);
    }
}

fn url_guardada(caso: &AMedias) -> String {
    let lista = std::fs::read_to_string(caso.estado.join(ARCHIVO_ESTADO)).expect("estado");
    let lista: Value = serde_json::from_str(&lista).expect("json");
    let entradas = lista["descargas"].as_array().cloned().unwrap_or_default();
    let suya = entradas.iter().find(|e| e["id"] == caso.id.as_str());
    suya.expect("entrada")["url"]
        .as_str()
        .expect("url")
        .to_owned()
}

#[test]
fn los_tramos_caen_dentro_de_lo_bajado_y_cubren_los_extremos() {
    for (desde, hasta, cuantos) in [
        (0, 1, 8),
        (0, TRAMO, 8),
        (10, 10 + 8 * TRAMO, 8),
        (10, 11 + 8 * TRAMO, 8),
        (7, 50 * TRAMO + 3, 3),
    ] {
        let tramos = elegir_tramos(desde, hasta, cuantos);
        assert!(tramos.len() as u64 <= cuantos);
        assert!(tramos.iter().any(|t| t.0 == desde));
        assert!(tramos.iter().any(|t| t.0 + t.1 == hasta));
        assert!(
            tramos
                .iter()
                .all(|t| t.0 >= desde && t.0 + t.1 <= hasta && t.1 > 0)
        );
    }
}

#[tokio::test]
async fn un_enlace_que_ya_no_vale_se_reconoce_a_la_primera_y_no_toca_lo_bajado() {
    let otro = vec![7; 5_000];
    const NO_DEJA: &str = "El servidor no deja descargar con ese enlace";
    const NO_ESTA: &str = "El archivo no está en ese enlace";
    let casos = [
        ("401", texto("401 Unauthorized", "text/plain", "no")),
        ("403", texto("403 Forbidden", "application/xml", "<Error/>")),
        ("404", texto("404 Not Found", "text/html", "no está")),
        ("410", texto("410 Gone", "text/plain", "")),
        (
            "página",
            texto("200 OK", "text/html; charset=utf-8", "<h1>Caducado</h1>"),
        ),
        (
            "aviso",
            texto("200 OK", "application/json", r#"{"error":"expired"}"#),
        ),
        ("otro archivo", archivo(&otro, None, "ETag: \"v2\"")),
    ];
    for (caso, respuesta) in casos {
        for por_partes in [false, true] {
            let r = respuesta.clone();
            let (base, pedidas) = servir(move |_, _| r.clone()).await;
            let medias = AMedias::nueva(&format!("{base}/disco.iso"), por_partes, json!({}));
            let d = medias.abrir();
            d.retomar(&medias.id).expect("retomar");
            esperar_estado(&d, &medias.id, EstadoDescarga::Error).await;
            let caso = format!("{caso}, por partes: {por_partes}");
            medias.sigue_intacto(&caso);
            assert!(d.perdido(&medias.id), "{caso}: {:?}", d.fallo(&medias.id));
            assert!(
                d.causa(&medias.id).is_none(),
                "{caso}: no debe reintentarse sola"
            );
            let motivo = d.fallo(&medias.id).expect("motivo");
            // Se dice lo que ha contestado, y no que haya caducado.
            let dice = match &caso[..3] {
                "401" | "403" => NO_DEJA,
                "404" | "410" => NO_ESTA,
                _ => "El enlace ya no vale",
            };
            assert!(motivo.starts_with(dice), "{caso}: {motivo}");
            assert!(bloquear(&pedidas).len() <= MAX_PARTES, "{caso}: insiste");
            // Al reabrir se sigue sabiendo.
            assert!(medias.abrir().perdido(&medias.id), "{caso}");
        }
    }
}

#[tokio::test]
async fn un_enlace_nuevo_al_mismo_archivo_sigue_desde_lo_bajado() {
    for (validador, cambios) in [
        (etag(), json!({})),
        (
            format!("ETag: W/\"otro\"\r\nLast-Modified: {FECHA}"),
            json!({ "last_modified": FECHA }),
        ),
    ] {
        for por_partes in [false, true] {
            let v = validador.clone();
            let (base, pedidas) = servir(move |ruta, rango| {
                if ruta.starts_with("/viejo") {
                    texto("403 Forbidden", "text/plain", "")
                } else {
                    archivo(&datos(), rango, &v)
                }
            })
            .await;
            let medias = AMedias::nueva(&format!("{base}/viejo"), por_partes, cambios.clone());
            let d = medias.abrir();
            d.retomar(&medias.id).expect("retomar");
            esperar_estado(&d, &medias.id, EstadoDescarga::Error).await;
            let nuevo = format!("{base}/nuevo?firma=2");
            assert_eq!(
                d.cambiar_enlace(&medias.id, &nuevo).await.expect("cambio"),
                Relevo::Sigue
            );
            medias.completa(&d).await;
            assert!(!d.perdido(&medias.id));
            assert_eq!(url_guardada(&medias), nuevo);
            let bajado: usize = bloquear(&pedidas)
                .iter()
                .filter(|(ruta, _)| ruta.starts_with("/nuevo"))
                .map(|(_, rango)| {
                    let (inicio, fin) = rango.expect("nunca se pide entero");
                    fin.map_or(TOTAL, |f| f + 1) - inicio
                })
                .sum();
            let comprobado = 12 * TRAMO as usize;
            assert!(
                bajado <= 580_000 + comprobado,
                "ha vuelto a bajar lo que tenía: {bajado}"
            );
        }
    }
}

#[tokio::test]
async fn sin_demostrar_que_es_el_mismo_no_se_cambia_nada() {
    fn sin_rangos(datos: &[u8]) -> Respuesta {
        archivo(datos, None, &etag())
    }
    type Caso = (&'static str, fn(Rango) -> Respuesta, &'static str);
    let casos: [Caso; 7] = [
        (
            "otro archivo que mide y dice lo mismo",
            |r| archivo(&vec![9; TOTAL], r, &etag()),
            OTROS_BYTES,
        ),
        (
            "cambia solo el final de lo bajado",
            |r| {
                let mut otro = datos();
                otro[699_999] ^= 1;
                otro[549_999] ^= 1;
                otro[349_999] ^= 1;
                archivo(&otro, r, &etag())
            },
            OTROS_BYTES,
        ),
        (
            "más corto",
            |r| archivo(&datos()[..900_000], r, &etag()),
            OTRO_TAMANO,
        ),
        (
            "miente en el tamaño",
            |r| {
                let mut res = archivo(&datos(), r, &etag());
                res.cabeceras = res.cabeceras.replace("/1000000", "/1000001");
                res
            },
            OTRO_TAMANO,
        ),
        ("sin rangos", |_| sin_rangos(&datos()), SIN_TRAMOS),
        (
            "otra versión",
            |r| archivo(&datos(), r, "ETag: \"v2\""),
            OTRA_VERSION,
        ),
        (
            "sin validador",
            |r| archivo(&datos(), r, "X-Nada: 1"),
            OTRA_VERSION,
        ),
    ];
    for (caso, contestar, motivo) in casos {
        for por_partes in [false, true] {
            let (base, _) = servir(move |_, rango| contestar(rango)).await;
            let medias = AMedias::nueva(&format!("{base}/viejo"), por_partes, json!({}));
            let d = medias.abrir();
            let fin = d.cambiar_enlace(&medias.id, &format!("{base}/nuevo")).await;
            let caso = format!("{caso}, por partes: {por_partes}");
            assert_eq!(
                fin.expect(&caso),
                Relevo::Distinto(motivo.to_owned()),
                "{caso}"
            );
            medias.sigue_intacto(&caso);
            assert_eq!(url_guardada(&medias), format!("{base}/viejo"), "{caso}");
            assert_eq!(
                d.transferencias()[0].estado,
                EstadoDescarga::Pausada,
                "{caso}"
            );
        }
    }
}

#[tokio::test]
async fn lo_que_no_es_un_archivo_se_rechaza_con_su_motivo() {
    let (base, _) = servir(|ruta, _| match ruta {
        "/pagina" => texto("200 OK", "text/html", "<a>Descargar</a>"),
        _ => texto("404 Not Found", "text/plain", ""),
    })
    .await;
    let medias = AMedias::nueva(&format!("{base}/viejo"), false, json!({}));
    let d = medias.abrir();
    let otra = d.agregar(&format!("{base}/otra.iso"), None, medias.destino.clone());
    esperar_estado(&d, &otra.expect("otra"), EstadoDescarga::Error).await;
    for (url, motivo) in [
        (format!("{base}/pagina"), "es de una página"),
        (format!("{base}/nada"), "tampoco vale (error 404)"),
        ("ftp://ejemplo.org/disco.iso".to_owned(), "no cifra"),
        (
            "http://192.168.1.1/disco.iso".to_owned(),
            "red local o privada",
        ),
    ] {
        let e = d.cambiar_enlace(&medias.id, &url).await.expect_err(&url);
        assert!(e.to_string().contains(motivo), "{url}: {e}");
        medias.sigue_intacto(&url);
    }
    // En la app ni siquiera se pregunta a este equipo.
    let produccion = Directas::nueva(&medias.estado);
    let local = produccion
        .cambiar_enlace(&medias.id, &format!("{base}/nuevo"))
        .await;
    assert!(local.is_err());
    assert_eq!(url_guardada(&medias), format!("{base}/viejo"));
}

#[tokio::test]
async fn si_se_corta_al_comprobar_se_repite_y_si_no_contesta_todo_sigue_igual() {
    let cortes = Arc::new(AtomicUsize::new(1));
    let quedan = Arc::clone(&cortes);
    let (base, _) = servir(move |_, rango| {
        let mut r = archivo(&datos(), rango, &etag());
        let corta = quedan
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .is_ok();
        r.corte = corta.then_some(1_000);
        r
    })
    .await;
    let medias = AMedias::nueva(&format!("{base}/viejo"), false, json!({}));
    let d = medias.abrir();
    cortes.store(usize::MAX, Ordering::SeqCst);
    let e = d.cambiar_enlace(&medias.id, &format!("{base}/nuevo")).await;
    assert_eq!(e.expect_err("siempre se corta").to_string(), NO_CONTESTA);
    medias.sigue_intacto("se corta");
    assert_eq!(url_guardada(&medias), format!("{base}/viejo"));
    cortes.store(1, Ordering::SeqCst);
    let fin = d.cambiar_enlace(&medias.id, &format!("{base}/nuevo")).await;
    assert_eq!(fin.expect("a la segunda"), Relevo::Sigue);
    medias.completa(&d).await;
}

/// Pasa la comprobación, porque lo ya bajado sí es igual, pero lo que falta es otra cosa.
#[tokio::test]
async fn si_al_acabar_no_es_lo_publicado_se_vuelve_a_lo_que_habia() {
    let publicada = json!({ "sha256": sha256_bytes(&datos()), "huella_pedida": true });
    for por_partes in [false, true] {
        let mut malo = datos();
        let faltan: &[(usize, usize)] = if por_partes {
            &[(350_000, 750_000), (820_000, TOTAL)]
        } else {
            &[(700_000, TOTAL)]
        };
        for &(desde, hasta) in faltan {
            malo[desde..hasta].fill(1);
        }
        let (base, _) = servir(move |ruta, rango| {
            let bueno = ruta != "/malo";
            archivo(&if bueno { datos() } else { malo.clone() }, rango, &etag())
        })
        .await;
        let medias = AMedias::nueva(&format!("{base}/viejo"), por_partes, publicada.clone());
        let d = medias.abrir();
        let antes = d.entrada(&medias.id).expect("entrada");
        let fin = d.cambiar_enlace(&medias.id, &format!("{base}/malo")).await;
        assert_eq!(fin.expect("pasa"), Relevo::Sigue);
        // Aunque se cierre la app por medio, sabe a qué volver.
        d.pausar(&medias.id).expect("pausar");
        let d = medias.abrir();
        d.retomar(&medias.id).expect("retomar");
        esperar_estado(&d, &medias.id, EstadoDescarga::Error).await;
        assert!(d.perdido(&medias.id));
        assert_eq!(d.fallo(&medias.id).as_deref(), Some(NO_ERA));
        let ahora = d.entrada(&medias.id).expect("entrada");
        assert_eq!(ahora.partes, antes.partes);
        assert_eq!(ahora.regiones_bajadas(), antes.regiones_bajadas());
        let parcial = medias.parcial();
        for (desde, hasta) in ahora.regiones_bajadas().expect("regiones") {
            let zona = desde as usize..hasta as usize;
            assert!(parcial[zona.clone()] == medias.en_disco[zona]);
        }
        // Y con uno bueno acaba bien.
        let fin = d.cambiar_enlace(&medias.id, &format!("{base}/bueno")).await;
        assert_eq!(fin.expect("bueno"), Relevo::Sigue);
        medias.completa(&d).await;
    }
}

/// En su mismo enlace hay ahora otra versión que mide igual, y el servidor no hace caso de `If-Range`: da
/// el trozo que se le pide. Se empieza de cero, como si hubiera contestado con el archivo entero.
#[tokio::test]
async fn al_reanudar_tampoco_se_mezclan_dos_versiones() {
    let otra: Vec<u8> = datos().iter().map(|b| b ^ 1).collect();
    let fecha = |dia: u32| format!("Last-Modified: Mon, {dia:02} Jan 2024 00:00:00 GMT");
    for (caso, antes, validador) in [
        ("otro ETag", json!({}), "ETag: \"v2\"".to_owned()),
        (
            "otra fecha",
            json!({ "etag": null, "last_modified": FECHA }),
            fecha(8),
        ),
    ] {
        let suya = otra.clone();
        let (base, _) = servir(move |_, rango| archivo(&suya, rango, &validador)).await;
        let medias = AMedias::nueva(&format!("{base}/disco.iso"), false, antes);
        let d = medias.abrir();
        d.retomar(&medias.id).expect("retomar");
        let t = esperar_estado(&d, &medias.id, EstadoDescarga::Completada).await;
        let bajado = std::fs::read(t.ruta.expect("ruta")).expect("leer");
        assert!(bajado == otra, "{caso}: mezcla las dos");
    }
    // Uno que no los repite en el trozo no dice que haya cambiado ni que no: se compara, y se sigue.
    let (base, pedidas) = servir(|_, rango| archivo(&datos(), rango, "X-Nada: 1")).await;
    let medias = AMedias::nueva(&format!("{base}/disco.iso"), false, json!({}));
    let d = medias.abrir();
    d.retomar(&medias.id).expect("retomar");
    medias.completa(&d).await;
    let ultima = bloquear(&pedidas).last().and_then(|(_, rango)| *rango);
    assert!(
        ultima.is_some_and(|(desde, hasta)| desde > 0 && hasta.is_none()),
        "no se vuelve a empezar: {ultima:?}"
    );
}

/// La huella que da el enlace nuevo se exige al acabar. Si no cuadra se va con él: era de su archivo.
#[tokio::test]
async fn la_huella_que_trae_el_enlace_nuevo_solo_vale_para_el() {
    let (base, _) = servir(|_, rango| archivo(&datos(), rango, &etag())).await;
    for (huella, bien) in [(sha256_bytes(&datos()), true), ("0".repeat(64), false)] {
        let medias = AMedias::nueva(&format!("{base}/viejo"), false, json!({}));
        let d = medias.abrir();
        let nuevo = format!("{base}/nuevo");
        let antes = d.entrada(&medias.id).expect("entrada");
        let mut prueba = d.comprobar(&antes, &nuevo).await.expect("comprobar");
        if let Prueba::Vale { sha256, .. } = &mut prueba {
            *sha256 = Some(huella.clone());
        }
        d.sustituir(&antes, &nuevo, prueba, EstadoDescarga::Pausada)
            .expect("sustituir");
        // Con la app cerrada por medio.
        let d = medias.abrir();
        assert_eq!(
            d.entrada(&medias.id).expect("entrada").huella_publicada,
            Some(huella)
        );
        d.retomar(&medias.id).expect("retomar");
        if bien {
            medias.completa(&d).await;
        } else {
            esperar_estado(&d, &medias.id, EstadoDescarga::Error).await;
            assert_eq!(d.fallo(&medias.id).as_deref(), Some(NO_ERA));
            assert_eq!(
                d.entrada(&medias.id).expect("entrada").huella_publicada,
                None
            );
            medias.sigue_intacto("vuelve a lo que había");
        }
    }
}

/// Demuestra ser el mismo y, al seguir, da otra cosa.
#[tokio::test]
async fn si_el_enlace_cambia_despues_de_comprobarlo_lo_bajado_no_se_pisa() {
    type Luego = fn(Rango) -> Respuesta;
    let casos: [(&str, Luego); 4] = [
        ("ignora el rango", |_| archivo(&datos(), None, &etag())),
        ("otra versión", |r| archivo(&datos(), r, "ETag: \"v2\"")),
        ("rechaza el rango", |_| {
            texto("416 Range Not Satisfiable", "text/plain", "")
        }),
        ("otro tamaño", |r| archivo(&datos()[..950_000], r, &etag())),
    ];
    for (caso, luego) in casos {
        for por_partes in [false, true] {
            let comprobado = Arc::new(AtomicBool::new(false));
            let ya = Arc::clone(&comprobado);
            let (base, _) = servir(move |_, rango| {
                if ya.load(Ordering::SeqCst) {
                    luego(rango)
                } else {
                    archivo(&datos(), rango, &etag())
                }
            })
            .await;
            let medias = AMedias::nueva(&format!("{base}/viejo"), por_partes, json!({}));
            let d = medias.abrir();
            let nuevo = format!("{base}/nuevo");
            let antes = d.entrada(&medias.id).expect("entrada");
            let prueba = d.comprobar(&antes, &nuevo).await.expect("comprobar");
            comprobado.store(true, Ordering::SeqCst);
            d.sustituir(&antes, &nuevo, prueba, EstadoDescarga::EnCola)
                .expect("sustituir");
            // Con el cambio guardado y la app cerrada antes de seguir.
            let d = medias.abrir();
            esperar_estado(&d, &medias.id, EstadoDescarga::Error).await;
            let caso = format!("{caso}, por partes: {por_partes}");
            medias.sigue_intacto(&caso);
            assert!(d.perdido(&medias.id), "{caso}: {:?}", d.fallo(&medias.id));
        }
    }
}

#[tokio::test]
async fn lo_que_cambia_mientras_se_comprueba_no_se_pisa() {
    let (base, _) = servir(|_, rango| archivo(&datos(), rango, &etag())).await;
    let medias = AMedias::nueva(&format!("{base}/viejo"), false, json!({}));
    let d = medias.abrir();
    let nuevo = format!("{base}/nuevo");
    let antes = d.entrada(&medias.id).expect("entrada");
    let prueba = d.comprobar(&antes, &nuevo).await.expect("comprobar");
    d.retomar(&medias.id).expect("retomar");
    medias.completa(&d).await;
    let tarde = d.sustituir(&antes, &nuevo, prueba, EstadoDescarga::EnCola);
    assert_eq!(tarde.expect_err("tarde").to_string(), CAMBIADA);
    assert_eq!(d.transferencias()[0].estado, EstadoDescarga::Completada);
}

#[tokio::test]
async fn si_no_se_puede_guardar_el_cambio_sigue_con_el_de_antes() {
    let (base, _) = servir(|_, rango| archivo(&datos(), rango, &etag())).await;
    let medias = AMedias::nueva(&format!("{base}/viejo"), false, json!({}));
    let d = medias.abrir();
    let cerrada = crate::guardado::SoloLectura::en(&medias.estado);
    let fin = d.cambiar_enlace(&medias.id, &format!("{base}/nuevo")).await;
    assert!(fin.is_err(), "{fin:?}");
    assert_eq!(d.transferencias()[0].estado, EstadoDescarga::Pausada);
    assert_eq!(
        d.entrada(&medias.id).expect("entrada").url,
        format!("{base}/viejo")
    );
    medias.sigue_intacto("sin guardar");
    drop(cerrada);
    assert_eq!(url_guardada(&medias), format!("{base}/viejo"));
}

#[tokio::test]
async fn sin_nada_bajado_el_enlace_se_cambia_sin_mas() {
    let (base, _) = servir(|ruta, rango| match ruta {
        "/viejo" => texto("410 Gone", "text/plain", ""),
        _ => archivo(&datos(), rango, "X-Nada: 1"),
    })
    .await;
    let (estado, destino) = (
        dir_temporal("relevo-cero"),
        dir_temporal("relevo-cero-dest"),
    );
    let d = Directas::nueva_para_pruebas(&estado);
    let id = d
        .agregar(&format!("{base}/viejo"), Some("disco.iso"), destino.clone())
        .expect("agregar");
    esperar_estado(&d, &id, EstadoDescarga::Error).await;
    let nuevo = format!("{base}/nuevo");
    assert_eq!(
        d.cambiar_enlace(&id, &nuevo).await.expect("cambio"),
        Relevo::Sigue
    );
    let t = esperar_estado(&d, &id, EstadoDescarga::Completada).await;
    assert!(std::fs::read(t.ruta.expect("ruta")).expect("leer") == datos());
    // El enlace nuevo ya es suyo: añadirlo no la repite.
    assert_eq!(
        d.agregar(&nuevo, None, destino.clone()).expect("otra vez"),
        id
    );
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

#[tokio::test]
async fn empezar_de_cero_baja_en_otro_archivo_y_conserva_lo_que_habia() {
    let (base, _) = servir(|_, rango| archivo(&vec![9; 5_000], rango, "ETag: \"v2\"")).await;
    let viejo = format!("{base}/viejo");
    // También con el mismo enlace, si lo que da ahora es otra cosa.
    for url in [format!("{base}/nuevo"), viejo.clone()] {
        let medias = AMedias::nueva(&viejo, false, json!({}));
        let d = medias.abrir();
        let fin = d.cambiar_enlace(&medias.id, &url).await.expect("comprobar");
        assert!(matches!(fin, Relevo::Distinto(_)));
        let nueva = d.empezar_de_cero(&medias.id, &url).expect("de cero");
        assert_ne!(nueva, medias.id);
        let t = esperar_estado(&d, &nueva, EstadoDescarga::Completada).await;
        assert_eq!(
            std::fs::read(t.ruta.expect("ruta")).expect("leer"),
            vec![9; 5_000]
        );
        assert_ne!(t.nombre, "disco.iso");
        medias.sigue_intacto("de cero");
        assert_eq!(d.transferencias().len(), 2);
    }
}

/// Un renovador que da siempre `enlace` y cuenta las veces que se le pide.
fn renovador(enlace: String) -> (Renovador, Arc<AtomicUsize>) {
    let veces = Arc::new(AtomicUsize::new(0));
    let cuenta = Arc::clone(&veces);
    let pedir = Arc::new(move |origen: Origen, _: String| -> EnlaceFuturo {
        assert_eq!(origen.pagina, "https://ejemplo.org/disco");
        cuenta.fetch_add(1, Ordering::SeqCst);
        let enlace = enlace.clone();
        Box::pin(async move { Some(enlace) })
    });
    (pedir, veces)
}

#[tokio::test]
async fn con_su_pagina_de_origen_pide_otro_enlace_y_sigue_sola() {
    let origen =
        json!({ "origen": { "fuente": "peertube", "pagina": "https://ejemplo.org/disco" } });
    for por_partes in [false, true] {
        let (base, _) = servir(|ruta, rango| match ruta {
            "/viejo" => texto("403 Forbidden", "text/plain", ""),
            _ => archivo(&datos(), rango, &etag()),
        })
        .await;
        let medias = AMedias::nueva(&format!("{base}/viejo"), por_partes, origen.clone());
        let d = medias.abrir();
        let (pedir, veces) = renovador(format!("{base}/nuevo"));
        d.con_renovador(pedir);
        d.retomar(&medias.id).expect("retomar");
        medias.completa(&d).await;
        assert_eq!(veces.load(Ordering::SeqCst), 1);
    }
}

#[tokio::test]
async fn con_una_vpn_elegida_no_se_pregunta_a_la_pagina() {
    let origen = json!({ "origen": { "pagina": "https://ejemplo.org/disco" } });
    let medias = AMedias::nueva("https://ejemplo.org/viejo", false, origen);
    let d = medias.abrir();
    let (pedir, veces) = renovador("https://ejemplo.org/nuevo".to_owned());
    d.con_renovador(pedir);
    d.con_interfaz(Some("utun9".to_owned()));
    assert_eq!(d.renovar_enlace(&medias.id).await, Ok(false));
    assert_eq!(veces.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn si_la_pagina_da_un_enlace_que_tampoco_vale_no_insiste() {
    let origen = json!({ "origen": { "pagina": "https://ejemplo.org/disco" } });
    for (nuevo, motivo) in [
        ("/viejo", "error 403"),
        ("/roto", "error 403"),
        ("/otro", "en su página hay ahora otro archivo"),
    ] {
        let (base, _) = servir(|ruta, rango| match ruta {
            "/otro" => archivo(&vec![9; TOTAL], rango, &etag()),
            _ => texto("403 Forbidden", "text/plain", ""),
        })
        .await;
        let medias = AMedias::nueva(&format!("{base}/viejo"), false, origen.clone());
        let d = medias.abrir();
        let (pedir, veces) = renovador(format!("{base}{nuevo}"));
        d.con_renovador(pedir);
        d.retomar(&medias.id).expect("retomar");
        esperar_estado(&d, &medias.id, EstadoDescarga::Error).await;
        assert_eq!(veces.load(Ordering::SeqCst), 1, "{nuevo}");
        assert!(d.perdido(&medias.id));
        let fallo = d.fallo(&medias.id).expect("motivo");
        assert!(fallo.contains(motivo), "{nuevo}: {fallo}");
        medias.sigue_intacto(nuevo);
        assert_eq!(url_guardada(&medias), format!("{base}/viejo"));
    }
}

/// La página da otro enlace que quizá sea el mismo archivo: no se dice que es otro.
#[tokio::test]
async fn si_su_pagina_no_deja_comprobarlo_se_dice_y_no_se_toca() {
    let datos = Arc::new(casi_igual());
    let (base, _) = servir(move |ruta, rango| match ruta {
        "/viejo" => texto("403 Forbidden", "text/plain", ""),
        _ => archivo(&datos, rango, &etag()),
    })
    .await;
    let origen = json!({ "origen": { "pagina": "https://ejemplo.org/disco" } });
    let medias = AMedias::grande(&format!("{base}/viejo"), origen);
    let d = medias.abrir();
    let (pedir, _) = renovador(format!("{base}/nuevo"));
    d.con_renovador(pedir);
    d.retomar(&medias.id).expect("retomar");
    esperar_estado(&d, &medias.id, EstadoDescarga::Error).await;
    let fallo = d.fallo(&medias.id).expect("motivo");
    assert!(fallo.contains("no se puede comprobar"), "{fallo}");
    assert!(d.perdido(&medias.id));
    medias.sigue_intacto("sin prueba");
}

/// Un archivo de Ubuntu a medias, por partes, que sigue desde otro espejo suyo. El otro no da `ETag`:
/// responde la fecha.
#[tokio::test]
#[ignore = "usa la red"]
async fn en_vivo_un_archivo_de_ubuntu_sigue_desde_otro_servidor() {
    const NOMBRE: &str = "ubuntu-24.04.4-netboot-amd64.tar.gz";
    const HUELLA: &str = "f00d3dd85a1299748f2bb9bd881484b270de627032667ab9741a4c493d7bdb31";
    let (estado, destino) = (
        dir_temporal("vivo-relevo"),
        dir_temporal("vivo-relevo-dest"),
    );
    let d = Directas::nueva(&estado);
    d.limites(NonZeroU32::new(6 << 20));
    let de_ubuntu = format!("https://releases.ubuntu.com/24.04/{NOMBRE}");
    let id = d
        .agregar_con_huella(&de_ubuntu, None, destino.clone(), Some(HUELLA))
        .expect("agregar");
    while d.bajado(&id) < 12 << 20 {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    d.pausar(&id).expect("pausar");
    tokio::time::sleep(Duration::from_millis(500)).await;
    let parcial = d
        .entrada(&id)
        .and_then(|e| e.ruta_parcial())
        .expect("parcial");
    let antes = huella(&parcial, "").expect("leer");
    for (url, dice) in [
        ("https://releases.ubuntu.com/24.04/SHA256SUMS", OTRO_TAMANO),
        (
            "https://releases.ubuntu.com/24.04/no-existe.tar.gz",
            "error 404",
        ),
        ("https://releases.ubuntu.com/24.04/", "es de una página"),
    ] {
        let fin = d.cambiar_enlace(&id, url).await;
        println!("{url}: {fin:?}");
        assert!(format!("{fin:?}").contains(dice), "{url}");
        assert_eq!(huella(&parcial, "").expect("leer"), antes, "{url}");
    }
    let bajado = d.bajado(&id);
    let inicio = Instant::now();
    let otro = format!("https://mirrors.edge.kernel.org/ubuntu-releases/24.04/{NOMBRE}");
    let fin = d.cambiar_enlace(&id, &otro).await.expect("cambiar");
    println!(
        "{fin:?} en {:?}, con {bajado} bytes bajados",
        inicio.elapsed()
    );
    assert_eq!(fin, Relevo::Sigue);
    d.limites(None);
    assert!(d.bajado(&id) >= bajado, "no se vuelve a empezar");
    let limite = Instant::now() + Duration::from_secs(300);
    while d.transferencias()[0].estado != EstadoDescarga::Completada {
        assert!(
            Instant::now() < limite && d.fallo(&id).is_none(),
            "{:?}",
            d.fallo(&id)
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    println!("completa y con su huella en {:?}", inicio.elapsed());
    let _ = std::fs::remove_dir_all(&estado);
    let _ = std::fs::remove_dir_all(&destino);
}

/// Doce megas de los que hay bajados diez: demasiado para compararlo entero.
fn grande() -> Vec<u8> {
    (0..12_000_000_u64)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8)
        .collect()
}

const GRANDE_BAJADO: usize = 10_000_000;

/// La misma obra con otro byte en una zona que ya estaba bajada: el primero de un hueco, que solo se mira
/// una de cada millón y medio de veces.
fn casi_igual() -> Vec<u8> {
    let mut otro = grande();
    let hueco = (GRANDE_BAJADO - 2 * TRAMO as usize) / (TRAMOS_SEGUIDOS as usize - 2);
    otro[TRAMO as usize + hueco] ^= 1;
    otro
}

impl AMedias {
    fn grande(url: &str, cambios: Value) -> Self {
        let mut suyos = json!({ "tamano": 12_000_000, "descargado": GRANDE_BAJADO });
        for (clave, valor) in cambios.as_object().into_iter().flatten() {
            suyos[clave] = valor.clone();
        }
        let mut medias = Self::nueva(url, false, suyos);
        medias.en_disco = grande()[..GRANDE_BAJADO].to_vec();
        std::fs::write(
            ruta_parcial_de(&medias.destino.join("disco.iso")),
            &medias.en_disco,
        )
        .expect("parcial");
        medias
    }
}

/// Con lo bajado en `antes`, qué se dice de un enlace a `ruta` que da `datos` con ese validador.
async fn con_diez_megas(
    antes: Value,
    ruta: &str,
    datos: fn() -> Vec<u8>,
    validador: String,
) -> (AMedias, Directas, Relevo) {
    let datos = Arc::new(datos());
    let (base, _) = servir(move |_, rango| archivo(&datos, rango, &validador)).await;
    let medias = AMedias::grande(&format!("{base}/obras/disco.iso?firma=1"), antes);
    let d = medias.abrir();
    let fin = d
        .cambiar_enlace(&medias.id, &format!("{base}{ruta}"))
        .await
        .expect("comprobar");
    (medias, d, fin)
}

const LARGO: &str = "\"9a0364b9e99bb480dd25e1f0284c8555-12\"";

#[tokio::test]
async fn no_se_mezclan_dos_versiones_que_coinciden_donde_se_mira() {
    let fecha = format!("Last-Modified: {FECHA}");
    let casos = [
        (
            "otro ETag fuerte y la misma fecha",
            json!({ "last_modified": FECHA }),
            "/obras/disco.iso?firma=2",
            format!("ETag: \"v2\"\r\n{fecha}"),
            OTRA_VERSION,
        ),
        (
            "solo la misma fecha",
            json!({ "etag": null, "last_modified": FECHA }),
            "/obras/disco.iso?firma=2",
            fecha.clone(),
            SIN_PRUEBA,
        ),
        (
            "un ETag débil y la misma fecha",
            json!({ "etag": "W/\"v1\"", "last_modified": FECHA }),
            "/obras/disco.iso?firma=2",
            format!("ETag: W/\"v1\"\r\n{fecha}"),
            SIN_PRUEBA,
        ),
        (
            "un ETag corto en otra ruta",
            json!({}),
            "/copia/disco.iso",
            etag(),
            SIN_PRUEBA,
        ),
    ];
    for (caso, antes, ruta, validador, motivo) in casos {
        let (medias, _, fin) = con_diez_megas(antes, ruta, casi_igual, validador).await;
        assert_eq!(fin, Relevo::Distinto(motivo.to_owned()), "{caso}");
        medias.sigue_intacto(caso);
    }
}

#[tokio::test]
async fn con_una_prueba_de_verdad_si_sigue() {
    let publicada = json!({
        "etag": null, "last_modified": FECHA,
        "sha256": sha256_bytes(&grande()), "huella_pedida": true,
    });
    let casos = [
        ("la firma", json!({}), "/obras/disco.iso?firma=2", etag()),
        (
            "un ETag largo en otro sitio",
            json!({ "etag": LARGO }),
            "/copia/otro.iso",
            format!("ETag: {LARGO}"),
        ),
        (
            "la huella de su autor",
            publicada.clone(),
            "/copia/disco.iso",
            format!("Last-Modified: {FECHA}"),
        ),
    ];
    for (caso, antes, ruta, validador) in casos {
        let (medias, d, fin) = con_diez_megas(antes, ruta, grande, validador).await;
        assert_eq!(fin, Relevo::Sigue, "{caso}");
        let t = esperar_estado(&d, &medias.id, EstadoDescarga::Completada).await;
        assert!(
            std::fs::read(t.ruta.expect("ruta")).expect("leer") == grande(),
            "{caso}"
        );
    }
    // Con huella, lo que no se ve en los tramos se ve al acabar.
    let fecha = format!("Last-Modified: {FECHA}");
    let (medias, d, fin) = con_diez_megas(
        publicada,
        "/copia/disco.iso",
        || {
            let mut otro = grande();
            otro[11_000_000] ^= 1;
            otro
        },
        fecha,
    )
    .await;
    assert_eq!(fin, Relevo::Sigue);
    esperar_estado(&d, &medias.id, EstadoDescarga::Error).await;
    assert_eq!(d.fallo(&medias.id).as_deref(), Some(NO_ERA));
    medias.sigue_intacto("vuelve a lo que había");
}

#[test]
fn un_etag_solo_basta_si_senala_ese_archivo() {
    let a = "https://uno.org/obras/disco.iso?firma=1";
    let corto = "\"65a1b2c3-1f4000\"";
    for (etag, ahora, nombre, basta) in [
        (
            corto,
            "https://uno.org/obras/disco.iso?firma=2",
            "disco.iso",
            true,
        ),
        (
            corto,
            "https://uno.org/obras/disco2.iso?firma=1",
            "disco.iso",
            false,
        ),
        (
            corto,
            "https://dos.org/obras/disco.iso?firma=1",
            "disco.iso",
            false,
        ),
        (
            corto,
            "http://uno.org/obras/disco.iso?firma=1",
            "disco.iso",
            false,
        ),
        (LARGO, "https://dos.org/x", "disco.iso", true),
        (
            "\"2c0a1f-5c8e0000-5f3a9b2c1d400\"",
            "https://dos.org/x",
            "disco.iso",
            false,
        ),
    ] {
        assert_eq!(
            etag_lo_demuestra(etag, a, ahora, nombre),
            basta,
            "{etag} {ahora}"
        );
    }
    // Un programa que sirve cualquiera: el que es va tras el `?`.
    let (siete, ocho) = (
        "https://uno.org/bajar.php?id=7",
        "https://uno.org/bajar.php?id=8",
    );
    assert!(!etag_lo_demuestra(corto, siete, ocho, "disco.iso"));
}

/// Cada tramo es una petición: por muchas partes que haya son pocos, y llegan al principio y al final.
#[test]
fn al_seguir_se_comparan_pocos_tramos_con_el_principio_y_el_final() {
    const MB: u64 = 1024 * 1024;
    let partes: Vec<(u64, u64)> = (0..40)
        .map(|i| (i * 100 * MB, (i * 100 + 60) * MB))
        .collect();
    for regiones in [
        vec![(0, 900 * MB)],
        partes,
        vec![(0, 40 * MB), (40 * MB, 80 * MB)],
    ] {
        let tramos = super::tramos_al_seguir(&regiones);
        let hasta = regiones[regiones.len() - 1].1;
        assert!((8..=12).contains(&tramos.len()), "{}", tramos.len());
        assert_eq!(tramos[0].0, 0);
        assert_eq!(tramos.last().map(|(a, n)| a + n), Some(hasta));
        let dentro = |(a, n): &(u64, u64)| regiones.iter().any(|r| r.0 <= *a && a + n <= r.1);
        // Dos partes que se tocan son una.
        assert!(regiones.len() == 2 || tramos.iter().all(dentro));
    }
    // De lo poco se compara todo.
    let poco = super::tramos_al_seguir(&[(0, 300_000)]);
    assert_eq!(poco, [(0, 300_000)]);
}
