//! Descargas a fondo: varias a la vez, la cola a mano, las horas y mil en la lista.

use undaload_engines::detalle::{self, Detalle, EnEd2k, Opinion, Prioridad};
use undaload_engines::estadisticas::Punto;
use undaload_engines::store::Descarga;
use undaload_engines::verificacion::Resumen;
use undaload_engines::{EngineKind, EstadoDescarga, Transferencia};

use crate::al_acabar::AlAcabar;
use crate::biblioteca::{Noticia, Toque};
use crate::preferencias::{Cuando, Dias, Horas, Tramo};
use crate::state::{Dialogo, State, Verificacion};

const GIB: u64 = 1 << 30;

fn una(
    id: &str,
    nombre: &str,
    motor: EngineKind,
    estado: EstadoDescarga,
    lleva: f64,
) -> Transferencia {
    let baja = estado == EstadoDescarga::Descargando;
    let entera = estado == EstadoDescarga::Completada;
    Transferencia {
        infohash: id.into(),
        nombre: nombre.into(),
        progreso: if entera { 100.0 } else { lleva },
        estado,
        tamano: Some(2 * GIB + nombre.len() as u64 * 40_000_000),
        motor,
        velocidad: baja.then_some(3_400_000),
        restante: baja.then_some(840),
        ruta: Some(format!("/tmp/Undaload/{nombre}").into()),
        subida: None,
        subido: None,
        pares: baja.then_some(21),
        comprobando: false,
    }
}

/// Dos bajando y seis esperando, de los cuatro motores, en un orden puesto a mano.
pub(super) fn cola_larga(s: &mut State) {
    use EngineKind::{Amule, Directa, Rqbit, Video};
    use EstadoDescarga::{Descargando, EnCola};
    super::descargas(s);
    s.aviso = None;
    s.altas.clear();
    s.registro.clear();
    s.transferencias = vec![
        una(
            "a1",
            "Metropolis (1927) Restored 1080p BluRay x265",
            Rqbit,
            Descargando,
            64.0,
        ),
        una(
            "a2",
            "Blender-5.2-macOS-arm64.dmg",
            Directa,
            Descargando,
            12.0,
        ),
        una(
            "a3",
            "The General (1926) Buster Keaton 1080p",
            Rqbit,
            EnCola,
            8.0,
        ),
        una("a4", "Caminandes 3: Llamigos", Video, EnCola, 0.0),
        una("a5", "Don Quijote de la Mancha.epub", Amule, EnCola, 41.0),
        una(
            "a6",
            "Nosferatu (1922) 1080p BluRay FLAC",
            Rqbit,
            EnCola,
            0.0,
        ),
        una("a7", "ubuntu-26.04-desktop-arm64.iso", Directa, EnCola, 0.0),
        una("a8", "Haxan (1922) Criterion 1080p", Rqbit, EnCola, 0.0),
    ];
    // Lo que se ve u oye es solo la primera.
    s.para_ver.retain(|id, _| id == "a1");
    s.cola = ["a5", "a3", "a7", "a4", "a8", "a6"]
        .map(String::from)
        .to_vec();
}

/// Tres elegidas de clases distintas: una baja y dos esperan.
pub(super) fn elegidas(s: &mut State) {
    cola_larga(s);
    for id in ["a1", "a3", "a4"] {
        crate::elegidas::tocar(s, id, Toque::Suma);
    }
}

pub(super) fn elegidas_con_ficha(s: &mut State) {
    elegidas(s);
    s.descarga_abierta = Some("a1".into());
}

/// Se lleva una hacia arriba y va a caer delante de otra.
pub(super) fn cola_arrastrando(s: &mut State) {
    cola_larga(s);
    s.elegidas.hueco = Some(("a3".into(), false));
}

pub(super) fn quitar_varias(s: &mut State) {
    cola_larga(s);
    crate::elegidas::elegir_todas(s);
    s.propias.insert("a8".into());
    let filas = crate::elegidas::elegidas(s);
    s.dialogo = Some(crate::elegidas::preguntar(s, &filas));
}

/// Dos ya están en la Papelera y una de eD2k, que estaba a medias, se ha borrado.
pub(super) fn tiradas(s: &mut State) {
    super::biblioteca::papelera(s);
    super::descargas(s);
    s.entorno.descargas = Some("/tmp/undaload-de-muestra".into());
    s.biblioteca.se_borran = vec![("c".into(), tf!("«{}»", "Cómic.cbz"))];
    let ids = ["a", "b", "c"].map(str::to_owned).to_vec();
    crate::biblioteca::recibir(s, Noticia::Tiradas(ids, vec![1, 2], None));
}

