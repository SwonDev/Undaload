//! Avisos proactivos: de lo que la app ya sabe, qué merece decirle a la persona sin que
//! pregunte. Son reglas fijas: no llaman al modelo, que así no tiene que cargarse para avisar, y
//! los nombres que llevan son solo para enseñarlos.
//!
//! Quien llama entrega en [`Hechos`] únicamente lo que aún no se ha contado y enseña uno cada vez.

/// Con menos espacio libre que esto se avisa aunque no haya nada bajando.
pub const DISCO_JUSTO: u64 = 5 << 30;

/// Lo que la app sabe y puede merecer un aviso.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hechos {
    /// Bytes libres donde caen las descargas, si se sabe.
    pub libre: Option<u64>,
    /// Bytes que faltan de lo que se está bajando.
    pub pendiente: u64,
    /// Terminadas, analizadas sin nada malo y aún sin mirar: identificador y nombre.
    pub sin_ver: Vec<(String, String)>,
    /// Torrents que llevan rato sin nadie y de los que hay otra copia con gente.
    pub sin_nadie: Vec<SinNadie>,
    /// Novedades que no se han bajado: clave y título.
    pub novedades: Vec<(String, String)>,
    /// No llegan conexiones desde fuera y la persona puede arreglarlo.
    pub sin_entrada: bool,
}

/// Un torrent parado por falta de gente, con alternativa.
#[derive(Clone, Debug, PartialEq)]
pub struct SinNadie {
    /// Identificador de la descarga parada.
    pub id: String,
    /// Su nombre.
    pub nombre: String,
    /// Cuánta gente comparte la otra copia.
    pub comparten: u64,
    /// Cuánto ocupa la otra copia.
    pub tamano: Option<u64>,
}

/// Un aviso que la app puede enseñar.
#[derive(Clone, Debug, PartialEq)]
pub enum ProactiveHint {
    /// No cabe lo que se está bajando, o queda muy poco sitio.
    PocoDisco { libre: u64, pendiente: u64 },
    /// Un torrent sin nadie del que hay otra copia.
    SinNadie(SinNadie),
    /// No llegan conexiones (ID baja) y tiene arreglo.
    SinEntrada,
    /// Ha terminado algo y no se ha mirado; `otras` es cuántas más.
    Terminada {
        id: String,
        nombre: String,
        otras: usize,
    },
    /// Ha salido algo nuevo de lo que se sigue; `otras` es cuántos más.
    Novedad {
        clave: String,
        titulo: String,
        otras: usize,
    },
}

impl ProactiveHint {
    /// Identifica el hecho, para no contarlo dos veces.
    pub fn clave(&self) -> String {
        match self {
            Self::PocoDisco { .. } => "disco".to_owned(),
            Self::SinNadie(s) => format!("sin-nadie:{}", s.id),
            Self::SinEntrada => "sin-entrada".to_owned(),
            Self::Terminada { id, .. } => format!("terminada:{id}"),
            Self::Novedad { clave, .. } => format!("novedad:{clave}"),
        }
    }
}

/// Los avisos que tocan, el más urgente primero. Lo terminado y lo nuevo se cuenta junto: diez
/// cosas acabadas no son diez avisos.
pub fn hints(hechos: &Hechos) -> Vec<ProactiveHint> {
    let mut avisos = Vec::new();
    if let Some(libre) = hechos.libre
        && (libre < DISCO_JUSTO || libre < hechos.pendiente)
    {
        avisos.push(ProactiveHint::PocoDisco {
            libre,
            pendiente: hechos.pendiente,
        });
    }
    avisos.extend(
        hechos
            .sin_nadie
            .first()
            .cloned()
            .map(ProactiveHint::SinNadie),
    );
    if hechos.sin_entrada {
        avisos.push(ProactiveHint::SinEntrada);
    }
    if let Some((id, nombre)) = hechos.sin_ver.first() {
        avisos.push(ProactiveHint::Terminada {
            id: id.clone(),
            nombre: nombre.clone(),
            otras: hechos.sin_ver.len() - 1,
        });
    }
    if let Some((clave, titulo)) = hechos.novedades.first() {
        avisos.push(ProactiveHint::Novedad {
            clave: clave.clone(),
            titulo: titulo.clone(),
            otras: hechos.novedades.len() - 1,
        });
    }
    avisos
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIB: u64 = 1 << 30;

    #[test]
    fn sin_nada_que_contar_no_hay_avisos() {
        let tranquilo = Hechos {
            libre: Some(100 * GIB),
            pendiente: 20 * GIB,
            ..Hechos::default()
        };
        assert_eq!(hints(&tranquilo), []);
        assert_eq!(
            hints(&Hechos::default()),
            [],
            "sin saber el disco no se avisa"
        );
    }

    #[test]
    fn el_disco_avisa_si_no_cabe_o_queda_muy_poco() {
        let avisa = |libre: u64, pendiente: u64| {
            let hechos = Hechos {
                libre: Some(libre),
                pendiente,
                ..Hechos::default()
            };
            !hints(&hechos).is_empty()
        };
        assert!(avisa(3 * GIB, 0));
        assert!(avisa(30 * GIB, 40 * GIB), "lo que falta no cabe");
        assert!(!avisa(30 * GIB, 10 * GIB));
    }

    #[test]
    fn van_por_urgencia_y_lo_repetido_se_junta() {
        let par = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        let hechos = Hechos {
            libre: Some(GIB),
            pendiente: 0,
            sin_ver: vec![par("aa", "Sintel"), par("bb", "Cosmos")],
            sin_nadie: vec![SinNadie {
                id: "cc".to_owned(),
                nombre: "Elephants Dream".to_owned(),
                comparten: 12,
                tamano: None,
            }],
            novedades: vec![par("n1", "Serie S01E02")],
            sin_entrada: true,
        };
        let claves: Vec<String> = hints(&hechos).iter().map(ProactiveHint::clave).collect();
        assert_eq!(
            claves,
            [
                "disco",
                "sin-nadie:cc",
                "sin-entrada",
                "terminada:aa",
                "novedad:n1"
            ]
        );
        assert!(matches!(
            hints(&hechos)[3],
            ProactiveHint::Terminada { otras: 1, .. }
        ));
    }
}
