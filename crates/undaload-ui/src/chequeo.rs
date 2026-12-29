//! Qué fuentes han dejado de funcionar sin decirlo. Una web que cambia no siempre da un error: a veces
//! contesta bien y de lo que manda ya no se entiende nada, y entonces parece que no tiene resultados. Aquí se
//! recuerda lo que suele dar cada una para notar la diferencia.
//!
//! No pregunta nada a nadie: solo cuenta lo que ya contestan las búsquedas de la persona. Tampoco apunta qué
//! se buscó, y las búsquedas privadas y las de adultos no dejan rastro.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use undaload_engines::guardado;
use undaload_sources::{Category, SourceKind};

use crate::embudo::{self, Cuenta};
use crate::state::{Busqueda, Respuesta, State};

const ARCHIVO: &str = "fuentes.json";
const DIA: i64 = 86_400;

/// Las veces que tiene que haber dado algo para saber qué es lo normal en ella.
const VECES_BUENA: u32 = 5;
/// De cada diez búsquedas, las que tenían que darlo. Una de libros raros casi nunca da nada, y no está rota.
const DE_CADA_DIEZ: u32 = 6;
/// Días distintos en los que se ha buscado sin que dé nada.
const DIAS_CALLADA: u32 = 3;
/// Y búsquedas seguidas, por si en esos días se ha buscado una sola cosa.
const VECES_CALLADA: u32 = 5;
/// Cuántas otras tienen que dar algo para que la búsqueda cuente: lo que no tiene nadie no dice nada de una.
const OTRAS: usize = 3;
/// Respuestas seguidas que no se entienden.
const VECES_SIN_ENTENDER: u32 = 2;
/// Lo más que se recuerda: importa cómo va ahora, no hace un año.
const MEMORIA: u32 = 60;

/// Lo que se sabe de una fuente.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Constancia {
    /// Búsquedas en las que dio algo.
    con: u32,
    /// Búsquedas en las que no, sin contar las de ahora.
    sin: u32,
    /// Día en que dio algo por última vez, desde 1970.
    ultima: i64,
    /// Búsquedas seguidas sin dar nada.
    callada: u32,
    /// En cuántos días distintos.
    dias: u32,
    /// El último de ellos.
    dia: i64,
    /// Respuestas seguidas de las que no se entendió nada.
    incomprensibles: u32,
    /// Cuándo contestó por última vez, en segundos desde 1970, y cuántos resultados dio.
    contesto: i64,
    dio: u32,
}

impl Constancia {
    fn dio(&mut self, hoy: i64) {
        self.con += 1;
        self.sin += self.callada;
        self.ultima = hoy;
        (self.callada, self.dias, self.incomprensibles) = (0, 0, 0);
        if self.con + self.sin > MEMORIA {
            self.con /= 2;
            self.sin /= 2;
        }
    }

    fn nada(&mut self, hoy: i64) {
        self.incomprensibles = 0;
        self.callada = self.callada.saturating_add(1);
        // Se cuentan días en los que se ha buscado, no los que han pasado: con el reloj cambiado o tras un
        // mes de vacaciones no se inventa ninguno.
        if self.dias == 0 || self.dia != hoy {
            self.dias = self.dias.saturating_add(1);
            self.dia = hoy;
        }
    }

    fn averia(&self) -> Option<Rota> {
        if self.incomprensibles >= VECES_SIN_ENTENDER {
            return Some(Rota::NoSeEntiende);
        }
        let solia =
            self.con >= VECES_BUENA && self.con * 10 >= (self.con + self.sin) * DE_CADA_DIEZ;
        let calla = self.dias >= DIAS_CALLADA && self.callada >= VECES_CALLADA;
        (solia && calla).then_some(Rota::Callada {
            desde: self.ultima * DIA,
        })
    }
}

/// Qué le pasa a una fuente que no va.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rota {
    /// Contesta algo que no se entiende: su web ha cambiado.
    NoSeEntiende,
    /// Siempre daba resultados y lleva días sin dar ninguno.
    Callada {
        /// La última vez que dio alguno.
        desde: i64,
    },
}

