//! Cada fallo, con su salida: pasa por todas las situaciones y todas las causas que da la app y comprueba que
//! de cada cosa que va mal sale un botón que se puede pulsar. Con `UNDALOAD_TABLA=ruta` escribe la tabla.

use std::collections::{BTreeMap, BTreeSet};

use undaload_engines::salud::CausaFallo;

use super::matriz::{ID, cuenta, todas};
use super::salida::salida;
use super::*;
use crate::motivo::Motivo;

/// Lo que dicen los motores, uno de cada: las causas del entorno, y lo que solo sabe la web, el vídeo o eD2k.
const DE_SU_MOTOR: [(EngineKind, &str); 16] = [
    (
        EngineKind::Directa,
        "El archivo no está en ese enlace (error 404)",
    ),
    (
        EngineKind::Directa,
        "Hugging Face pide una cuenta para descargar esto",
    ),
    (
        EngineKind::Directa,
        "Pixeldrain pide un captcha o ha llegado a su límite para ese archivo",
    ),
    (
        EngineKind::Directa,
        "Ese elemento de Internet Archive tiene varios archivos: abre la página y copia el enlace del que quieras",
    ),
    (
        EngineKind::Directa,
        "Lo descargado no coincide con la huella que publica su autor",
    ),
    (
        EngineKind::Video,
        "Tiene protección de copia (DRM) y no se puede descargar",
    ),
    (
        EngineKind::Video,
        "Requiere iniciar sesión en la página, y Undaload no usa cuentas",
    ),
    (EngineKind::Video, "No se pudo leer el vídeo"),
    (
        EngineKind::Amule,
        "eD2k no puede leer o escribir lo que lleva descargado. Quítala y vuelve a pedirla",
    ),
    (
        EngineKind::Amule,
        "eD2k la ha parado y no dice por qué. Prueba a continuar",
    ),
    (EngineKind::Rqbit, "No se pudo continuar el torrent"),
    (
        EngineKind::Rqbit,
        "Falló el disco o la conexión. Pulsa Reintentar",
    ),
    (EngineKind::Rqbit, "Se cortó la conexión. Pulsa Reintentar"),
    (
        EngineKind::Rqbit,
        "Se ha parado sin decir por qué. Pulsa Reintentar",
    ),
    (
        EngineKind::Directa,
        "Pide usuario y contraseña: archivos.example",
    ),
    (EngineKind::Video, undaload_engines::video::YA_NO_ESTA),
];

const DEL_ENTORNO: [CausaFallo; 8] = [
    CausaFallo::DiscoLleno,
    CausaFallo::VolumenDesconectado,
    CausaFallo::CarpetaSoloLectura,
    CausaFallo::CarpetaAusente,
    CausaFallo::RedCaida,
    CausaFallo::Servidor,
    CausaFallo::AtascadoMetadatos,
    CausaFallo::AtascadoUltimoTrozo,
];

/// Pone en `s` lo que el motor diría de una parada por `dicho`.
fn con_motivo(s: &mut State, dicho: &str, motor: EngineKind) {
    let id = || ID.to_owned();
    s.motivos = [(id(), dicho.to_owned())].into();
    let causa = CausaFallo::clasificar_texto(dicho, None);
    s.causas = [(id(), causa)].into();
    s.caducadas = dicho
        .contains("ese enlace (error")
        .then(id)
        .into_iter()
        .collect();
    s.faltas.clear();
    if dicho.contains("cuenta para") {
        let falta = undaload_sources::cuentas::Falta::de_clave("huggingface:sin-cuenta");
        s.faltas.extend(falta.map(|f| (id(), (f, None))));
    }
    s.en_la_puerta.clear();
    if dicho.starts_with("Pide usuario") {
        let puerta = undaload_engines::directa::Puerta {
            origen: "https://archivos.example".to_owned(),
            que: undaload_engines::directa::Pega::Faltan,
        };
        s.en_la_puerta.insert(id(), puerta);
    }
    s.ed2k.clear();
    if dicho.contains("no puede leer o escribir") {
        let averiada = undaload_engines::amule::DeEd2k {
            fase: Some(FaseEd2k::Averiada),
            ..Default::default()
        };
        s.ed2k.insert(id(), averiada);
    }
    let de_web = matches!(motor, EngineKind::Directa | EngineKind::Video);
    let suya = de_web && causa == CausaFallo::Otro;
    s.paginas_del_fallo = suya
        .then(|| (id(), "https://ejemplo.org/".to_owned()))
        .into_iter()
        .filter(|_| s.caducadas.is_empty() && s.faltas.is_empty() && s.en_la_puerta.is_empty())
        .collect();
}

