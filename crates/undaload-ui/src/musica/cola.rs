//! Lo que va a sonar, en qué orden y qué viene después. No sabe nada de reproductores.

use std::path::Path;

use serde::{Deserialize, Serialize};
use undaload_engines::musica::{Cancion, Etiquetas, Pieza};

/// Canciones que caben: más no se recorren ni en meses.
const MAX: usize = 20_000;

/// Qué se hace al acabar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Repetir {
    /// Se para tras la última.
    #[default]
    No,
    /// Vuelve a empezar la cola.
    Todo,
    /// Suena otra vez la misma.
    Una,
    /// Tras la última, algo parecido de la biblioteca.
    Parecido,
}

impl Repetir {
    /// El que sigue al pulsar su botón.
    pub fn otro(self) -> Self {
        match self {
            Self::No => Self::Todo,
            Self::Todo => Self::Una,
            Self::Una => Self::Parecido,
            Self::Parecido => Self::No,
        }
    }

    /// Cómo está, dicho.
    pub fn dicho(self) -> &'static str {
        match self {
            Self::No => t!("Sin repetir"),
            Self::Todo => t!("Se repite la cola"),
            Self::Una => t!("Se repite esta"),
            Self::Parecido => t!("Al acabar, sigue con algo parecido"),
        }
    }
}

/// Una canción de la cola, con lo que hace falta para enseñarla sin buscarla.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Tema {
    /// Con qué se reconoce dentro de la cola: la misma canción puede estar dos veces.
    pub n: u64,
    /// Su sitio antes de barajar.
    pub(crate) suyo: usize,
    /// El archivo.
    pub pieza: Pieza,
    /// Número del archivo en su descarga, si se ha abierto desde ella.
    #[serde(default)]
    pub indice: Option<usize>,
    /// Título.
    pub titulo: String,
    /// Quien la canta.
    #[serde(default)]
    pub artista: String,
    /// El disco.
    #[serde(default)]
    pub album: String,
    /// Disco y número dentro de él.
    #[serde(default)]
    pub sitio: Option<(u32, u32)>,
    /// Segundos que dura, si se sabe.
    #[serde(default)]
    pub dura: Option<f64>,
}

impl Tema {
    /// La de una canción de la biblioteca.
    pub fn de(c: &Cancion) -> Self {
        let mut t = Self::suelto(c.pieza.clone());
        if let Some(e) = &c.e {
            t.decir(&c.propio.sobre(e));
        }
        t
    }

    /// La de un archivo del que solo se sabe el nombre.
    pub fn suelto(pieza: Pieza) -> Self {
        Self {
            titulo: crate::obra::de_cancion(&pieza.ruta),
            pieza,
            ..Self::default()
        }
    }

    /// Pone lo que dicen sus etiquetas.
    pub fn decir(&mut self, e: &Etiquetas) {
        if let Some(t) = &e.titulo {
            self.titulo.clone_from(t);
        }
        self.artista = e
            .quien()
            .or_else(|| e.artista_album.clone())
            .unwrap_or_default();
        self.album = e.album.clone().unwrap_or_default();
        self.sitio = e.pista.map(|p| (e.disco.unwrap_or(1), p));
        self.dura = Some(e.duracion).filter(|d| *d > 0.0);
    }

    /// Va justo delante de `otro` en el mismo disco: entre las dos no se funde nada.
    pub fn sigue(&self, otro: &Self) -> bool {
        let misma_carpeta = self.pieza.ruta.parent() == otro.pieza.ruta.parent();
        let mismo_disco = !self.album.is_empty() && self.album == otro.album && misma_carpeta;
        match (self.sitio, otro.sitio) {
            (Some((d, p)), Some((e, q))) if mismo_disco => {
                (e, q) == (d, p + 1) || (e, q) == (d + 1, 1)
            }
            _ => false,
        }
    }
}

/// La cola.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cola {
    temas: Vec<Tema>,
    actual: usize,
    ultimo: u64,
    /// Se ha barajado.
    pub aleatorio: bool,
    /// Qué se hace al acabar.
    pub repetir: Repetir,
    /// Lo ya oído se ha vuelto a barajar para la siguiente vuelta.
    #[serde(skip)]
    rebarajada: bool,
    #[serde(skip)]
    azar: Azar,
}

/// Números al azar, que aquí solo deciden qué canción va antes.
#[derive(Clone, Debug, PartialEq)]
struct Azar(u64);

impl Default for Azar {
    fn default() -> Self {
        let ahora = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.as_nanos() as u64);
        Self(ahora | 1)
    }
}

impl Azar {
    fn hasta(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((u128::from(self.0) * n as u128) >> 64) as usize
    }

