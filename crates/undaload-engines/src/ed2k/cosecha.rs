//! Lo que dan los servidores, el conectado y Kad, junto: un archivo por hash, con su mejor nombre y toda
//! la gente que lo tiene.

use std::collections::{HashMap, HashSet};
use std::net::SocketAddrV4;

use super::{Aviso, Hallazgo, Nombres};
use crate::amule::{Donde, ResultadoEd2k, Visto};

#[derive(Default)]
struct Archivo {
    tamano: u64,
    nombres: Nombres,
    por_servidor: HashMap<SocketAddrV4, (u64, u64)>,
    /// Lo que dicen aMule y Kad: ya incluyen a gente de los servidores, así que no se suman.
    aparte: (u64, u64),
    nota: u8,
    /// Kad lo da: alguien lo ha publicado hace poco, digan lo que digan los servidores.
    en_kad: bool,
    /// Ya se ha preguntado a los servidores cuánta gente lo tiene.
    pedido: bool,
    /// Los que han contestado a eso.
    contestan: HashSet<SocketAddrV4>,
}

/// Servidores que tienen que decir que nadie tiene un archivo para creerlo.
const PARA_DECIR_NADIE: usize = 3;

impl Archivo {
    fn gente(&self) -> u64 {
        let suma: u64 = self.por_servidor.values().map(|v| v.0).sum();
        suma.max(self.aparte.0)
    }

    fn puntuar(&mut self, nota: u8) {
        // Si alguien dice que es falso, vale más que las demás notas.
        self.nota = match (self.nota, nota) {
            (0, n) | (n, 0) => n,
            (a, b) if a.min(b) == 1 => 1,
            (a, b) => a.max(b),
        };
    }
}

/// Los archivos de una búsqueda.
pub(crate) struct Cosecha {
    buscadas: Vec<String>,
    archivos: HashMap<String, Archivo>,
    /// Lo último que se contó de cada uno.
    contados: HashMap<String, ResultadoEd2k>,
    cambian: HashSet<String>,
    con_virus: HashSet<String>,
}

impl Cosecha {
    /// `con_virus`: los que ya se bajaron una vez y lo tenían.
    pub(crate) fn nueva(buscadas: &[String], con_virus: HashSet<String>) -> Self {
        Self {
            buscadas: buscadas.to_vec(),
            archivos: HashMap::new(),
            contados: HashMap::new(),
            cambian: HashSet::new(),
            con_virus,
        }
    }

    /// El mismo hash con otro tamaño es mentira de alguien: se queda el primero.
    fn archivo(&mut self, hash: &str, tamano: u64) -> Option<&mut Archivo> {
        let a = self
            .archivos
            .entry(hash.to_owned())
            .or_insert_with(|| Archivo {
                tamano,
                ..Archivo::default()
            });
        if a.tamano != tamano {
            return None;
        }
        if !self.cambian.contains(hash) {
            self.cambian.insert(hash.to_owned());
        }
        Some(a)
    }

    pub(crate) fn de_servidores(&mut self, hallazgos: Vec<Hallazgo>) {
        for h in hallazgos {
            if let Some(a) = self.archivo(&h.hash, h.tamano) {
                a.nombres.anotar(&h.nombre, h.fuentes);
                a.puntuar(h.nota);
                a.por_servidor.insert(h.servidor, (h.fuentes, h.completas));
            }
        }
    }

    pub(crate) fn de_amule(&mut self, donde: Donde, vistos: Vec<Visto>) {
        for v in vistos {
            if let Some(a) = self.archivo(&v.hash, v.tamano) {
                a.en_kad |= donde == Donde::Kad;
                a.nombres.anotar(&v.nombre, v.fuentes);
                for (otro, gente) in &v.otros_nombres {
                    a.nombres.anotar(otro, *gente);
                }
                a.puntuar(v.nota);
                a.aparte = (a.aparte.0.max(v.fuentes), a.aparte.1.max(v.completas));
            }
        }
    }

    /// Hasta `cuantos` archivos de los que no se sabe si los tiene alguien. Cada uno sale una vez.
    pub(crate) fn por_contar(&mut self, cuantos: usize) -> Vec<(String, u64)> {
        self.archivos
            .iter_mut()
            .filter(|(_, a)| !a.pedido && a.gente() == 0)
            .take(cuantos)
            .map(|(hash, a)| {
                a.pedido = true;
                (hash.clone(), a.tamano)
            })
            .collect()
    }

    /// Lo que han contestado los servidores a eso.
    pub(crate) fn contar(&mut self, gente: Vec<(SocketAddrV4, String, u64)>) {
        for (servidor, hash, cuantos) in gente {
            let Some(a) = self.archivos.get_mut(&hash) else {
                continue;
            };
            a.contestan.insert(servidor);
            let suyo = a.por_servidor.entry(servidor).or_default();
            suyo.0 = suyo.0.max(cuantos);
            self.cambian.insert(hash);
        }
    }

    pub(crate) fn cuantos(&self) -> usize {
        self.archivos.len()
    }

    /// Lo nuevo y lo que ha cambiado desde la última vez.
    pub(crate) fn recoger(&mut self) -> Vec<ResultadoEd2k> {
        let mut salen = Vec::new();
        for hash in std::mem::take(&mut self.cambian) {
            let Some(r) = self.resultado(&hash) else {
                continue;
            };
            if self.contados.get(&hash) != Some(&r) {
                self.contados.insert(hash, r.clone());
                salen.push(r);
            }
        }
        salen
    }