/// Lo que se tiró ya no está: la Papelera se vació desde el Mac.
pub(super) fn vaciada_fuera(s: &mut State) {
    super::biblioteca::papelera(s);
    s.biblioteca.papelera.clear();
    crate::biblioteca::recibir(s, Noticia::YaNoEstan(3));
}

/// Lo mismo, estando en otra pantalla.
pub(super) fn vaciada_en_buscar(s: &mut State) {
    super::equipo(s);
    crate::biblioteca::recibir(s, Noticia::YaNoEstan(3));
}

/// Lo mismo, y con ellas se iría lo único que hay de algo.
pub(super) fn quitar_varias_sin_copia(s: &mut State) {
    quitar_varias(s);
    if let Some(crate::state::Dialogo::QuitarVarias { sin_copia, .. }) = &mut s.dialogo {
        *sin_copia = Some({
            let (primero, n) = (tf!("«{}»", "Concierto de Año Nuevo en la plaza"), 3);
            tf!("{primero} y otros {n}")
        });
    }
}

/// Son las cuatro de la tarde y solo se baja de noche. Una la ha puesto en marcha la persona.
pub(super) fn fuera_de_hora(s: &mut State) {
    cola_larga(s);
    s.preferencias.bajar = Cuando::DeNoche;
    s.fuera_de_hora = true;
    let t = &mut s.transferencias[1];
    (t.estado, t.velocidad, t.restante) = (EstadoDescarga::EnCola, None, None);
    s.cola.insert(0, "a2".into());
}

/// Una web muy lenta ha cedido su turno y, además, alguien más está usando la red.
pub(super) fn deja_sitio(s: &mut State) {
    cola_larga(s);
    s.cedieron.insert("a7".into());
    s.respiro = undaload_engines::linea::Respiro::DejaSitio;
    crate::conexion::explicar(s);
}

/// El último minuto antes de que el Mac se apague.
pub(super) fn por_apagar(s: &mut State) {
    super::descargas(s);
    s.aviso = None;
    s.bandeja.al_acabar = AlAcabar::Apagar;
    s.bandeja.cuenta_atras = Some(std::time::Instant::now());
    s.dialogo = Some(Dialogo::PorApagar);
}

/// Con horas propias para bajar y para ir despacio.
pub(super) fn ajustes_horas(s: &mut State) {
    super::ajustes(s);
    s.aviso = None;
    s.preferencias.bajar = Cuando::MisHoras;
    s.preferencias.horas_de_bajar = Tramo {
        desde: 1,
        hasta: 8,
        dias: Dias::Todos,
    };
    s.preferencias.horario = Horas::Propias;
    s.selectores.filtro = rune::TextEdit::new("horario");
}

/// Mil en la lista: una de cada diez baja, dos esperan y seis han terminado.
pub(super) fn mil(s: &mut State) {
    super::descargas(s);
    s.aviso = None;
    s.altas.clear();
    s.registro.clear();
    let motores = [
        EngineKind::Rqbit,
        EngineKind::Directa,
        EngineKind::Amule,
        EngineKind::Video,
    ];
    let obras = [
        "Metropolis (1927) 1080p BluRay",
        "Caminandes 3: Llamigos",
        "Don Quijote de la Mancha.epub",
        "Sesión de jazz en Chicago, FLAC",
        "ubuntu-26.04-desktop-arm64.iso",
    ];
    s.transferencias = (0..1_000)
        .map(|n| {
            let estado = match n % 10 {
                0 => EstadoDescarga::Descargando,
                1 | 2 => EstadoDescarga::EnCola,
                3 => EstadoDescarga::Pausada,
                _ => EstadoDescarga::Completada,
            };
            let nombre = format!("{:04} {}", n, obras[n % obras.len()]);
            una(
                &format!("{n:040x}"),
                &nombre,
                motores[n % motores.len()],
                estado,
                (n * 17 % 97) as f64,
            )
        })
        .collect();
    s.cola = s
        .transferencias
        .iter()
        .filter(|t| t.estado == EstadoDescarga::EnCola)
        .map(|t| t.infohash.clone())
        .collect();
    for t in &s.transferencias {
        if t.estado == EstadoDescarga::Completada {
            let bien = Verificacion::Hecha(Resumen {
                analizados: 1,
                ..Resumen::default()
            });
            s.verificaciones.insert(t.infohash.clone(), bien);
        }
    }
    s.registro = s
        .transferencias
        .iter()
        .map(|t| Descarga {
            infohash: t.infohash.clone(),
            nombre: t.nombre.clone(),
            motor: t.motor,
            estado: t.estado,
            progreso: t.progreso,
            tamano: t.tamano,
            ruta: None,
        })
        .collect();
}