    fn barajar(&mut self, temas: &mut [Tema]) {
        for i in (1..temas.len()).rev() {
            temas.swap(i, self.hasta(i + 1));
        }
        // Dos seguidas de la misma persona suenan a que no se ha barajado: se separan si hay con quién.
        for i in 1..temas.len() {
            if temas[i].artista.is_empty() || temas[i].artista != temas[i - 1].artista {
                continue;
            }
            let otra = (i + 1..temas.len().min(i + 40))
                .find(|j| temas[*j].artista != temas[i - 1].artista);
            if let Some(j) = otra {
                temas.swap(i, j);
            }
        }
    }
}

impl Cola {
    /// Las que hay, en el orden en que suenan.
    pub fn temas(&self) -> &[Tema] {
        &self.temas
    }

    /// No hay nada.
    pub fn vacia(&self) -> bool {
        self.temas.is_empty()
    }

    /// La que suena, o la que sonará.
    pub fn actual(&self) -> Option<&Tema> {
        self.temas.get(self.actual)
    }

    /// Su puesto.
    pub fn puesto(&self) -> usize {
        self.actual
    }

    /// Las que faltan, sin contar la actual.
    pub fn quedan(&self) -> usize {
        self.temas.len().saturating_sub(self.actual + 1)
    }

    /// Pone otra cola entera y empieza por la de `desde`.
    pub fn poner(&mut self, temas: Vec<Tema>, desde: usize) {
        self.temas.clear();
        self.actual = 0;
        self.rebarajada = false;
        // Si no caben todas, las de alrededor de la que se ha pedido.
        let sobran = temas.len().saturating_sub(MAX);
        let salta = desde.min(sobran);
        self.anadir(temas.into_iter().skip(salta).collect());
        self.actual = (desde - salta).min(self.temas.len().saturating_sub(1));
        if self.aleatorio {
            self.barajar();
        }
    }

    fn anadir(&mut self, temas: Vec<Tema>) {
        let caben = MAX.saturating_sub(self.temas.len());
        let base = self.temas.iter().map(|t| t.suyo + 1).max().unwrap_or(0);
        for (i, mut t) in temas.into_iter().take(caben).enumerate() {
            self.ultimo += 1;
            (t.n, t.suyo) = (self.ultimo, base + i);
            self.temas.push(t);
        }
    }

    /// Las pone detrás de todo.
    pub fn al_final(&mut self, temas: Vec<Tema>) {
        self.anadir(temas);
    }

    /// Las pone justo detrás de la que suena.
    pub fn a_continuacion(&mut self, temas: Vec<Tema>) {
        let habia = self.temas.len();
        self.anadir(temas);
        let nuevas = self.temas.split_off(habia);
        let donde = (self.actual + 1).min(self.temas.len());
        self.temas.splice(donde..donde, nuevas);
        if !self.aleatorio {
            self.numerar();
        }
    }

    /// Lo que se ve es ahora el orden de verdad.
    fn numerar(&mut self) {
        for (i, t) in self.temas.iter_mut().enumerate() {
            t.suyo = i;
        }
    }

    /// Baraja lo que no está sonando, que pasa a ir lo primero: así suenan todas y ninguna dos veces.
    fn barajar(&mut self) {
        if self.temas.is_empty() {
            return;
        }
        let suena = self.temas.remove(self.actual);
        self.azar.barajar(&mut self.temas);
        self.temas.insert(0, suena);
        self.actual = 0;
        self.rebarajada = false;
    }

    /// Baraja, o vuelve al orden de antes. La que suena no cambia.
    pub fn alternar_aleatorio(&mut self) {
        self.aleatorio = !self.aleatorio;
        if self.aleatorio {
            self.barajar();
        } else if let Some(n) = self.actual().map(|t| t.n) {
            self.temas.sort_by_key(|t| t.suyo);
            self.ir_a(n);
        }
    }

    /// Lleva una a otro puesto.
    pub fn mover(&mut self, n: u64, a: usize) {
        let Some(de) = self.temas.iter().position(|t| t.n == n) else {
            return;
        };
        let suena = self.actual().map(|t| t.n);
        let t = self.temas.remove(de);
        self.temas.insert(a.min(self.temas.len()), t);
        if let Some(suena) = suena {
            self.ir_a(suena);
        }
        if !self.aleatorio {
            self.numerar();
        }
    }

    /// Quita una. La que suena no se quita: para eso está pasar a la siguiente.
    pub fn quitar(&mut self, n: u64) -> bool {
        let Some(i) = self.temas.iter().position(|t| t.n == n) else {
            return false;
        };
        if i == self.actual {
            return false;
        }
        self.temas.remove(i);
        if i < self.actual {
            self.actual -= 1;
        }
        true
    }

    /// Deja solo la que suena.
    pub fn limpiar(&mut self) {
        if self.actual < self.temas.len() {
            self.temas = vec![self.temas.swap_remove(self.actual)];
        }
        self.actual = 0;
        self.rebarajada = false;
    }

