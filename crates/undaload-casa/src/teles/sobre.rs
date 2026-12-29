//! Lo que se habla con una tele: la descripción de este Mac, lo que pide y cómo se le contesta. Es XML dentro de XML,
//! como lo manda el estándar (UPnP AV, ContentDirectory y ConnectionManager 1).

use roxmltree::{Document, ParsingOptions};
use undaload_engines::emision::tipo_mime;

use super::catalogo::{Cosa, FOTOS, Forma, Hoja, MUSICA, Pieza, Que, RAIZ};
use crate::nombres::para_xml;

/// Una petición de verdad lleva una docena.
const MAX_NODOS: u32 = 200;
/// Las que se dan de una vez, pida las que pida: las demás las pide después.
const POR_HOJA: usize = 200;

pub(super) const APARATO: &str = "urn:schemas-upnp-org:device:MediaServer:1";
pub(super) const CONTENIDO: &str = "urn:schemas-upnp-org:service:ContentDirectory:1";
pub(super) const CONEXION: &str = "urn:schemas-upnp-org:service:ConnectionManager:1";

/// Se puede saltar a cualquier parte, y va tal cual está.
pub(super) const RASGOS: &str =
    "DLNA.ORG_OP=01;DLNA.ORG_CI=0;DLNA.ORG_FLAGS=01700000000000000000000000000000";
/// Lo mismo para una imagen, que se da entera.
const RASGOS_DE_IMAGEN: &str =
    "DLNA.ORG_OP=01;DLNA.ORG_CI=0;DLNA.ORG_FLAGS=00f00000000000000000000000000000";

/// Lo que se sabe dar, por si la tele lo pregunta antes de entrar.
const DA: [&str; 16] = [
    "video/mp4",
    "video/x-matroska",
    "video/mpeg",
    "video/mp2t",
    "video/webm",
    "video/quicktime",
    "video/x-msvideo",
    "video/x-ms-asf",
    "audio/mpeg",
    "audio/flac",
    "audio/mp4",
    "audio/aac",
    "audio/ogg",
    "audio/wav",
    "image/jpeg",
    "image/png",
];

/// Quién habla con ella: cómo se llama desde fuera y con qué dirección.
#[derive(Clone, Debug)]
pub(super) struct Aqui {
    /// «http://192.168.1.23:53390».
    pub base: String,
    /// Las de Samsung llaman de otra manera a los MKV.
    pub de_samsung: bool,
}

/// Lo que es ese archivo. Nada si una tele no sabe qué hacer con él.
pub(super) fn tipo_de(extension: &str) -> Option<&'static str> {
    Some(match extension {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        otra => {
            let tipo = tipo_mime(&format!("x.{otra}"));
            let vale = tipo.starts_with("video/") || tipo.starts_with("audio/");
            vale.then_some(tipo)?
        }
    })
}

/// Una acción que pide la tele, con sus datos.
#[derive(Debug)]
pub(super) struct Pedido {
    pub accion: String,
    datos: Vec<(String, String)>,
}

impl Pedido {
    pub(super) fn leer(texto: &str) -> Option<Self> {
        // Sin DTD, que es por donde un XML pide otros archivos o crece sin fin.
        let como = ParsingOptions {
            allow_dtd: false,
            nodes_limit: MAX_NODOS,
            ..ParsingOptions::default()
        };
        // Hay teles que acaban lo que mandan con un cero.
        let texto = texto.trim_matches(|c: char| c == '\0' || c == '\u{feff}' || c.is_whitespace());
        let doc = Document::parse_with_options(texto, como).ok()?;
        let cuerpo = doc
            .descendants()
            .find(|n| n.is_element() && n.tag_name().name() == "Body")?;
        let accion = cuerpo.children().find(roxmltree::Node::is_element)?;
        let datos = accion.children().filter(roxmltree::Node::is_element);
        Some(Self {
            accion: accion.tag_name().name().to_owned(),
            datos: datos
                .map(|n| {
                    let dicho = n.text().unwrap_or_default().trim().to_owned();
                    (n.tag_name().name().to_owned(), dicho)
                })
                .collect(),
        })
    }