pub(super) fn mil_elegidas(s: &mut State) {
    mil(s);
    crate::elegidas::elegir_todas(s);
}

pub(super) fn mil_buscando(s: &mut State) {
    mil(s);
    s.filtro_descargas = rune::TextEdit::new("quijote 00");
}

/// Descargas con un filtro escrito (`estado:terminada >1gb`) y archivos que faltan.
pub(super) fn descargas_filtro(s: &mut State) {
    mil(s);
    for id in s
        .transferencias
        .iter()
        .filter(|t| t.estado == EstadoDescarga::Completada)
        .take(3)
        .map(|t| t.infohash.clone())
        .collect::<Vec<_>>()
    {
        s.en_disco
            .insert(id, undaload_engines::manager::EnDisco::Falta);
    }
    s.filtro_descargas = rune::TextEdit::new("estado:terminada >1gb");
}

/// Una larga, de lo que más ocupa a lo que menos.
pub(super) fn descargas_por_tamano(s: &mut State) {
    mil(s);
    s.preferencias.lista_descargas.orden = crate::lista::Orden::Tamano;
}

pub(super) fn descargas_en_columnas(s: &mut State) {
    super::descargas(s);
    en_columnas(s);
}

/// Con la ficha al lado queda poco: el nombre, el estado y su menú.
pub(super) fn descargas_en_columnas_y_ficha(s: &mut State) {
    super::descarga_detalle(s);
    en_columnas(s);
}

pub(super) fn descargas_en_columnas_mil(s: &mut State) {
    mil(s);
    en_columnas(s);
    s.preferencias.lista_descargas.orden = crate::lista::Orden::Velocidad;
}

fn en_columnas(s: &mut State) {
    s.aviso = None;
    s.preferencias.lista_descargas.en_columnas = true;
    let dias = (0..).map(|i| 1_766_000_000 - i * 86_400);
    let terminadas = s.transferencias.iter().filter(|t| t.velocidad.is_none());
    s.terminaron = terminadas.map(|t| t.infohash.clone()).zip(dias).collect();
}

/// La ficha de un torrent con lo técnico abierto: qué partes hay, con quién se habla y sus rastreadores.
pub(super) fn torrent_a_fondo(s: &mut State) {
    super::descarga_detalle(s);
    s.desplegados.insert(crate::state::Plegado::Datos);
    s.en_orden.insert("a1".into());
    if let Some(Ok(d)) = &mut s.detalle {
        d.archivos.truncate(1);
        let programas = ["qBittorrent 5.2", "Transmission 4.1", "Undaload"];
        for (i, p) in d.pares.iter_mut().enumerate() {
            p.cliente = Some(programas[i % 3].into());
            p.progreso = Some([1.0, 0.72, 0.38][i % 3]);
        }
        d.tira = (0..96)
            .map(|i| detalle::Tramo {
                hay: match i {
                    0..58 => 1.0,
                    58..64 => 0.5,
                    _ => 0.0,
                },
                tienen: Some(if (80..86).contains(&i) { 0 } else { 3 }),
            })
            .collect();
    }
}

fn con_detalle(s: &mut State, id: &str, detalle: Detalle) {
    cola_larga(s);
    s.descarga_abierta = Some(id.into());
    s.desplegados.insert(crate::state::Plegado::Torrent);
    s.detalle = Some(Ok(detalle));
}

/// Una web, con su límite.
pub(super) fn web_con_limite(s: &mut State) {
    let detalle = Detalle {
        limite: Some(std::num::NonZeroU32::new(2 << 20)),
        ..Detalle::default()
    };
    con_detalle(s, "a2", detalle);
}

/// Una de eD2k, con su nota y su prioridad.
pub(super) fn ed2k_con_nota(s: &mut State) {
    let opinion = |nota, texto: &str| Opinion {
        nota: Some(nota),
        texto: texto.into(),
    };
    let detalle = Detalle {
        opiniones: vec![
            opinion(5, "Edición completa, con las notas"),
            opinion(4, "Se lee bien"),
        ],
        prioridad: Some(Prioridad::Alta),
        mia: Some((4, "Es la de 1605, sin la segunda parte".into())),
        ..Detalle::default()
    };
    con_detalle(s, "a5", detalle);
    s.transferencias[4].estado = EstadoDescarga::Descargando;
}

