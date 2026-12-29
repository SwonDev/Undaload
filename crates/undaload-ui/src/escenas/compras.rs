//! Escenas de lo comprado en itch.io. Los juegos, sus autores y las portadas son inventados.

use std::path::PathBuf;

use undaload_engines::apps::Puesta;
use undaload_engines::programa::{App, Mirado, Trae};
use undaload_engines::store::Descarga;
use undaload_engines::verificacion::Resumen;
use undaload_engines::{EngineKind, EstadoDescarga, Transferencia};
use undaload_sources::compras::{Archivo, Compra, Fallo, Para, Tipo, Version};
use undaload_sources::cuentas::{Clave, Sitio};

use crate::biblioteca;
use crate::compras::{self, Copia, Cuadro, Encargo, Mal, Salud, entrar};
use crate::programas::visto;
use crate::state::{Dialogo, State, Verificacion};

const AHORA: i64 = 1_798_000_000;

fn archivo(id: u64, nombre: &str, para: &[Para], mib: u64, version: &str) -> Archivo {
    Archivo {
        id,
        nombre: nombre.into(),
        titulo: None,
        tamano: Some(mib << 20),
        para: para.to_vec(),
        tipo: Tipo::Principal,
        demo: false,
        fuera: false,
        version: Version::Numerada {
            id,
            numero: 1,
            dicha: Some(version.into()),
        },
    }
}

fn dentro(s: &mut State) {
    s.compras.cliente = Some("de-muestra");
    s.preferencias
        .cuentas
        .insert(Sitio::Itch.id().into(), "ola_marina".into());
    if let Ok(clave) = Clave::nueva("de-muestra") {
        s.entorno.cuentas().poner(Sitio::Itch, clave);
    }
}

fn ir(s: &mut State) {
    // Reciente: al llegar no se pregunta nada.
    s.compras.registro.leida = Some(crate::consultor::ahora());
    biblioteca::ir(s, biblioteca::Sitio::Compras);
}

const LISTA: [(&str, &str, &[Para]); 12] = [
    (
        "El faro sumergido",
        "Autora Marina",
        &[Para::Mac, Para::Windows],
    ),
    (
        "Níquel",
        "Dos Gatos",
        &[Para::Mac, Para::Windows, Para::Linux],
    ),
    ("Jardín de óxido", "Taller Nube", &[Para::Windows]),
    ("Cartas a la marea", "Autora Marina", &[Para::Mac]),
    (
        "La última estación de tren antes de que se haga de día",
        "Colectivo Andén",
        &[Para::Mac, Para::Windows, Para::Linux, Para::Android],
    ),
    ("Pequeño planeta", "Dos Gatos", &[]),
    ("Bruma", "Estudio Tilde", &[Para::Windows, Para::Linux]),
    ("Seis cuerdas", "Taller Nube", &[Para::Mac, Para::Windows]),
    ("Kilómetro cero", "Colectivo Andén", &[Para::Mac]),
    ("Zarza", "Estudio Tilde", &[Para::Windows]),
    ("Banda sonora de Níquel", "Dos Gatos", &[]),
    (
        "Fonda del fin del mundo",
        "Autora Marina",
        &[Para::Mac, Para::Windows],
    ),
];

/// La lista, con cada cosa en un estado.
pub(super) fn lista(s: &mut State) {
    dentro(s);
    let mut n = 0;
    s.compras.registro.lista = LISTA
        .iter()
        .map(|(titulo, autor, para)| {
            n += 1;
            Compra {
                llave: n + 1_000,
                juego: n,
                titulo: (*titulo).into(),
                autor: (*autor).into(),
                web: "https://autora.itch.io/juego".into(),
                caratula: (n % 6 != 0).then(|| super::juegos::portada(s, titulo)),
                es_juego: n != 11,
                para: para.to_vec(),
                cuando: Some(AHORA - 86_400 * 40 * n as i64),
            }
        })
        .collect();
    let mut musica = archivo(12, "faro-ost.zip", &[], 212, "1.0");
    musica.tipo = Tipo::Extra;
    musica.titulo = Some("Banda sonora".into());
    let mut fuera = archivo(13, "faro.tar", &[Para::Linux], 0, "1.0");
    (fuera.fuera, fuera.tamano) = (true, None);
    let faro = vec![
        archivo(10, "faro-mac.zip", &[Para::Mac], 640, "1.4.2"),
        archivo(11, "faro-win.zip", &[Para::Windows], 702, "1.4.2"),
        musica,
        fuera,
    ];
    let de = |juego: u64, version: &str| {
        archivo(juego * 10, "juego-mac.zip", &[Para::Mac], 300, version)
    };
    let r = &mut s.compras.registro;
    r.archivos.insert(1, faro.clone());
    for juego in [2, 4, 8, 9] {
        r.archivos.insert(juego, vec![de(juego, "2.0")]);
    }
    let copia = |juego: u64, a: Archivo, salud| Copia {
        juego,
        ruta: PathBuf::from(format!(
            "/Volumes/Copias/itch.io/Juego {juego}/{}",
            a.nombre
        )),
        descarga: format!("directa:copia-{juego}"),
        tamano: a.tamano.unwrap_or_default(),
        sha256: String::new(),
        cuando: AHORA - 86_400 * juego as i64,
        archivo: a,
        salud,
    };
    let mut vieja = de(4, "1.9");
    vieja.version = Version::Numerada {
        id: 1,
        numero: 1,
        dicha: Some("1.9".into()),
    };
    r.copias = vec![
        copia(1, faro[0].clone(), Salud::Bien),
        copia(4, vieja, Salud::Bien),
        copia(8, de(8, "2.0"), Salud::Falta),
        copia(9, de(9, "2.0"), Salud::Bien),
    ];
    ya_instalada(s, 0, "El faro sumergido");
    ya_instalada(s, 1, "Cartas a la marea");
    let r = &mut s.compras.registro;
    let bajando = "directa:compra-2".to_owned();
    r.encargos.push(Encargo {
        juego: 2,
        archivo: de(2, "2.0"),
        descarga: bajando.clone(),
    });
    s.transferencias.push(Transferencia {
        velocidad: Some(8_400_000),
        tamano: Some(300 << 20),
        ..super::recordar::bajada(&bajando, EngineKind::Directa, "juego-mac.zip", 43.0)
    });
    ir(s);
}