    pub(super) fn dato(&self, cual: &str) -> Option<&str> {
        let suyo = self.datos.iter().find(|(c, _)| c == cual)?;
        Some(&suyo.1)
    }

    /// Desde cuál y cuántas. Un cero es que las quiere todas.
    pub(super) fn tramo(&self) -> (usize, usize) {
        let numero = |cual| self.dato(cual).and_then(|n| n.parse().ok()).unwrap_or(0);
        let cuantas = match numero("RequestedCount") {
            0 => POR_HOJA,
            n => n.min(POR_HOJA),
        };
        (numero("StartingIndex"), cuantas)
    }
}

/// Lo que se contesta a una acción de ese servicio.
pub(super) fn respuesta(servicio: &str, accion: &str, datos: &[(&str, &str)]) -> String {
    let datos: String = datos
        .iter()
        .map(|(c, v)| format!("<{c}>{}</{c}>", para_xml(v)))
        .collect();
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
         <s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" \
         s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body>\
         <u:{accion}Response xmlns:u=\"{servicio}\">{datos}</u:{accion}Response></s:Body></s:Envelope>"
    )
}

/// Un no, con el número que le pone el estándar.
pub(super) fn negativa(numero: u32, motivo: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
         <s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" \
         s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body><s:Fault>\
         <faultcode>s:Client</faultcode><faultstring>UPnPError</faultstring><detail>\
         <UPnPError xmlns=\"urn:schemas-upnp-org:control-1-0\"><errorCode>{numero}</errorCode>\
         <errorDescription>{motivo}</errorDescription></UPnPError></detail></s:Fault></s:Body></s:Envelope>"
    )
}

/// Una hoja de carpetas y cosas, como la pide `Browse` y `Search`.
pub(super) fn hoja(aqui: &Aqui, accion: &str, h: &Hoja<'_>, version: u32) -> String {
    let dichas: String = h.cosas.iter().map(|c| cosa(aqui, c)).collect();
    let ficha = format!(
        "<DIDL-Lite xmlns=\"urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/\" \
         xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:upnp=\"urn:schemas-upnp-org:metadata-1-0/upnp/\" \
         xmlns:dlna=\"urn:schemas-dlna-org:metadata-1-0/\">{dichas}</DIDL-Lite>"
    );
    respuesta(
        CONTENIDO,
        accion,
        &[
            ("Result", &ficha),
            ("NumberReturned", &h.cosas.len().to_string()),
            ("TotalMatches", &h.total.to_string()),
            ("UpdateID", &version.to_string()),
        ],
    )
}

fn cosa(aqui: &Aqui, que: &Cosa<'_>) -> String {
    match que {
        Cosa::Carpeta {
            id,
            padre,
            titulo,
            dentro,
        } => format!(
            "<container id=\"{id}\" parentID=\"{padre}\" childCount=\"{dentro}\" restricted=\"1\" searchable=\"1\">\
             <dc:title>{}</dc:title><upnp:class>object.container.storageFolder</upnp:class></container>",
            para_xml(titulo)
        ),
        Cosa::Pieza { en, pieza } => una(aqui, en, pieza),
    }
}