impl Rota {
    /// Para la lista de fuentes.
    #[must_use]
    pub fn frase(self) -> String {
        match self {
            Self::NoSeEntiende => t!("Rota: lo que contesta ya no se entiende").to_owned(),
            Self::Callada { desde } => {
                tf!("Rota: no da nada desde el {}", crate::formato::dia(desde))
            }
        }
    }
}

/// Lo que se recuerda de todas.
#[derive(Default)]
pub struct Chequeo {
    ruta: Option<PathBuf>,
    fuentes: BTreeMap<String, Constancia>,
}

impl Chequeo {
    /// Lee lo guardado en `ruta`. Sin ruta, solo se recuerda mientras la app está abierta.
    #[must_use]
    pub fn leer(ruta: Option<&Path>) -> Self {
        Self {
            ruta: ruta.map(Path::to_owned),
            fuentes: ruta
                .and_then(|r| guardado::leer(r, |b| serde_json::from_slice(b).ok()))
                .unwrap_or_default(),
        }
    }

    /// Uno en el que ya hay fuentes rotas, para enseñarlo.
    #[must_use]
    pub fn de_muestra(sin_entender: &[SourceKind], calladas: &[SourceKind]) -> Self {
        let mut c = Self::default();
        for kind in sin_entender {
            let suya = c.fuentes.entry(kind.id().to_owned()).or_default();
            suya.incomprensibles = VECES_SIN_ENTENDER;
        }
        for kind in calladas {
            c.fuentes.insert(
                kind.id().to_owned(),
                Constancia {
                    con: VECES_BUENA,
                    ultima: 20_441,
                    callada: VECES_CALLADA,
                    dias: DIAS_CALLADA,
                    ..Constancia::default()
                },
            );
        }
        c
    }

    /// Qué le pasa a `kind`, si le pasa algo.
    #[must_use]
    pub fn rota(&self, kind: SourceKind) -> Option<Rota> {
        self.fuentes.get(kind.id())?.averia()
    }

    /// Cuándo contestó por última vez, si consta, y cuántos resultados dio. Las de la persona, por su identificador.
    pub(crate) fn ultima_vez(&self, clave: &str) -> Option<(i64, u32)> {
        let c = self.fuentes.get(clave)?;
        (c.contesto > 0).then_some((c.contesto, c.dio))
    }

    /// Ha contestado ahora.
    pub(crate) fn contesta(&mut self, clave: &str, cuantos: usize, ahora: i64) {
        let c = self.fuentes.entry(clave.to_owned()).or_default();
        (c.contesto, c.dio) = (ahora, u32::try_from(cuantos).unwrap_or(u32::MAX));
    }

    /// Apunta cómo ha ido una búsqueda que ya ha terminado.
    fn apuntar(&mut self, dieron: &[(SourceKind, Fue)], hoy: i64) {
        let con_algo = dieron.iter().filter(|(_, f)| *f == Fue::Algo).count();
        for (kind, fue) in dieron {
            let c = self.fuentes.entry(kind.id().to_owned()).or_default();
            match fue {
                Fue::Algo => c.dio(hoy),
                Fue::Nada if con_algo >= OTRAS => c.nada(hoy),
                // Decir bien que no tiene nada ya es entenderse, lo tenga alguien o no.
                Fue::Nada => c.incomprensibles = 0,
                Fue::SinEntender => c.incomprensibles = c.incomprensibles.saturating_add(1),
                Fue::NoSeSabe => {}
            }
        }
        self.fuentes.retain(|_, c| *c != Constancia::default());
    }

    /// Lo que lo guarda, para hacerlo donde se pueda esperar al disco. Nada, si no tiene dónde.
    fn por_guardar(&self) -> Option<impl FnOnce() + Send + 'static> {
        let ruta = self.ruta.clone()?;
        let datos = serde_json::to_vec(&self.fuentes).ok()?;
        Some(move || {
            // Si no se puede guardar se vuelve a contar: solo se tarda más en notarlo.
            let _ = guardado::guardar_con_anterior(&ruta, &datos);
        })
    }
}