/// Lo que la app no ha podido arreglar sola, con lo que se ofrece al lado.
fn averias() -> Vec<(&'static str, &'static str)> {
    use undaload_engines::componentes::Componente;
    use undaload_engines::salud::{Arreglo, Averia};
    let todas = [
        (
            "El disco externo no está",
            Arreglo::EsperarVolumen("Cine".into()),
        ),
        (
            "No se puede escribir en la carpeta de descargas",
            Arreglo::RevisarPermisos("/x".into()),
        ),
        ("El disco está lleno", Arreglo::PausarPorDiscoLleno),
        (
            "La carpeta de descargas ya no existe",
            Arreglo::RecrearCarpetaDescargas,
        ),
        (
            "El puerto de los torrents está ocupado",
            Arreglo::CambiarPuerto,
        ),
        ("eD2k no arranca", Arreglo::RelanzarAmuled),
        (
            "La lista de descargas está dañada",
            Arreglo::RecuperarBaseDatos,
        ),
        (
            "La sesión de torrents está dañada",
            Arreglo::ReconstruirSesionRqbit,
        ),
        (
            "A un torrent le falta un archivo",
            Arreglo::RecomprobarTorrent(ID.into()),
        ),
        (
            "Un componente no va (antivirus, reproductor, extractor de vídeo…)",
            Arreglo::RepararComponente(Componente::Antivirus),
        ),
        (
            "Vuelve a haber sitio y lo parado no sigue",
            Arreglo::ReanudarTrasEspacio,
        ),
    ];
    let de = |(que, accion)| {
        let averia = Averia {
            que: String::new(),
            arreglada: false,
            accion: Some(accion),
        };
        let boton = crate::vista::ajustes::nombre_de(&averia.remedio());
        (que, boton)
    };
    todas.into_iter().map(de).collect()
}

fn va_mal(s: &State, f: &Fila) -> Option<String> {
    let frases = frases(s, f, Hueco::Columna);
    let mala = frases
        .iter()
        .find(|x| matches!(x.tinte, Tinte::Aviso | Tinte::Atasco | Tinte::Mal));
    mala.map(|x| x.texto.clone())
}

/// Lo que se dice sin lo que cambia de una a otra: porcentajes y nombres.
fn llano(dicho: &str) -> String {
    let sin = dicho.split(" · ").next().unwrap_or(dicho);
    sin.replace("trampa.exe", "…")
        .replace("raro.bin", "…")
        .replace("enorme.iso", "…")
}

#[test]
fn ningun_fallo_se_queda_sin_salida() {
    let mut tabla: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
    let mut apuntar = |clase: &str, dicho: &str, boton: &str| {
        let suyos = tabla.entry((clase.to_owned(), llano(dicho))).or_default();
        suyos.insert(boton.to_owned());
    };
    // Las del entorno le pasan a cualquiera; las demás, a las de su motor.
    let causas: Vec<(Option<EngineKind>, String)> = DEL_ENTORNO
        .iter()
        .map(|c| (None, c.mensaje_usuario(None)))
        .chain(DE_SU_MOTOR.iter().map(|(m, d)| (Some(*m), (*d).to_owned())))
        .collect();
    let mut malas = 0;
    // El estado de la matriz es prestado: las causas se ponen en otro igual.
    let mut otro = State::default();
    todas(|s, f| {
        let mut comprobar = |s: &State, motor: &str| {
            let Some(dicho) = va_mal(s, f) else { return };
            malas += 1;
            let caso = format!("«{dicho}» {}", cuenta(s, f));
            let que = salida(s, f).unwrap_or_else(|| panic!("sin salida: {caso}"));
            let suyas = opciones(s, f);
            let o = ofrece(&suyas, que).unwrap_or_else(|| panic!("{que:?} no se ofrece: {caso}"));
            apuntar(motor, &dicho, o.nombre.trim_end_matches('…'));
        };
        comprobar(s, "Una descarga");
        let con_causa = matches!(
            f.estado,
            EstadoDescarga::Error | EstadoDescarga::Descargando
        );
        if !con_causa
            || !f.viva
            || f.comprobando
            || f.progreso > 50.0
            || !s.verificaciones.is_empty()
            // Lo propio no baja de ningún sitio.
            || s.propias.contains(ID)
        {
            return;
        }
        otro.propias.clone_from(&s.propias);
        otro.en_disco.clone_from(&s.en_disco);
        for (_, dicho) in causas
            .iter()
            .filter(|(m, _)| m.is_none_or(|m| m == f.motor && f.estado == EstadoDescarga::Error))
        {
            con_motivo(&mut otro, dicho, f.motor);
            comprobar(&otro, "Una descarga");
        }
    });
    assert!(malas > 3_000, "{malas}");

    for (fallo, boton) in crate::altas::salidas_de_muestra() {
        apuntar("Lo que se está añadiendo", &fallo, boton);
    }
    for (que, boton) in averias() {
        apuntar("Una avería de la app", que, boton);
    }
    {
        use undaload_sources::cuentas::{Falta, Que, Sitio};
        let faltas = [
            Que::SinCuenta,
            Que::Caducada,
            Que::SinPermiso,
            Que::Condiciones,
            Que::PorAprobar,
            Que::Callada,
        ];
        for sitio in Sitio::TODOS {
            for que in faltas {
                let falta = Falta { sitio, que };
                let boton = crate::cuentas::arreglo(falta);
                apuntar("Lo que pide una cuenta", &falta.frase(), boton);
            }
        }
    }
    for m in [
        Motivo::SinFuentes,
        Motivo::SinEpisodios,
        Motivo::SinNadie,
        Motivo::SinIdioma("español"),
        Motivo::NoCabe,
        Motivo::SinCopias,
    ] {
        let boton = m.salida().unwrap_or_else(|| panic!("sin salida: {m:?}"));
        apuntar("Lo que se sigue", &m.frase(), boton.nombre());
    }
    // Que el último saliera ayer no es un fallo.
    for m in [Motivo::Ultimo(3), Motivo::Esperando, Motivo::SinObrasNuevas] {
        assert_eq!(m.salida(), None);
    }

    if let Ok(ruta) = std::env::var("UNDALOAD_TABLA") {
        let filas: Vec<String> = tabla
            .iter()
            .map(|((clase, dicho), botones)| {
                let botones: Vec<&str> = botones.iter().map(String::as_str).collect();
                format!("| {clase} | {dicho} | {} |", botones.join(" o "))
            })
            .collect();
        std::fs::write(ruta, filas.join("\n")).expect("tabla");
    }
}

