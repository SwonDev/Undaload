//! Lo que le ha pasado a los datos de la app y la persona tiene que saber: se queda en pantalla hasta
//! que lo cierra, y si hay varios salen de uno en uno.

use std::path::{Path, PathBuf};

use rune::Tx;
use undaload_engines::guardado::{self, Apartado};
use undaload_engines::rescate::Rescate;
use undaload_engines::store::Apertura;

use crate::state::{Dialogo, State, Tono};
use crate::vista::ajustes;

/// Un percance con los datos, contado para la persona.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Percance {
    /// Qué ha pasado.
    pub titulo: &'static str,
    /// Qué queda y qué hacer.
    pub texto: String,
    /// Dónde está lo dañado, si se ha guardado.
    pub copia: Option<PathBuf>,
    /// Qué puede hacer la persona.
    pub salida: Salida,
}

/// Cómo se sale de un percance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Salida {
    /// Basta con leerlo.
    Leido,
    /// Se está arreglando: se quita solo.
    Esperar,
    /// Lo mismo, y se apunta que ya se ha contado: si no, saldría otra vez al abrir la app.
    Contado,
    /// Sin arreglo desde la app: solo se puede cerrar la app.
    Salir,
    /// Hay que decir si se descarga por una VPN; mientras, está todo parado.
    ElegirRed,
    /// Los datos no son de esta app.
    Ajenos(Toca),
}

/// Qué se puede hacer cuando los datos no son de esta app, sino de otra copia o de una versión posterior.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toca {
    /// Abrir la copia de la que son.
    AbrirLaOtra,
    /// Buscar la versión que los entiende.
    Buscar,
    /// Se está buscando o poniendo.
    Esperar,
    /// Llevar esta a donde pueda ponerse al día.
    Colocar,
    /// Nada desde aquí: solo salir.
    Salir,
}

/// Cómo se leyeron los ajustes al arrancar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ajustes {
    /// Bien, o era la primera vez.
    Sanos,
    /// Dañados: valen los de antes del último cambio.
    DeAntes,
    /// Dañados y sin otros: han vuelto a los de fábrica.
    DeFabrica,
}

/// Lo que hay que contar de una base que no estaba bien al abrirla. Si no se ha perdido nada, basta
/// con un aviso.
pub fn de_la_base(s: &mut State, apertura: Apertura) {
    textos! { const INTACTOS: &str = t!("Los archivos que has descargado no se han tocado."); }
    let percance = match apertura {
        Apertura::Sana => return,
        Apertura::Reparada(Rescate { entera: true, .. }) => {
            s.avisar(
                Tono::Bien,
                t!("Tu lista de descargas estaba dañada y ya está arreglada. No falta nada"),
            );
            return;
        }
        Apertura::Reparada(rescate) => Percance {
            titulo: t!("Tu lista de descargas estaba dañada"),
            texto: tf!(
                "He salvado todo lo que se podía leer{}. Puede faltar algo de lo último que hiciste, \
                 o volver algo que habías quitado. {INTACTOS}",
                if rescate.de_la_copia > 0 {
                    t!(" y lo demás ha salido de la última copia, que se hace cada día")
                } else {
                    ""
                }
            ),
            copia: rescate.copia,
            salida: Salida::Leido,
        },
        Apertura::DeCero(copia) => Percance {
            titulo: t!("No se ha podido leer tu lista de descargas"),
            texto: tf!(
                "Empieza vacía. Los torrents y lo que tuvieras a medias vuelven solos en un par de \
                 minutos; las notas de por dónde ibas y los límites de cada uno, no. {INTACTOS}"
            ),
            copia,
            salida: Salida::Leido,
        },
    };
    s.percances.push(percance);
}

/// Lo que hay que contar de los archivos de la persona que no se han podido leer. Dice si hay algo nuevo.
pub(crate) fn de_lo_apartado(s: &mut State) -> bool {
    let suyos = |r: &Path| {
        let ajustes = s.entorno.junto_a_ajustes("ajustes.json");
        ajustes.is_some_and(|a| a.parent().is_some_and(|c| r.starts_with(c)))
    };
    let nuevos: Vec<Percance> = guardado::apartados(suyos)
        .into_iter()
        .filter_map(de_uno_apartado)
        .collect();
    let hay = !nuevos.is_empty();
    s.percances.extend(nuevos);
    hay
}

/// Nada si no es algo que haya puesto la persona, como un recuerdo que se rehace solo. Los ajustes se cuentan aparte.
fn de_uno_apartado(a: Apartado) -> Option<Percance> {
    let titulo = match a.era.file_name()?.to_str()? {
        "directas.json" | "videos.json" => t!("No se ha podido leer tu lista de descargas"),
        "seguidos.json" => t!("No se han podido leer las series que sigues"),
        "podcast.json" => t!("No se han podido leer los pódcast y las emisoras que sigues"),
        "compras.json" => t!("No se han podido leer tus compras"),
        "casa.json" => t!("No se han podido leer tus aparatos de casa"),
        "servidores.json" => t!("No se han podido leer tus servidores de eD2k"),
        "lectura.json" => t!("No se han podido leer los marcadores de tus cómics"),
        _ => return None,
    };
    let texto = if a.recuperado {
        t!("He vuelto a lo que había antes del último cambio.")
    } else {
        t!("Empieza de nuevo.")
    };
    let texto = if a.esta.is_some() {
        format!(
            "{texto} {}",
            t!("Lo dañado no se ha borrado: está guardado aparte.")
        )
    } else {
        texto.to_owned()
    };
    Some(Percance {
        titulo,
        texto,
        copia: a.esta,
        salida: Salida::Leido,
    })
}