/// Una de eD2k terminada que otros están bajando.
pub(super) fn ed2k_compartida(s: &mut State) {
    ed2k_terminada(
        s,
        EnEd2k::Compartida {
            pedida: 37,
            enviando: 2,
            esperan: 5,
        },
    );
}

/// Otra que eD2k ha dejado de compartir y no hay manera de que recoja.
pub(super) fn ed2k_sin_recoger(s: &mut State) {
    ed2k_terminada(s, EnEd2k::NoLaRecoge);
}

fn ed2k_terminada(s: &mut State, como: EnEd2k) {
    let detalle = Detalle {
        mia: Some((0, String::new())),
        en_ed2k: Some(como),
        ..Detalle::default()
    };
    con_detalle(s, "a5", detalle);
    s.transferencias[4].estado = EstadoDescarga::Completada;
    s.transferencias[4].progreso = 100.0;
    s.transferencias[4].subido = Some(1_840_000_000);
}

/// Elegir qué se baja antes de añadirlo.
pub(super) fn alta_eligiendo(s: &mut State) {
    super::anadir(s);
}

/// Con siete archivos con nombre, dos en su carpeta: caben a la vista.
pub(super) fn alta_con_siete(s: &mut State) {
    super::anadir_con(
        s,
        "Sintel 4K",
        &[
            ("Sintel (2010) 4K.mkv", 5_420_000_000),
            ("Subtítulos/Sintel (2010) - castellano.srt", 5_400),
            ("Subtítulos/Sintel (2010) - inglés.srt", 5_200),
            ("Extras/Cómo se hizo.mkv", 412_000_000),
            ("Extras/Comentario de los autores.flac", 96_000_000),
            ("Tráiler.mkv", 62_000_000),
            ("Portada.jpg", 480_000),
        ],
    );
}

/// Con nueve la lista espera a que se pida.
pub(super) fn alta_con_nueve(s: &mut State) {
    let nombres: Vec<String> = (1..=9)
        .map(|n| format!("Caminandes - Episodio {n}.mkv"))
        .collect();
    let archivos: Vec<(&str, u64)> = nombres.iter().map(|n| (n.as_str(), 210_000_000)).collect();
    super::anadir_con(s, "Caminandes", &archivos);
}

/// Una web que no cifra, antes de pedirle nada.
pub(super) fn alta_en_claro(s: &mut State) {
    sin_cifrar(s, "http://archivo.example/peliculas/faust-1926.mkv");
}

/// Un FTP con la contraseña en el enlace, antes de mandarla.
pub(super) fn alta_con_contrasena(s: &mut State) {
    sin_cifrar(
        s,
        "ftp://ana:mareas@archivo.example/peliculas/faust-1926.mkv",
    );
}

fn sin_cifrar(s: &mut State, url: &str) {
    super::descargas(s);
    s.aviso = None;
    s.dialogo = Some(Dialogo::Anadir {
        texto: rune::TextEdit::new(url),
        carpeta: None,
    });
    let que = Some(Ok(crate::paginas::QueHay::SinCifrar));
    s.pagina = Some(crate::paginas::Pagina::nueva(url.into(), que));
}

/// Los totales y dos años de meses.
pub(super) fn totales(s: &mut State) {
    super::descargas(s);
    s.aviso = None;
    let hoy = crate::consultor::ahora();
    let meses: Vec<_> = (0..14_i64)
        .rev()
        .map(|atras| Punto {
            // De 31 en 31: de 30 en 30, a fin de mes caen dos en el mismo.
            inicio: hoy - atras * 31 * 86_400,
            bajado: (60 + (atras * 37) % 190) as u64 * GIB,
            subido: (20 + (atras * 53) % 90) as u64 * GIB,
        })
        .collect();
    if let Some((_, t)) = &mut s.historial {
        t.bajado = meses.iter().map(|m| m.bajado).sum();
        t.subido = meses.iter().map(|m| m.subido).sum();
        t.ratio = t.subido as f64 / t.bajado as f64;
    }
    s.dialogo = Some(Dialogo::Totales(Some(meses)));
}