/// La copia número `cual` está limpia y trae una app que ya se instaló.
fn ya_instalada(s: &mut State, cual: usize, nombre: &str) {
    let c = s.compras.registro.copias[cual].clone();
    let identificador = format!("io.itch.muestra{cual}");
    s.registro.push(Descarga {
        infohash: c.descarga.clone(),
        nombre: c.archivo.nombre.clone(),
        motor: EngineKind::Directa,
        estado: EstadoDescarga::Completada,
        progreso: 100.0,
        tamano: Some(c.tamano),
        ruta: Some(c.ruta.display().to_string()),
    });
    s.verificaciones.insert(
        c.descarga.clone(),
        Verificacion::Hecha(Resumen {
            analizados: 1,
            ..Resumen::default()
        }),
    );
    let trae = Mirado {
        paquete: PathBuf::new(),
        suelta: false,
        trae: Trae::App(Box::new(App {
            nombre: nombre.into(),
            identificador,
            version: None,
            firma: None,
            no_cuadra: false,
            equipo: None,
            procesadores: None,
            minimo: None,
            permisos: Vec::new(),
            ocupa: c.tamano,
        })),
        cosas: Vec::new(),
        mas: 0,
        icono: None,
    };
    let puesta = Puesta {
        ruta: format!("/Applications/{nombre}.app").into(),
        version: None,
        equipo: None,
    };
    visto::de_muestra(s, &c.descarga, trae, Some(puesta));
}

/// Varias elegidas para guardarlas.
pub(super) fn elegidas(s: &mut State) {
    lista(s);
    s.compras.elegidas = [1, 4, 7].into();
}

/// La ficha de uno guardado a medias.
pub(super) fn ficha(s: &mut State) {
    lista(s);
    compras::abrir(s, Some(1));
}

/// La de uno del que hay versión nueva.
pub(super) fn ficha_nueva(s: &mut State) {
    lista(s);
    compras::abrir(s, Some(4));
}

/// Sin haber entrado.
pub(super) fn sin_entrar(s: &mut State) {
    s.compras.cliente = Some("de-muestra");
    biblioteca::ir(s, biblioteca::Sitio::Compras);
}

/// Esperando a que la persona diga que sí en el navegador.
pub(super) fn entrando(s: &mut State) {
    sin_entrar(s);
    s.dialogo = Some(Dialogo::Compras(Cuadro::Entrar {
        espera: Some(entrar::Espera::nueva(0).0),
        fallo: None,
    }));
}

/// No se ha podido entrar.
pub(super) fn no_entra(s: &mut State) {
    sin_entrar(s);
    s.dialogo = Some(Dialogo::Compras(Cuadro::Entrar {
        espera: None,
        fallo: Some(t!("itch.io no ha contestado. Vuelve a intentarlo cuando quieras").into()),
    }));
}

/// Leyendo la lista por primera vez.
pub(super) fn cargando(s: &mut State) {
    dentro(s);
    s.compras.leyendo = true;
    biblioteca::ir(s, biblioteca::Sitio::Compras);
}

/// Nada comprado.
pub(super) fn nada(s: &mut State) {
    dentro(s);
    ir(s);
}

/// itch.io ya no acepta la sesión, y se sigue viendo lo que se sabía.
pub(super) fn caducada(s: &mut State) {
    lista(s);
    s.compras.fallo = Some(Mal::Tienda(Fallo::Fuera));
}

/// Qué se guarda y dónde.
pub(super) fn guardar(s: &mut State) {
    lista(s);
    s.preferencias.compras.extras = true;
    s.preferencias.compras.para = [Para::Mac, Para::Windows].into();
    // Una carpeta que existe en cualquier Mac: así se sabe cuánto queda, sin mirar las de la persona.
    s.dialogo = Some(Dialogo::Compras(Cuadro::Guardar {
        juegos: vec![1, 4, 8, 9],
        carpeta: Some("/Users/Shared/Copias/itch.io".into()),
    }));
}

/// Aún preguntando por los archivos, y con su disco quitado.
pub(super) fn guardar_sin_disco(s: &mut State) {
    lista(s);
    s.dialogo = Some(Dialogo::Compras(Cuadro::Guardar {
        juegos: (1..=12).collect(),
        carpeta: Some("/Volumes/Disco de copias/Undaload/itch.io".into()),
    }));
}