/// La app no ha podido abrir sus datos por algo que no es un daño.
pub fn sin_datos(s: &mut State, motivo: &str) {
    let motivo = sin_jerga(motivo);
    s.percances.push(Percance {
        titulo: t!("No puedo abrir tus datos"),
        texto: tf!(
            "{motivo}. Tus datos siguen donde estaban y no los he tocado, pero hasta que se arregle no puedo \
             enseñar tus descargas ni guardar nada. Suele ser que el disco está lleno o que falta \
             permiso para su carpeta. Arréglalo y vuelve a abrir Undaload."
        ),
        copia: None,
        salida: Salida::Salir,
    });
}

/// Los datos no son de esta app: `de_quien` son. Lo demás se dice siempre igual, y no hay forma de seguir sin salir de aquí.
pub(crate) fn ajenos(de_quien: &str, toca: Toca) -> Percance {
    let intactos = t!("No los he abierto ni los he tocado, para no estropearlos.");
    Percance {
        titulo: t!("Tus datos son de otra Undaload"),
        texto: format!("{de_quien} {intactos}"),
        copia: None,
        salida: Salida::Ajenos(toca),
    }
}

/// Los ha dejado una versión posterior a esta, que no sabe lo que hay dentro.
fn de_la_posterior(toca: Toca) -> Percance {
    ajenos(t!("Los ha dejado una versión más nueva que esta."), toca)
}

/// Lo dice, y deja ir a por ella.
pub fn de_una_posterior(s: &mut State) {
    s.percances.push(de_la_posterior(Toca::Buscar));
}

/// Cuenta en el mismo cuadro cómo va lo de encontrar la versión de los datos. Dice si es lo que se está enseñando.
pub(crate) fn contar_la_busqueda(s: &mut State) -> bool {
    use crate::al_dia::Gesto;
    let (dicho, gesto) = crate::al_dia::resumen(s);
    let Some(p) = s.percances.first_mut() else {
        return false;
    };
    // Con los datos de otra copia no hay nada que buscar.
    let es_por_la_version = matches!(
        p.salida,
        Salida::Ajenos(Toca::Buscar | Toca::Esperar | Toca::Colocar)
    );
    if !es_por_la_version {
        return false;
    }
    *p = de_la_posterior(match gesto {
        Gesto::Esperar => Toca::Esperar,
        Gesto::Colocar => Toca::Colocar,
        _ => Toca::Buscar,
    });
    p.texto = format!("{}\n\n{dicho}", p.texto);
    true
}

/// La persona ha elegido la salida que tocaba.
pub(crate) fn con_los_ajenos(s: &mut State, tx: &mut Tx, toca: Toca) {
    match toca {
        Toca::AbrirLaOtra => crate::de_otra::abrir(s, tx),
        Toca::Buscar => crate::al_dia::a_por_la_de_los_datos(s),
        Toca::Colocar => crate::al_dia::pasar_a_aplicaciones(s),
        Toca::Esperar => {}
        Toca::Salir => tx.quit(),
    }
}

/// Lo que añade la base de datos, en inglés y para quien programa, dicho en español; lo que no se
/// reconoce queda solo en el diario.
fn sin_jerga(motivo: &str) -> String {
    let Some((que, detalle)) = motivo.split_once(": ") else {
        return motivo.to_owned();
    };
    let causa = [
        ("disk I/O error", t!("el disco no responde bien")),
        ("disk is full", t!("no queda sitio en el disco")),
        ("unable to open", t!("no se puede leer su archivo")),
        (
            "readonly database",
            t!("no hay permiso para escribir en él"),
        ),
        ("permission denied", t!("no hay permiso para abrirlo")),
        ("is locked", t!("otra app lo está usando")),
    ]
    .into_iter()
    .find(|(jerga, _)| detalle.to_lowercase().contains(&jerga.to_lowercase()));
    undaload_sistema::diario::anotar("datos", motivo);
    match causa {
        Some((_, causa)) => format!("{que}: {causa}"),
        None => que.to_owned(),
    }
}