/// Lo que trae un canal, con su carpeta.
pub(super) fn canal_abierto(s: &mut State) {
    use crate::canales::{Canal, dentro::Paso};
    use undaload_sources::{Category, SourceKind};
    s.ir_a(crate::state::Pantalla::Fuentes);
    s.aviso = None;
    s.preferencias.canales = vec![Canal {
        id: "c1".into(),
        nombre: "Distribuciones de Linux".into(),
        bajar: true,
        carpeta: Some("/Volumes/Datos/Sistemas".into()),
        ..Canal::default()
    }];
    let de = |titulo: &str, gib| {
        super::resultado(titulo, SourceKind::Torznab, Category::Programas, gib, 40)
    };
    s.dialogo = Some(Dialogo::LoDelCanal {
        id: "c1".into(),
        paso: Paso::Leido(vec![
            de("ubuntu-26.04.1-desktop-arm64.iso", 6),
            de("debian-14.1.0-arm64-netinst.iso", 1),
            de("Fedora-Workstation-Live-45-1.4.aarch64.iso", 3),
            de("linuxmint-23-cinnamon-64bit.iso", 3),
        ]),
    });
}

/// La sección de adultos y las recientes, tapadas.
pub(super) fn con_candado(s: &mut State) {
    super::biblioteca::adultos(s);
    s.aviso = None;
    s.preferencias.con_candado = true;
    s.preferencias.recientes = vec!["Metropolis".into()];
    con_portero(s);
    crate::candado::cerrar(s);
}

/// Touch ID no está en una muestra: contesta en el acto que es quien dice ser.
fn con_portero(s: &mut State) {
    s.candado.portero = std::sync::Arc::new(|_, contesta| contesta(crate::candado::Dice::Es));
}

/// Una de las descargas es de adultos, y el candado está echado.
pub(super) fn con_candado_descargas(s: &mut State) {
    super::descargas(s);
    s.aviso = None;
    if let Some(f) = s.filas().first() {
        let id = f.id.clone();
        crate::continuar::marcar_adulta(s, &id);
    }
    con_portero(s);
    s.preferencias.con_candado = true;
}

/// Se ha copiado un enlace en otra app.
pub(super) fn copiado(s: &mut State) {
    super::descargas(s);
    crate::copiado::ofrecer(s);
}

/// Compartir solo con quien se diga.
pub(super) fn compartir_privado(s: &mut State) {
    super::descargas(s);
    s.aviso = None;
    s.dialogo = Some(Dialogo::Compartir(crate::state::Reparto::Elegido {
        ruta: "/tmp/Grabaciones del concierto de otoño".into(),
        en_ed2k: Some(false),
        privado: Some(Box::new(rune::TextEdit::new(
            "https://miclub.example/announce",
        ))),
        como: Box::default(),
    }));
}

/// Un comentario para eD2k.
pub(super) fn comentario(s: &mut State) {
    ed2k_con_nota(s);
    crate::a_fondo::pedir_comentario(s, "a5");
}

/// Lo nuevo de Ajustes que tiene que ver con `que`.
fn ajustes_de(s: &mut State, que: &str) {
    super::ajustes(s);
    s.aviso = None;
    s.preferencias.nunca = vec![".nfo".into(), "sample".into()];
    s.nunca_escrito = rune::TextEdit::new(".nfo, sample");
    s.carpetas_ed2k = vec!["/Volumes/Datos/Mis grabaciones".into()];
    s.selectores.filtro = rune::TextEdit::new(que);
}

/// Cuánto se comparte y las carpetas de eD2k.
pub(super) fn ajustes_compartir(s: &mut State) {
    ajustes_de(s, "compart");
    s.preferencias.ratio = 2.0;
    s.preferencias.dias_compartiendo = 7;
    s.preferencias.compartiendo_a_la_vez = 5;
}

/// Uno terminado espera su turno para compartirse.
pub(super) fn espera_para_compartirse(s: &mut State) {
    super::descargas(s);
    s.aviso = None;
    let suya = |t: &&mut Transferencia| {
        t.motor == EngineKind::Rqbit && t.estado == EstadoDescarga::Completada
    };
    if let Some(t) = s.transferencias.iter_mut().find(suya) {
        (t.estado, t.progreso) = (EstadoDescarga::Pausada, 100.0);
        let id = t.infohash.clone();
        s.esperan_turno.insert(id);
    }
}

/// Lo que no se baja nunca y el aviso de lo copiado.
pub(super) fn ajustes_al_anadir(s: &mut State) {
    ajustes_de(s, "bajar");
}