/// Cómo ha ido una fuente en una búsqueda.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fue {
    Algo,
    Nada,
    SinEntender,
    /// No contestó: sin red, caída o en pausa. Eso ya se dice con su motivo.
    NoSeSabe,
}

fn como_fue(respuesta: &Respuesta, cuenta: Cuenta) -> Fue {
    match respuesta {
        Respuesta::Fallo(motivo) if motivo == crate::consultor::NO_SE_ENTIENDE => Fue::SinEntender,
        Respuesta::Fallo(_) | Respuesta::Esperando => Fue::NoSeSabe,
        Respuesta::Lista(n) if *n > 0 => Fue::Algo,
        // Mandó filas y no se pudo leer ninguna: es otra manera de no entenderse.
        Respuesta::Lista(_) if cuenta.llegaron >= OTRAS && cuenta.ilegibles == cuenta.llegaron => {
            Fue::SinEntender
        }
        // De otra categoría, o que no cumple lo pedido: funciona.
        Respuesta::Lista(_) if cuenta.llegaron > cuenta.ilegibles => Fue::Algo,
        Respuesta::Lista(_) => Fue::Nada,
    }
}

/// Las que se conocen de antes no son una sola web, o tienen su propia manera de decir cómo están.
fn se_chequea(kind: SourceKind) -> bool {
    !matches!(
        kind,
        SourceKind::Ed2k | SourceKind::Torznab | SourceKind::Propio | SourceKind::Sistemas
    )
}

/// Lee lo que se sabía al abrir la app.
pub fn empezar(s: &mut State) {
    let ruta = s.entorno.junto_a_ajustes(ARCHIVO);
    s.chequeo = Chequeo::leer(ruta.as_deref());
}

/// Si la búsqueda en curso ya ha acabado, apunta cómo le ha ido a cada una. Una sola vez.
pub fn al_contestar(s: &mut State) {
    if s.preferencias.privada {
        return;
    }
    // Lo que se amplíe o corrija después no cambia cómo ha ido la primera pregunta.
    let acabada = |b: &Busqueda| {
        let falta = |(k, r): &(SourceKind, Respuesta)| se_chequea(*k) && *r == Respuesta::Esperando;
        !b.fuentes.iter().any(falta)
    };
    let Some(b) = s
        .busqueda
        .as_mut()
        .filter(|b| !b.chequeada && b.categoria != Some(Category::Adult) && acabada(b))
    else {
        return;
    };
    b.chequeada = true;
    let dieron = resumen(b);
    let ahora = crate::consultor::ahora();
    let de_la_app = b.fuentes.iter().filter(|(k, _)| se_chequea(*k));
    let de_la_app = de_la_app.map(|(k, r)| (k.id(), r));
    for (clave, r) in de_la_app.chain(b.buscadores.iter().map(|(id, r)| (id.as_str(), r))) {
        if let Respuesta::Lista(n) = r {
            s.chequeo.contesta(clave, *n, ahora);
        }
    }
    s.chequeo.apuntar(&dieron, ahora.div_euclid(DIA));
    if let Some(escribir) = s.chequeo.por_guardar() {
        s.entorno.en_fila(escribir);
    }
}