/// Los ajustes estaban dañados.
pub fn de_los_ajustes(s: &mut State, como: Ajustes) {
    let (titulo, texto, salida) = match como {
        Ajustes::Sanos => return,
        Ajustes::DeAntes => (
            t!("Tus ajustes estaban dañados"),
            t!(
                "He vuelto a los que tenías antes del último cambio. Mira en Ajustes que la VPN y la \
             búsqueda privada estén como quieres."
            ),
            Salida::Leido,
        ),
        Ajustes::DeFabrica => (
            t!("¿Descargas por una VPN?"),
            t!(
                "Tus ajustes estaban dañados y han vuelto a los de fábrica. Por si usabas una VPN, los \
             torrents, eD2k y las demás descargas están en pausa: así nadie ve tu dirección. La \
             búsqueda privada también ha quedado apagada."
            ),
            Salida::ElegirRed,
        ),
    };
    s.percances.push(Percance {
        titulo,
        texto: texto.to_owned(),
        copia: None,
        salida,
    });
}

/// Lleva a Ajustes a elegir la VPN. Hasta que se elija sigue todo en pausa.
pub fn elegir_vpn(s: &mut State) {
    cerrar(s);
    ajustes::abrir_por(s, ajustes::Apartado::Conexion);
    s.selectores.abierto = Some("red");
}

/// Descarga sin VPN desde ahora.
pub fn seguir_sin_vpn(s: &mut State) {
    cerrar(s);
    crate::runtime::elegir_red(s, None);
}

/// Enseña el siguiente si no hay otro cuadro abierto. Dice si ha cambiado algo.
pub fn ensenar(s: &mut State) -> bool {
    let toca = s.dialogo.is_none() && !s.percances.is_empty();
    if toca {
        s.abrir(Dialogo::Percance);
    }
    toca
}

/// Los datos no están abiertos, y sin ellos la app no conecta nada: cómo va la conexión no se puede decir.
pub(crate) fn sin_abrirlos(s: &State) -> bool {
    let salida = s.percances.first().map(|p| p.salida);
    match salida {
        Some(Salida::Salir | Salida::Ajenos(_)) => true,
        // Si es que se están abriendo, acaba enseguida: quitarlo y ponerlo movería el lateral.
        Some(Salida::Esperar) => s.abriendo.is_none(),
        _ => false,
    }
}

/// La persona lo ha leído.
pub fn cerrar(s: &mut State) {
    s.dialogo = None;
    if !s.percances.is_empty() && s.percances.remove(0).salida == Salida::Contado {
        s.al_dia.vuelta_contada();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rescate(entera: bool, de_la_copia: usize) -> Rescate {
        Rescate {
            copia: Some("/datos/undaload.danada-1.db".into()),
            filas: 10,
            de_la_copia,
            entera,
        }
    }

    #[test]
    fn el_motivo_se_dice_en_espanol_o_se_calla() {
        let abrir = "No se puede abrir el registro de descargas";
        assert_eq!(
            sin_jerga(&format!("{abrir}: disk I/O error")),
            format!("{abrir}: el disco no responde bien")
        );
        assert_eq!(sin_jerga(&format!("{abrir}: malformed schema (1)")), abrir);
        assert_eq!(sin_jerga(abrir), abrir);
    }

    #[test]
    fn se_cuenta_lo_que_falta_y_se_queda_hasta_cerrarlo() {
        let mut s = State::default();
        de_la_base(&mut s, Apertura::Sana);
        assert!(!ensenar(&mut s) && s.aviso.is_none());
        de_la_base(&mut s, Apertura::Reparada(rescate(true, 0)));
        assert!(
            s.percances.is_empty() && s.aviso.is_some(),
            "basta un aviso"
        );

        de_la_base(&mut s, Apertura::Reparada(rescate(false, 3)));
        assert!(s.percances[0].texto.contains("última copia"));
        assert!(s.percances[0].copia.is_some());
        de_los_ajustes(&mut s, Ajustes::DeFabrica);
        assert!(ensenar(&mut s));
        // Otro cuadro que se abra encima no se lo lleva.
        s.dialogo = None;
        assert!(ensenar(&mut s));
        assert_eq!(s.percances.len(), 2);
        cerrar(&mut s);
        assert!(s.dialogo.is_none() && s.percances.len() == 1);
        assert!(s.percances[0].texto.contains("VPN"));
        cerrar(&mut s);
        assert!(!ensenar(&mut s));
    }

    #[test]
    fn de_lo_que_no_se_lee_se_cuenta_lo_de_la_persona_y_dice_donde_esta() {
        let de = |nombre: &str, recuperado| {
            de_uno_apartado(Apartado {
                era: Path::new("/datos").join(nombre),
                esta: Some("/datos/x.corrupto-1.json".into()),
                recuperado,
            })
        };
        let casa = de("casa.json", false).expect("se cuenta");
        assert!(casa.titulo.contains("aparatos de casa"));
        assert!(casa.texto.contains("de nuevo") && casa.texto.contains("aparte"));
        assert!(casa.copia.is_some());
        let series = de("seguidos.json", true).expect("se cuenta");
        assert!(series.texto.contains("antes del último cambio"));
        // Los ajustes ya tienen el suyo, y lo que se rehace solo no hay que contarlo.
        assert!(de("ajustes.json", false).is_none() && de("fuentes.json", false).is_none());
    }
}