fn una(aqui: &Aqui, en: &str, p: &Pieza) -> String {
    let Pieza { id, extension, .. } = p;
    let base = &aqui.base;
    let tipo = tipo_de(extension).unwrap_or("application/octet-stream");
    let tipo = if aqui.de_samsung && tipo == "video/x-matroska" {
        "video/x-mkv"
    } else {
        tipo
    };
    let (clase, rasgos) = match p.forma() {
        Forma::Video => ("object.item.videoItem", RASGOS),
        Forma::Audio => ("object.item.audioItem.musicTrack", RASGOS),
        Forma::Imagen => ("object.item.imageItem.photo", RASGOS_DE_IMAGEN),
    };
    let mut mas = String::new();
    if let Que::Cancion {
        artista,
        disco,
        puesto: (_, numero),
    } = &p.que
    {
        for (campo, dicho) in [
            ("dc:creator", artista),
            ("upnp:artist", artista),
            ("upnp:album", disco),
        ] {
            if !dicho.is_empty() {
                mas.push_str(&format!("<{campo}>{}</{campo}>", para_xml(dicho)));
            }
        }
        if *numero > 0 {
            mas.push_str(&format!(
                "<upnp:originalTrackNumber>{numero}</upnp:originalTrackNumber>"
            ));
        }
    }
    if let Some(año) = p.año {
        mas.push_str(&format!("<dc:date>{año:04}-01-01</dc:date>"));
    }
    if p.forma() != Forma::Imagen {
        mas.push_str(&format!(
            "<upnp:albumArtURI dlna:profileID=\"JPEG_TN\">{base}/portada/{id}.jpg</upnp:albumArtURI>"
        ));
    }
    let dura = p.dura.filter(|d| *d > 0).map(|d| {
        format!(
            " duration=\"{}:{:02}:{:02}.000\"",
            d / 3600,
            d / 60 % 60,
            d % 60
        )
    });
    format!(
        "<item id=\"{en}!{id}\" parentID=\"{en}\" restricted=\"1\"><dc:title>{}</dc:title>{mas}\
         <upnp:class>{clase}</upnp:class><res protocolInfo=\"http-get:*:{tipo}:{rasgos}\" size=\"{}\"{}>\
         {base}/ver/{id}.{extension}</res></item>",
        para_xml(&p.titulo),
        p.mide,
        dura.unwrap_or_default(),
    )
}

/// Los formatos que se dan, como los pide `GetProtocolInfo`.
pub(super) fn lo_que_da() -> String {
    let suyos: Vec<String> = DA.iter().map(|t| format!("http-get:*:{t}:*")).collect();
    suyos.join(",")
}

/// Las de Samsung preguntan con qué carpeta empieza cada cosa.
pub(super) fn rasgos_de_samsung() -> String {
    format!(
        "<Features xmlns=\"urn:schemas-upnp-org:av:avs\" \
         xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
         xsi:schemaLocation=\"urn:schemas-upnp-org:av:avs http://www.upnp.org/schemas/av/avs.xsd\">\
         <Feature name=\"samsung.com_BASICVIEW\" version=\"1\">\
         <container id=\"{MUSICA}\" type=\"object.item.audioItem\"/>\
         <container id=\"{RAIZ}\" type=\"object.item.videoItem\"/>\
         <container id=\"{FOTOS}\" type=\"object.item.imageItem\"/></Feature></Features>"
    )
}

/// Cómo se presenta este Mac.
pub(super) fn aparato(nombre: &str, udn: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
         <root xmlns=\"urn:schemas-upnp-org:device-1-0\" xmlns:dlna=\"urn:schemas-dlna-org:device-1-0\">\
         <specVersion><major>1</major><minor>0</minor></specVersion><device>\
         <deviceType>{APARATO}</deviceType><friendlyName>{}</friendlyName>\
         <manufacturer>Undaload</manufacturer><modelName>Undaload</modelName><modelNumber>1</modelNumber>\
         <UDN>uuid:{udn}</UDN><dlna:X_DLNADOC>DMS-1.50</dlna:X_DLNADOC>\
         <iconList><icon><mimetype>image/png</mimetype><width>256</width><height>256</height>\
         <depth>32</depth><url>/icono.png</url></icon></iconList><serviceList>\
         <service><serviceType>{CONTENIDO}</serviceType>\
         <serviceId>urn:upnp-org:serviceId:ContentDirectory</serviceId><SCPDURL>/contenido.xml</SCPDURL>\
         <controlURL>/contenido</controlURL><eventSubURL>/avisos/contenido</eventSubURL></service>\
         <service><serviceType>{CONEXION}</serviceType>\
         <serviceId>urn:upnp-org:serviceId:ConnectionManager</serviceId><SCPDURL>/conexion.xml</SCPDURL>\
         <controlURL>/conexion</controlURL><eventSubURL>/avisos/conexion</eventSubURL></service>\
         </serviceList></device></root>",
        para_xml(nombre)
    )
}