fn resumen(b: &Busqueda) -> Vec<(SourceKind, Fue)> {
    let mut libro = embudo::de(b);
    b.fuentes
        .iter()
        // Buscando otra cosa, que las webs de adultos no tengan nada es lo normal.
        .filter(|(kind, _)| se_chequea(*kind) && !kind.es_de_adultos())
        .map(|(kind, r)| (*kind, como_fue(r, *libro.de(*kind))))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const OTRAS_TRES: [(SourceKind, Fue); 3] = [
        (SourceKind::OTRA_DE_MUESTRA, Fue::Algo),
        (SourceKind::DE_MUESTRA, Fue::Algo),
        (SourceKind::InternetArchive, Fue::Algo),
    ];

    fn busca(c: &mut Chequeo, fue: Fue, hoy: i64) {
        let mut todas = OTRAS_TRES.to_vec();
        todas.push((SourceKind::Kiwix, fue));
        c.apuntar(&todas, hoy);
    }

    /// Una que ha dado algo en `n` búsquedas de un mismo día.
    fn buena(n: u32) -> Chequeo {
        let mut c = Chequeo::default();
        for _ in 0..n {
            busca(&mut c, Fue::Algo, 100);
        }
        c
    }

    #[test]
    fn con_el_reloj_cambiado_no_pasan_los_dias() {
        let mut c = buena(8);
        // Un salto de diez años es un día en el que se ha buscado, no tres mil.
        for _ in 0..9 {
            busca(&mut c, Fue::Nada, 3_750);
        }
        assert_eq!(c.rota(SourceKind::Kiwix), None);
    }

    #[test]
    fn la_que_contesta_algo_que_no_se_entiende_esta_rota_a_la_segunda() {
        let mut c = Chequeo::default();
        busca(&mut c, Fue::SinEntender, 100);
        assert_eq!(c.rota(SourceKind::Kiwix), None);
        busca(&mut c, Fue::SinEntender, 100);
        assert_eq!(c.rota(SourceKind::Kiwix), Some(Rota::NoSeEntiende));
        busca(&mut c, Fue::Nada, 100);
        assert_eq!(c.rota(SourceKind::Kiwix), None, "ya se la entiende");
    }

    #[test]
    fn decir_que_no_tiene_nada_ya_es_entenderse_aunque_no_lo_tenga_nadie() {
        let mut c = Chequeo::default();
        busca(&mut c, Fue::SinEntender, 100);
        busca(&mut c, Fue::SinEntender, 100);
        c.apuntar(&[(SourceKind::Kiwix, Fue::Nada)], 101);
        assert_eq!(c.rota(SourceKind::Kiwix), None);
    }

    #[test]
    fn lo_que_llega_y_no_se_puede_leer_no_es_no_tener_resultados() {
        let cuenta = |llegaron, ilegibles, de_otra| Cuenta {
            llegaron,
            ilegibles,
            de_otra,
            ..Cuenta::default()
        };
        let nada = Respuesta::Lista(0);
        assert_eq!(como_fue(&nada, cuenta(40, 40, 0)), Fue::SinEntender);
        assert_eq!(como_fue(&nada, cuenta(40, 0, 40)), Fue::Algo);
        assert_eq!(como_fue(&nada, cuenta(0, 0, 0)), Fue::Nada);
        assert_eq!(como_fue(&Respuesta::Lista(4), cuenta(9, 5, 0)), Fue::Algo);
        let fallo = |m: &str| como_fue(&Respuesta::Fallo(m.to_owned()), Cuenta::default());
        assert_eq!(fallo(crate::consultor::NO_SE_ENTIENDE), Fue::SinEntender);
        assert_eq!(fallo(crate::consultor::CAIDA), Fue::NoSeSabe);
    }

    #[test]
    fn se_recuerda_al_reabrir_sin_decir_que_se_busco() {
        let base = std::env::temp_dir().join(format!("undaload-chequeo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let ruta = base.join(ARCHIVO);
        let mut c = Chequeo::leer(Some(&ruta));
        for _ in 0..2 {
            busca(&mut c, Fue::SinEntender, 100);
            let escribir = c.por_guardar().expect("hay dónde guardarlo");
            escribir();
        }
        let otra = Chequeo::leer(Some(&ruta));
        assert_eq!(otra.rota(SourceKind::Kiwix), Some(Rota::NoSeEntiende));
        std::fs::write(&ruta, "{roto").expect("dañar");
        assert_eq!(Chequeo::leer(Some(&ruta)).fuentes, {
            // Vale lo de antes del último guardado.
            let mut antes = Chequeo::default();
            busca(&mut antes, Fue::SinEntender, 100);
            antes.fuentes
        });
        let _ = std::fs::remove_dir_all(&base);
    }
}