    /// Todo, lo que más gente comparte primero.
    pub(crate) fn todo(mut self) -> Vec<ResultadoEd2k> {
        self.recoger();
        let mut lista: Vec<_> = self.contados.into_values().collect();
        lista.sort_by(|a, b| b.fuentes.cmp(&a.fuentes).then_with(|| a.hash.cmp(&b.hash)));
        lista
    }

    fn resultado(&self, hash: &str) -> Option<ResultadoEd2k> {
        let a = self.archivos.get(hash)?;
        let (nombre, otros_nombres) = a.nombres.elegir(&self.buscadas)?;
        let completas: u64 = a.por_servidor.values().map(|v| v.1).sum();
        let nadie = !a.en_kad && a.contestan.len() >= PARA_DECIR_NADIE;
        Some(ResultadoEd2k {
            enlace: crate::amule::construir_enlace_ed2k(&nombre, a.tamano, hash),
            hash: hash.to_owned(),
            nombre,
            tamano: a.tamano,
            fuentes: Some(a.gente()).filter(|n| *n > 0 || nadie),
            completas: completas.max(a.aparte.1),
            otros_nombres,
            aviso: if self.con_virus.contains(hash) {
                Some(Aviso::Virus)
            } else {
                a.nombres.aviso(a.nota)
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hallazgo(servidor: u16, hash: &str, nombre: &str, fuentes: u64) -> Hallazgo {
        Hallazgo {
            servidor: SocketAddrV4::new([203, 0, 113, 1].into(), servidor),
            hash: hash.to_owned(),
            nombre: nombre.to_owned(),
            tamano: 700,
            fuentes,
            completas: 1,
            nota: 0,
        }
    }

    fn visto(hash: &str, nombre: &str, fuentes: u64) -> Visto {
        Visto {
            hash: hash.to_owned(),
            nombre: nombre.to_owned(),
            tamano: 700,
            fuentes,
            completas: 0,
            nota: 0,
            otros_nombres: vec![],
        }
    }

    #[test]
    fn el_mismo_archivo_es_una_fila_con_toda_su_gente() {
        let mut c = Cosecha::nueva(&["sintel".to_owned()], HashSet::from(["bb".to_owned()]));
        c.de_servidores(vec![
            hallazgo(1, "aa", "sintel.mkv", 5),
            hallazgo(2, "aa", "Sintel (2010) 720p.mkv", 5),
            hallazgo(1, "bb", "Sintel otro.mkv", 1),
        ]);
        assert_eq!(c.recoger().len(), 2);
        assert!(c.recoger().is_empty(), "sin novedades no se repite");
        // Lo del servidor conectado llega después y no añade gente nueva.
        c.de_amule(Donde::Servidor, vec![visto("aa", "sintel.mkv", 5)]);
        assert!(c.recoger().is_empty());
        c.de_amule(Donde::Servidor, vec![visto("aa", "sintel.mkv", 40)]);
        let cambios = c.recoger();
        assert_eq!((cambios.len(), cambios[0].fuentes), (1, Some(40)));
        let todo = c.todo();
        assert_eq!(todo[0].otros_nombres.len(), 1);
        assert_eq!((todo.len(), todo[1].hash.as_str()), (2, "bb"));
        assert_eq!((todo[0].aviso, todo[1].aviso), (None, Some(Aviso::Virus)));
    }

    #[test]
    fn nadie_solo_se_dice_cuando_consta() {
        let s = |n: u16| SocketAddrV4::new([203, 0, 113, 1].into(), n);
        let mut c = Cosecha::nueva(&["jazz".to_owned()], HashSet::new());
        c.de_servidores(vec![
            hallazgo(1, "aa", "jazz.mp3", 0),
            hallazgo(1, "bb", "jazz dos.mp3", 0),
            hallazgo(1, "dd", "jazz tres.mp3", 8),
        ]);
        c.de_amule(Donde::Kad, vec![visto("cc", "jazz de kad.mp3", 0)]);
        let de = |c: &mut Cosecha, hash: &str| {
            c.recoger();
            c.contados[hash].fuentes
        };
        assert_eq!(de(&mut c, "aa"), None, "aún no se ha preguntado");
        let faltan = c.por_contar(20);
        assert_eq!(faltan.len(), 3, "del que ya se sabe no se pregunta");
        assert!(c.por_contar(20).is_empty(), "una vez cada uno");
        let mut dicen: Vec<_> = (1..=3)
            .flat_map(|n| ["aa", "cc"].map(|h| (s(n), h.to_owned(), 0)))
            .collect();
        dicen.push((s(2), "bb".to_owned(), 4));
        c.contar(dicen);
        assert_eq!(de(&mut c, "aa"), Some(0), "lo dicen tres");
        assert_eq!(de(&mut c, "bb"), Some(4));
        assert_eq!(de(&mut c, "cc"), None, "en Kad lo publicó alguien");
    }

    #[test]
    fn otro_tamano_con_el_mismo_hash_no_cuenta_y_un_falso_manda() {
        let mut c = Cosecha::nueva(&["sintel".to_owned()], HashSet::new());
        let mut falso = hallazgo(1, "aa", "sintel.mkv", 5);
        falso.nota = 1;
        let mut buena = hallazgo(2, "aa", "sintel.mkv", 5);
        buena.nota = 5;
        let mut otra = hallazgo(3, "aa", "sintel.mkv", 9000);
        otra.tamano = 1;
        c.de_servidores(vec![falso, buena, otra]);
        let r = &c.todo()[0];
        assert_eq!((r.tamano, r.fuentes), (700, Some(10)));
        assert_eq!(r.aviso, Some(Aviso::Falso));
    }
}