/// Un dato de una acción: su nombre, si entra y de qué variable es.
type Dato = (&'static str, bool, &'static str);

/// Qué acciones tiene un servicio, dicho como lo piden.
fn descripcion(acciones: &[(&str, &[Dato])], variables: &[(&str, &str)]) -> String {
    let acciones: String = acciones
        .iter()
        .map(|(nombre, datos)| {
            let datos: String = datos
                .iter()
                .map(|(dato, entra, de)| {
                    let hacia = if *entra { "in" } else { "out" };
                    format!(
                        "<argument><name>{dato}</name><direction>{hacia}</direction>\
                         <relatedStateVariable>{de}</relatedStateVariable></argument>"
                    )
                })
                .collect();
            format!("<action><name>{nombre}</name><argumentList>{datos}</argumentList></action>")
        })
        .collect();
    let variables: String = variables
        .iter()
        .map(|(nombre, tipo)| {
            let avisa = if *nombre == "SystemUpdateID" { "yes" } else { "no" };
            format!(
                "<stateVariable sendEvents=\"{avisa}\"><name>{nombre}</name><dataType>{tipo}</dataType></stateVariable>"
            )
        })
        .collect();
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<scpd xmlns=\"urn:schemas-upnp-org:service-1-0\">\
         <specVersion><major>1</major><minor>0</minor></specVersion><actionList>{acciones}</actionList>\
         <serviceStateTable>{variables}</serviceStateTable></scpd>"
    )
}

const HOJA: [Dato; 4] = [
    ("Result", false, "A_ARG_TYPE_Result"),
    ("NumberReturned", false, "A_ARG_TYPE_Count"),
    ("TotalMatches", false, "A_ARG_TYPE_Count"),
    ("UpdateID", false, "A_ARG_TYPE_UpdateID"),
];

pub(super) fn del_contenido() -> String {
    let mirar = [
        &[
            ("ObjectID", true, "A_ARG_TYPE_ObjectID"),
            ("BrowseFlag", true, "A_ARG_TYPE_BrowseFlag"),
            ("Filter", true, "A_ARG_TYPE_Filter"),
            ("StartingIndex", true, "A_ARG_TYPE_Index"),
            ("RequestedCount", true, "A_ARG_TYPE_Count"),
            ("SortCriteria", true, "A_ARG_TYPE_SortCriteria"),
        ][..],
        &HOJA,
    ]
    .concat();
    let buscar = [
        &[
            ("ContainerID", true, "A_ARG_TYPE_ObjectID"),
            ("SearchCriteria", true, "A_ARG_TYPE_SearchCriteria"),
            ("Filter", true, "A_ARG_TYPE_Filter"),
            ("StartingIndex", true, "A_ARG_TYPE_Index"),
            ("RequestedCount", true, "A_ARG_TYPE_Count"),
            ("SortCriteria", true, "A_ARG_TYPE_SortCriteria"),
        ][..],
        &HOJA,
    ]
    .concat();
    descripcion(
        &[
            (
                "GetSearchCapabilities",
                &[("SearchCaps", false, "SearchCapabilities")],
            ),
            (
                "GetSortCapabilities",
                &[("SortCaps", false, "SortCapabilities")],
            ),
            ("GetSystemUpdateID", &[("Id", false, "SystemUpdateID")]),
            ("Browse", &mirar),
            ("Search", &buscar),
        ],
        &[
            ("SearchCapabilities", "string"),
            ("SortCapabilities", "string"),
            ("SystemUpdateID", "ui4"),
            ("A_ARG_TYPE_ObjectID", "string"),
            ("A_ARG_TYPE_Result", "string"),
            ("A_ARG_TYPE_SearchCriteria", "string"),
            ("A_ARG_TYPE_BrowseFlag", "string"),
            ("A_ARG_TYPE_Filter", "string"),
            ("A_ARG_TYPE_SortCriteria", "string"),
            ("A_ARG_TYPE_Index", "ui4"),
            ("A_ARG_TYPE_Count", "ui4"),
            ("A_ARG_TYPE_UpdateID", "ui4"),
        ],
    )
}