    /// Quita las que no cumplan. Dice si estaba entre ellas la que suena.
    pub fn conservar(&mut self, que: impl Fn(&Tema) -> bool) -> bool {
        let suena = self.actual().map(|t| t.n);
        let antes = self.temas[..self.actual.min(self.temas.len())]
            .iter()
            .filter(|t| que(t))
            .count();
        self.temas.retain(|t| que(t));
        let sigue = suena.is_some_and(|n| self.ir_a(n));
        if !sigue {
            self.actual = antes.min(self.temas.len().saturating_sub(1));
        }
        suena.is_some() && !sigue
    }

    /// Se coloca en una.
    pub fn ir_a(&mut self, n: u64) -> bool {
        let sitio = self.temas.iter().position(|t| t.n == n);
        if let Some(i) = sitio {
            self.actual = i;
        }
        sitio.is_some()
    }

    /// La que va detrás. `sola` es que la de ahora acaba por sí misma: entonces una que se repite va detrás de
    /// sí misma, y si se pulsa «siguiente», no.
    pub fn detras(&mut self, sola: bool) -> Option<Tema> {
        if self.temas.is_empty() {
            return None;
        }
        if sola && self.repetir == Repetir::Una {
            return self.actual().cloned();
        }
        let i = self.actual + 1;
        if i < self.temas.len() {
            return Some(self.temas[i].clone());
        }
        if matches!(self.repetir, Repetir::No | Repetir::Parecido) {
            return None;
        }
        if self.aleatorio && !self.rebarajada && self.temas.len() > 2 {
            // Otra vuelta con otro orden. La última de esta no es la primera de la siguiente: es la que suena.
            let ultima = self.temas.len() - 1;
            self.azar.barajar(&mut self.temas[..ultima]);
            self.rebarajada = true;
        }
        self.temas.first().cloned()
    }

    /// Pasa a la que va detrás. Dice cuál es.
    pub fn avanzar(&mut self, sola: bool) -> Option<Tema> {
        let t = self.detras(sola)?;
        self.ir_a(t.n);
        if self.actual > 0 {
            self.rebarajada = false;
        }
        Some(t)
    }

    /// Vuelve a la anterior. Desde la primera, si la cola se repite, a la última.
    pub fn retroceder(&mut self) -> Option<Tema> {
        if self.actual > 0 {
            self.actual -= 1;
        } else if !matches!(self.repetir, Repetir::No | Repetir::Parecido) && self.temas.len() > 1 {
            self.actual = self.temas.len() - 1;
        } else {
            return None;
        }
        self.actual().cloned()
    }

    /// Cambia lo que se dice de las canciones que cumplan.
    pub fn retocar(&mut self, mut que: impl FnMut(&mut Tema)) {
        self.temas.iter_mut().for_each(&mut que);
    }

    /// Una canción está ahora en otro sitio.
    pub fn mudar(&mut self, de: &Path, a: &Path) {
        for t in self.temas.iter_mut().filter(|t| t.pieza.ruta == de) {
            t.pieza.ruta = a.to_owned();
        }
    }

    /// Lo que dura lo que falta, con las que se saben.
    pub fn dura_lo_que_falta(&self) -> f64 {
        self.temas
            .iter()
            .skip(self.actual + 1)
            .filter_map(|t| t.dura)
            .sum()
    }

