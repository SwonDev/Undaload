//! Cuándo va delante la copia que da su sitio: Internet Archive, Gutenberg, Wikimedia Commons. Empieza al momento y no depende de que haya
//! gente compartiéndola. Lo miran todos los que eligen una copia, y en todos los idiomas igual.

use undaload_sources::obra::Calidad;

use crate::state::Resultado;
use crate::unico::campos::es_de_ver;

/// Lo que hay entre lo que se compara: cuánto de nítida es la mejor y lo que ocupan de normal.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Entre {
    nitida: Option<u8>,
    medio: u64,
    /// Hay otra de 720 o más que se puede bajar ya.
    hay_buena: bool,
}

impl Entre {
    pub(crate) fn de<'a>(copias: impl IntoIterator<Item = &'a Resultado>) -> Self {
        let copias: Vec<&Resultado> = copias.into_iter().collect();
        let mut ocupan: Vec<u64> = copias.iter().filter_map(|r| r.hit.size).collect();
        ocupan.sort_unstable();
        let buena = |r: &&Resultado| {
            let hay = r.hit.descarga_directa.is_some() || r.hit.seeders.is_some_and(|n| n > 0);
            hay && nitidez(r).is_some_and(|n| n >= 2)
        };
        Self {
            hay_buena: copias.iter().any(buena),
            nitida: copias.iter().filter_map(|r| nitidez(r)).max(),
            medio: ocupan.get(ocupan.len() / 2).copied().unwrap_or(0),
        }
    }

    /// La da su sitio, y no se ve bastante peor que las demás. Un libro o un disco valen igual vengan de donde vengan.
    pub(crate) fn va_delante(self, r: &Resultado) -> bool {
        /// Menos que esto no es una película entera.
        const UN_TROZO: u64 = 150_000_000;
        if r.hit.descarga_directa.is_none() {
            return false;
        }
        if !es_de_ver(r.hit.category) {
            return true;
        }
        if es_de_todos(r) {
            // Libre es también la otra: nadie quiere una mala por principio.
            let entera = r.hit.size.is_none_or(|b| b >= UN_TROZO);
            return entera && !(self.hay_buena && se_ve_mal(r));
        }
        match nitidez(r) {
            Some(suya) => self.nitida.is_none_or(|n| suya + 1 >= n),
            // Si no la dice, por lo que ocupa.
            None => r.hit.size.is_none_or(|b| b >= self.medio / 2),
        }
    }
}

/// De dominio público: lo dice quien la publica, o es de hace más de noventa y cinco años.
fn es_de_todos(r: &Resultado) -> bool {
    const ANOS: i64 = 95;
    let licencia = r.hit.procedencia.licencia.as_deref().unwrap_or_default();
    let licencia = crate::formato::llano(licencia);
    let ano = r.ficha.año.or(r.hit.procedencia.ano.map(i64::from));
    let hoy = undaload_sistema::calendario::fecha(crate::consultor::ahora().div_euclid(86_400)).0;
    licencia.contains("dominio publico")
        || licencia.contains("public domain")
        || ano.is_some_and(|a| a > 1_000 && a + ANOS < hoy)
}

/// No llega a 480. Si no lo dice, por lo que ocupa cada minuto.
fn se_ve_mal(r: &Resultado) -> bool {
    const POR_MINUTO: u64 = 5_000_000;
    const SIN_SABER_LO_QUE_DURA: u64 = 70;
    if let Some(n) = nitidez(r) {
        return n == 0;
    }
    let minutos = r
        .hit
        .procedencia
        .segundos
        .map(|s| u64::from(s.div_ceil(60)));
    let minutos = minutos.unwrap_or(SIN_SABER_LO_QUE_DURA);
    r.hit.size.is_some_and(|b| b < POR_MINUTO * minutos)
}

fn nitidez(r: &Resultado) -> Option<u8> {
    Some(match r.ficha.calidad? {
        Calidad::Cine => 0,
        Calidad::Dvd => 1,
        Calidad::Hd => 2,
        Calidad::FullHd => 3,
        Calidad::Uhd => 4,
        _ => return None,
    })
}