/// Lo que se dice de la única conexión que hay.
pub(super) const SU_CONEXION: [(&str, &str); 7] = [
    ("RcsID", "-1"),
    ("AVTransportID", "-1"),
    ("ProtocolInfo", ""),
    ("PeerConnectionManager", ""),
    ("PeerConnectionID", "-1"),
    ("Direction", "Output"),
    ("Status", "OK"),
];

pub(super) fn de_la_conexion() -> String {
    descripcion(
        &[
            (
                "GetProtocolInfo",
                &[
                    ("Source", false, "SourceProtocolInfo"),
                    ("Sink", false, "SinkProtocolInfo"),
                ],
            ),
            (
                "GetCurrentConnectionIDs",
                &[("ConnectionIDs", false, "CurrentConnectionIDs")],
            ),
            (
                "GetCurrentConnectionInfo",
                &[
                    ("ConnectionID", true, "A_ARG_TYPE_ConnectionID"),
                    ("RcsID", false, "A_ARG_TYPE_RcsID"),
                    ("AVTransportID", false, "A_ARG_TYPE_AVTransportID"),
                    ("ProtocolInfo", false, "A_ARG_TYPE_ProtocolInfo"),
                    (
                        "PeerConnectionManager",
                        false,
                        "A_ARG_TYPE_ConnectionManager",
                    ),
                    ("PeerConnectionID", false, "A_ARG_TYPE_ConnectionID"),
                    ("Direction", false, "A_ARG_TYPE_Direction"),
                    ("Status", false, "A_ARG_TYPE_ConnectionStatus"),
                ],
            ),
        ],
        &[
            ("SourceProtocolInfo", "string"),
            ("SinkProtocolInfo", "string"),
            ("CurrentConnectionIDs", "string"),
            ("A_ARG_TYPE_ConnectionStatus", "string"),
            ("A_ARG_TYPE_ConnectionManager", "string"),
            ("A_ARG_TYPE_Direction", "string"),
            ("A_ARG_TYPE_ProtocolInfo", "string"),
            ("A_ARG_TYPE_ConnectionID", "i4"),
            ("A_ARG_TYPE_AVTransportID", "i4"),
            ("A_ARG_TYPE_RcsID", "i4"),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::super::catalogo::{Catalogo, tests::de_muestra};
    use super::*;

    fn aqui() -> Aqui {
        Aqui {
            base: "http://192.168.1.2:80".to_owned(),
            de_samsung: false,
        }
    }

    /// El texto de lo que va dentro de `Result`, ya como XML.
    fn dentro(respuesta: &str) -> String {
        let doc = Document::parse(respuesta).expect("XML");
        let suyo = doc.descendants().find(|n| n.has_tag_name("Result"));
        suyo.and_then(|n| n.text()).expect("Result").to_owned()
    }

    #[test]
    fn lo_que_se_cuenta_es_xml_aunque_el_titulo_no_ayude() {
        let c = Catalogo::de(de_muestra());
        let h = c.dentro("peliculas", 0, 10).expect("está");
        let sale = hoja(&aqui(), "Browse", &h, 7);
        let ficha = dentro(&sale);
        let doc = Document::parse(&ficha).expect("XML");
        let titulos: Vec<_> = doc
            .descendants()
            .filter(|n| n.tag_name().name() == "title")
            .filter_map(|n| n.text())
            .collect();
        assert_eq!(titulos, ["Árbol & <cía>", "Volumen 2", "Volumen 10"]);
        let suyo = doc.descendants().find(|n| n.tag_name().name() == "res");
        let suyo = suyo.expect("su dirección");
        assert_eq!(suyo.text(), Some("http://192.168.1.2:80/ver/3.mkv"));
        assert_eq!(suyo.attribute("duration"), Some("1:02:05.000"));
        let como = suyo.attribute("protocolInfo").unwrap_or_default();
        assert!(como.starts_with("http-get:*:video/x-matroska:DLNA.ORG_OP=01;"));
        assert!(sale.contains("<TotalMatches>3</TotalMatches>"), "{sale}");
        // Samsung no reconoce el nombre que usan las demás.
        let samsung = Aqui {
            de_samsung: true,
            ..aqui()
        };
        assert!(dentro(&hoja(&samsung, "Browse", &h, 7)).contains(":video/x-mkv:"));
    }

    #[test]
    fn se_entiende_lo_que_manda_una_tele_y_no_una_trampa() {
        let sobre = |dentro: &str| {
            format!(
                "<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\">\
                 <s:Body><u:Browse xmlns:u=\"{CONTENIDO}\">{dentro}</u:Browse></s:Body></s:Envelope>\0"
            )
        };
        let p = Pedido::leer(&sobre(
            "<ObjectID xmlns:dt=\"x\" dt:dt=\"string\"> 0 </ObjectID><StartingIndex>40</StartingIndex>\
             <RequestedCount>0</RequestedCount>",
        ))
        .expect("se entiende");
        assert_eq!(
            (p.accion.as_str(), p.dato("ObjectID")),
            ("Browse", Some("0"))
        );
        assert_eq!(p.tramo(), (40, POR_HOJA));
        let p = Pedido::leer(&sobre("<RequestedCount>999999</RequestedCount>")).expect("sí");
        assert_eq!(p.tramo(), (0, POR_HOJA));
        assert!(Pedido::leer("<a/>").is_none() && Pedido::leer("").is_none());
        let con_dtd = sobre("").replace("?><s", "?><!DOCTYPE a [<!ENTITY b \"c\">]><s");
        assert!(Pedido::leer(&con_dtd).is_none());
        assert!(Pedido::leer(&sobre(&"<a/>".repeat(1_000))).is_none());
    }

    #[test]
    fn las_descripciones_se_pueden_leer_y_no_nombran_nada_que_no_este() {
        let suya = aparato("Undaload (Mac de <Ana>)", "1-2");
        let doc = Document::parse(&suya).expect("XML");
        let nombre = doc
            .descendants()
            .find(|n| n.tag_name().name() == "friendlyName");
        assert_eq!(
            nombre.and_then(|n| n.text()),
            Some("Undaload (Mac de <Ana>)")
        );
        for texto in [del_contenido(), de_la_conexion()] {
            let doc = Document::parse(&texto).expect("XML");
            let de = |en: &str, cual: &str| -> Vec<String> {
                doc.descendants()
                    .filter(|n| n.tag_name().name() == cual)
                    .filter(|n| n.parent().is_some_and(|p| p.tag_name().name() == en))
                    .filter_map(|n| n.text().map(str::to_owned))
                    .collect()
            };
            let hay = de("stateVariable", "name");
            for usada in de("argument", "relatedStateVariable") {
                assert!(hay.contains(&usada), "{usada}");
            }
        }
    }

    #[test]
    fn solo_se_da_lo_que_una_tele_entiende() {
        assert_eq!(tipo_de("mkv"), Some("video/x-matroska"));
        assert_eq!(tipo_de("jpg"), Some("image/jpeg"));
        assert_eq!(tipo_de("flac"), Some("audio/flac"));
        assert_eq!(
            (tipo_de("pdf"), tipo_de("exe"), tipo_de("svg")),
            (None, None, None)
        );
    }
}