    /// Lo deja en un puesto que existe: lo guardado puede venir de otra versión o a medias.
    pub fn arreglar(&mut self) {
        self.temas.truncate(MAX);
        self.actual = self.actual.min(self.temas.len().saturating_sub(1));
        for (i, t) in self.temas.iter_mut().enumerate() {
            t.n = i as u64 + 1;
        }
        self.ultimo = self.temas.len() as u64;
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    fn temas(n: usize) -> Vec<Tema> {
        (0..n)
            .map(|i| Tema {
                titulo: format!("{i}"),
                artista: format!("a{}", i % 3),
                ..Tema::default()
            })
            .collect()
    }

    fn cola(n: usize, desde: usize) -> Cola {
        let mut c = Cola::default();
        c.poner(temas(n), desde);
        c
    }

    fn titulos(c: &Cola) -> Vec<&str> {
        c.temas().iter().map(|t| t.titulo.as_str()).collect()
    }

    #[test]
    fn suenan_por_orden_y_al_final_se_para() {
        let mut c = cola(3, 1);
        assert_eq!(c.actual().expect("suena").titulo, "1");
        assert_eq!(c.avanzar(true).expect("sigue").titulo, "2");
        assert_eq!(c.avanzar(true), None);
        assert_eq!(c.actual().expect("se queda").titulo, "2");
        c.repetir = Repetir::Una;
        assert_eq!(c.avanzar(true).expect("la misma").titulo, "2");
        c.repetir = Repetir::Todo;
        assert_eq!(c.avanzar(true).expect("vuelve").titulo, "0");
        c.repetir = Repetir::Una;
        assert_eq!(c.avanzar(false).expect("pulsando").titulo, "1");
        assert_eq!(c.retroceder().expect("atrás").titulo, "0");
        c.repetir = Repetir::No;
        assert_eq!(c.retroceder(), None);
    }

    #[test]
    fn al_azar_suenan_todas_y_ninguna_dos_veces() {
        let mut c = cola(200, 40);
        c.alternar_aleatorio();
        assert_eq!(c.actual().expect("no cambia").titulo, "40");
        c.repetir = Repetir::Todo;
        for vuelta in 0..3 {
            let mut oidas = HashSet::from([c.actual().expect("suena").n]);
            for _ in 1..200 {
                // Mirar cuál va detrás no la cambia.
                let detras = c.detras(true).expect("hay");
                let t = c.avanzar(true).expect("sigue");
                assert_eq!(t, detras);
                assert!(oidas.insert(t.n), "repetida en la vuelta {vuelta}");
            }
            let ultima = c.actual().expect("suena").n;
            assert_ne!(c.avanzar(true).expect("otra vuelta").n, ultima);
        }
        let suena = c.actual().expect("suena").titulo.clone();
        c.alternar_aleatorio();
        let orden: Vec<String> = (0..200).map(|i| i.to_string()).collect();
        assert_eq!(titulos(&c), orden);
        assert_eq!(c.actual().expect("la misma").titulo, suena);
    }

    #[test]
    fn se_ordena_se_quita_y_se_anade_sin_mover_la_que_suena() {
        let mut c = cola(5, 2);
        let n = |c: &Cola, t: &str| c.temas().iter().find(|x| x.titulo == t).expect("está").n;
        c.mover(n(&c, "4"), 0);
        assert_eq!(titulos(&c), ["4", "0", "1", "2", "3"]);
        assert_eq!(c.actual().expect("suena").titulo, "2");
        c.mover(n(&c, "2"), 0);
        assert_eq!((c.puesto(), titulos(&c)[0]), (0, "2"));
        assert!(!c.quitar(n(&c, "2")), "suena");
        assert!(c.quitar(n(&c, "4")));
        let nuevas = |t: &str| {
            vec![Tema {
                titulo: t.into(),
                ..Tema::default()
            }]
        };
        c.a_continuacion(nuevas("ya"));
        c.al_final(nuevas("luego"));
        assert_eq!(titulos(&c), ["2", "ya", "0", "1", "3", "luego"]);
        c.alternar_aleatorio();
        c.alternar_aleatorio();
        assert_eq!(
            titulos(&c),
            ["2", "ya", "0", "1", "3", "luego"],
            "el orden puesto a mano se queda"
        );
        c.limpiar();
        assert_eq!(titulos(&c), ["2"]);
    }

    #[test]
    fn si_desaparece_la_que_suena_queda_la_siguiente() {
        let mut c = cola(5, 2);
        assert!(!c.conservar(|t| t.titulo != "0"));
        assert_eq!(c.actual().expect("suena").titulo, "2");
        assert!(c.conservar(|t| t.titulo != "2"));
        assert_eq!(c.actual().expect("queda").titulo, "3");
        assert!(c.conservar(|_| false));
        assert!(c.vacia() && c.actual().is_none() && c.detras(true).is_none());
    }

    #[test]
    fn lo_guardado_vuelve_igual_y_lo_roto_no_hace_dano() {
        let mut c = cola(4, 3);
        c.alternar_aleatorio();
        let texto = serde_json::to_string(&c).expect("se escribe");
        let mut otra: Cola = serde_json::from_str(&texto).expect("se lee");
        otra.arreglar();
        assert_eq!(titulos(&otra), titulos(&c));
        let mut rota: Cola = serde_json::from_str(r#"{"actual":90,"otra":1}"#).expect("se lee");
        rota.arreglar();
        assert!(rota.actual().is_none());
    }

    #[test]
    fn solo_dos_seguidas_del_mismo_disco_van_sin_fundir() {
        let tema = |album: &str, sitio| Tema {
            album: album.into(),
            sitio,
            pieza: Pieza {
                ruta: "/m/x.flac".into(),
                ..Pieza::default()
            },
            ..Tema::default()
        };
        let una = tema("A", Some((1, 9)));
        assert!(una.sigue(&tema("A", Some((1, 10)))) && una.sigue(&tema("A", Some((2, 1)))));
        for otra in [
            tema("A", Some((1, 11))),
            tema("B", Some((1, 10))),
            tema("A", None),
        ] {
            assert!(!una.sigue(&otra));
        }
    }
}