/// Lo que lleva a otro sitio no promete lo que no puede: cada causa, con el suyo.
#[test]
fn cada_causa_lleva_a_lo_que_la_arregla() {
    let f = Fila {
        id: ID.into(),
        nombre: "Metropolis.1927.1080p.mkv".into(),
        con_su_nombre: false,
        proyecto: None,
        dice: None,
        progreso: 34.0,
        estado: EstadoDescarga::Error,
        tamano: Some(1),
        velocidad: None,
        subida: None,
        subido: None,
        pares: None,
        restante: None,
        comprobando: false,
        motor: EngineKind::Rqbit,
        ruta: Some("/tmp/x/Metropolis".into()),
        viva: true,
        espera_turno: false,
    };
    let de = |motor: EngineKind, dicho: &str| {
        let mut s = State::default();
        let f = Fila { motor, ..f.clone() };
        con_motivo(&mut s, dicho, motor);
        let que = salida(&s, &f).unwrap_or_else(|| panic!("{dicho}: {:?}", situacion(&s, &f)));
        let suyas = opciones(&s, &f);
        ofrece(&suyas, que).map(|o| o.nombre.clone())
    };
    let causa = |c: CausaFallo| de(EngineKind::Rqbit, &c.mensaje_usuario(None));
    let nombres: Vec<Option<String>> = DEL_ENTORNO.into_iter().map(causa).collect();
    let nombres: Vec<&str> = nombres.iter().flatten().map(String::as_str).collect();
    assert_eq!(
        nombres,
        [
            "Hacer sitio",
            "Ya está conectado",
            "Ver la carpeta",
            "Crear la carpeta y seguir",
            "Probar ahora",
            "Probar ahora",
            "Buscar otra",
            "Buscar otra",
        ]
    );
    let suyo = |i: usize| {
        let (motor, dicho) = DE_SU_MOTOR[i];
        de(motor, dicho).expect("sale algo")
    };
    assert_eq!(suyo(0), "Pegar otro enlace…");
    assert_eq!(suyo(1), "Conectar tu cuenta");
    assert_eq!(suyo(14), "Entrar");
    // Lo que su web ha quitado no se reintenta.
    assert_eq!(suyo(15), "Buscar otra");
    let mut s = State::default();
    let grande = Fila {
        motor: EngineKind::Directa,
        ..f.clone()
    };
    let en_fat =
        "no se pudo escribir en /tmp/x: ese disco no admite archivos de más de 4 GB: usa otro";
    con_motivo(&mut s, en_fat, EngineKind::Directa);
    assert_eq!(super::en_dos_palabras(&s, &grande), "No cabe en su disco");
    // Donde no cabe tampoco cabrá al repetirla: su aviso ofrece además otra carpeta.
    s.entorno.descargas = Some("/tmp".into());
    let mut ofrece_ahi = Vec::new();
    crate::errores::de_la_descarga(&s, &grande, &mut ofrece_ahi);
    let nombres: Vec<&str> = ofrece_ahi.iter().map(|a| a.nombre()).collect();
    assert_eq!(nombres[..2], ["Reintentar", "Elegir otra carpeta"]);
    // La causa la dice quien falla, no su frase: el que no se encuentra es el proxy.
    let mut s = State::default();
    let suya = Fila {
        motor: EngineKind::Directa,
        ..f.clone()
    };
    let motivo =
        "No hay conexión: no se encuentra el servidor del proxy. Seguirá sola cuando se pueda.";
    con_motivo(&mut s, motivo, EngineKind::Directa);
    s.causas = [(ID.to_owned(), CausaFallo::RedCaida)].into();
    assert_eq!(super::en_dos_palabras(&s, &suya), "Sin conexión");
    assert_eq!(super::marcha(&s, &suya), None);
    // Repetir un captcha o un DRM no arregla nada: se va a donde se ve.
    assert_eq!(
        (suyo(2), suyo(5)),
        ("Abrir su página".into(), "Abrir su página".into())
    );
    assert_eq!(
        (suyo(8), suyo(11)),
        ("Pedirla de nuevo".into(), "Reintentar".into())
    );
}
