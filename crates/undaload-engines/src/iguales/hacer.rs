//! Poner en la carpeta de aquí lo que cuentan los otros Mac, sin perder nada de lo que hay.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};

use undaload_compartir::raiz::Raiz;
use undaload_idioma::tf;

use super::disco::{self, Apunte, Donde, Hecho, NoPasa, Yo};
use super::{Cosa, Entrada, Paso, decidir, son_muchos};
use crate::Result;
use crate::biblioteca::diario::{self, Como};
use crate::salud::Tirado;
use crate::store::Store;

/// Una carpeta de este Mac y lo que se sabe de ella.
#[derive(Clone)]
pub struct Igualador {
    base: Store,
    id: String,
    raiz: Raiz,
    yo: Yo,
}

/// Lo que ha dado mirarla.
#[derive(Debug, Default)]
pub struct Mirada {
    /// Hay algo que contar a los otros.
    pub hay: bool,
    /// Algo se estaba escribiendo: hay que volver a mirar enseguida.
    pub luego: bool,
    pub no_pasan: BTreeMap<String, NoPasa>,
}

/// Algo de otro que hay que hacer aquí.
#[derive(Clone, Debug)]
pub struct Tarea {
    pub aparato: String,
    pub entrada: Entrada,
    /// Dónde se deja mientras llega, si hay que traerlo del otro Mac.
    pub trae: Option<PathBuf>,
}

/// En qué ha quedado una tarea.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fin {
    Hecha,
    /// Se ha quedado al lado lo que había aquí.
    Doble,
    /// Aquí hay otra cosa de la que se creía. Se vuelve a mirar y se repite.
    HaCambiado,
}

impl Igualador {
    /// # Errors
    /// Si la carpeta no está.
    pub fn nuevo(base: Store, id: String, ruta: &Path, yo: Yo) -> io::Result<Self> {
        let raiz = Raiz::nueva(ruta)?;
        Ok(Self { base, id, raiz, yo })
    }

    #[must_use]
    pub fn raiz(&self) -> &Raiz {
        &self.raiz
    }

    /// ¿Sigue siendo la que se eligió, y no el hueco que deja un disco que se ha ido?
    #[must_use]
    pub fn esta(&self) -> bool {
        disco::es_ella(&self.raiz, &self.id)
    }

    /// Mira qué ha cambiado aquí y lo apunta.
    ///
    /// # Errors
    /// Si la carpeta no está: entonces no se da nada por quitado.
    pub fn mirar(&self, donde: &Donde, seguir: &dyn Fn() -> bool) -> Result<Mirada> {
        if !self.esta() {
            return Err(io::Error::from(io::ErrorKind::NotFound).into());
        }
        let sabido = match donde {
            Donde::Todo => self.base.iguales_de_aqui(&self.id, "")?,
            Donde::Estas(cuales) => {
                let mut sabido = BTreeMap::new();
                for una in cuales {
                    sabido.append(&mut self.base.iguales_de_aqui(&self.id, una)?);
                }
                sabido
            }
        };
        let visto = disco::mirar(&self.raiz, &sabido, donde, &self.yo, seguir)?;
        // Si el disco se ha ido mientras se miraba, lo que falta no es que se haya quitado.
        if !self.esta() {
            return Err(io::Error::from(io::ErrorKind::NotFound).into());
        }
        Ok(Mirada {
            hay: self.base.apuntar_iguales(&self.id, &visto.cambios)?,
            luego: visto.luego,
            no_pasan: visto.no_pasan,
        })
    }

    /// Lo que hay que hacer, en orden: primero lo que se pone y al final lo que se quita, de dentro afuera. Lo que solo hay
    /// que apuntar queda apuntado ya.
    ///
    /// # Errors
    /// Si no se puede usar la base.
    pub fn por_hacer(&self) -> Result<Vec<Tarea>> {
        let (mut ponen, mut quitan, mut hechas) = (Vec::new(), Vec::new(), Vec::new());
        let mut quedan: BTreeMap<String, Apunte> = BTreeMap::new();
        for (aparato, suya) in self.base.iguales_por_hacer(&self.id)? {
            let mia = match quedan.get(&suya.ruta) {
                Some(a) => Some(a.clone()),
                None => self.base.igual_de_aqui(&self.id, &suya.ruta)?,
            };
            match decidir(mia.as_ref().map(|m| &m.entrada), &suya) {
                Paso::Nada => hechas.push((aparato, suya)),
                Paso::Apuntar => {
                    let queda = junta(mia, &suya);
                    quedan.insert(suya.ruta.clone(), queda);
                    hechas.push((aparato, suya));
                }
                Paso::Poner | Paso::Apartar => {
                    let quita = suya.cosa == Cosa::Nada;
                    let tarea = Tarea {
                        aparato,
                        trae: self.hay_que_traer(&suya)?,
                        entrada: suya,
                    };
                    if quita { &mut quitan } else { &mut ponen }.push(tarea);
                }
            }
        }
        if !hechas.is_empty() {
            let quedan: Vec<Apunte> = quedan.into_values().collect();
            self.base.iguales_hechas(&self.id, &hechas, &quedan)?;
        }
        // Una carpeta va antes que lo de dentro al ponerla, y después al quitarla.
        quitan.sort_by(|a: &Tarea, b| b.entrada.ruta.cmp(&a.entrada.ruta));
        ponen.append(&mut quitan);
        Ok(ponen)
    }

    /// Dónde dejar un archivo mientras llega. Nada si lo mismo ya está en otro sitio de la carpeta: se ha movido o es una
    /// copia.
    ///
    /// # Errors
    /// Si no se puede leer la base o escribir en la carpeta.
    pub fn hay_que_traer(&self, suya: &Entrada) -> Result<Option<PathBuf>> {
        let Some(suma) = suya.cosa.suma() else {
            return Ok(None);
        };
        if !self.base.iguales_con_suma(&self.id, suma)?.is_empty() {
            return Ok(None);
        }
        Ok(Some(disco::sitio_de_paso(&self.raiz, suma)?))
    }

    /// Cuántos archivos se quitarían y cuántos hay, si son tantos que conviene preguntar.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn se_quitan_muchos(&self, tareas: &[Tarea]) -> Result<Option<(usize, usize)>> {
        let hay = self.base.cuantos_iguales(&self.id)?;
        let mut fuera = 0;
        // Lo que se ha movido de sitio no se quita.
        let vuelven: BTreeSet<&str> = tareas
            .iter()
            .filter_map(|t| t.entrada.cosa.suma())
            .collect();
        for t in tareas.iter().filter(|t| t.entrada.cosa == Cosa::Nada) {
            let mia = self.base.igual_de_aqui(&self.id, &t.entrada.ruta)?;
            let suma = mia.as_ref().and_then(|m| m.entrada.cosa.suma());
            fuera += usize::from(suma.is_some_and(|s| !vuelven.contains(s)));
        }
        Ok(son_muchos(fuera, hay).then_some((fuera, hay)))
    }

    /// Hace una. Lo que hubiera que traer ya ha llegado entero.
    ///
    /// # Errors
    /// Los del disco y los de la base. Lo de aquí sigue estando.
    pub fn hacer(&self, tarea: &Tarea) -> Result<Fin> {
        // Desde que se hizo la lista ha podido cambiar.
        let mia = self.base.igual_de_aqui(&self.id, &tarea.entrada.ruta)?;
        let suya = &tarea.entrada;
        let paso = decidir(mia.as_ref().map(|m| &m.entrada), suya);
        let hecha = [(tarea.aparato.clone(), suya.clone())];
        let hecho = match paso {
            Paso::Nada => {
                self.base.iguales_hechas(&self.id, &hecha, &[])?;
                return Ok(Fin::Hecha);
            }
            Paso::Apuntar => {
                let queda = junta(mia, suya);
                self.base.iguales_hechas(&self.id, &hecha, &[queda])?;
                return Ok(Fin::Hecha);
            }
            Paso::Poner if suya.cosa == Cosa::Nada => match &mia {
                Some(mia) => {
                    let ya_esta = self.esta_en_otro_sitio(mia)?;
                    let (hecho, tirado) = disco::quitar(&self.raiz, mia, ya_esta)?;
                    apuntar(&self.base, tirado);
                    hecho
                }
                None => Hecho::Si {
                    huella: None,
                    apartado: None,
                },
            },
            Paso::Poner | Paso::Apartar => {
                let Some(baja) = self.lo_traido(tarea)? else {
                    return Ok(Fin::HaCambiado);
                };
                let apartar = paso == Paso::Apartar;
                let baja = baja.as_deref();
                recoger(&self.base, &self.id, &self.raiz);
                disco::poner(&self.raiz, mia.as_ref(), suya, baja, apartar, &self.yo)?
            }
        };
        let (huella, apartado) = match hecho {
            Hecho::Si { huella, apartado } => (huella, apartado),
            Hecho::HaCambiado => return Ok(Fin::HaCambiado),
            Hecho::NoEstaVacia => return self.se_queda_la_carpeta(mia, &hecha),
        };
        let mut queda = junta(mia, suya);
        queda.huella = huella;
        self.base.iguales_hechas(&self.id, &hecha, &[queda])?;
        let Some(doble) = apartado else {
            return Ok(Fin::Hecha);
        };
        if let Some(mut carpeta) = self.base.carpeta_igual(&self.id)?
            && !carpeta.dobles.contains(&doble)
        {
            carpeta.dobles.push(doble);
            self.base.guardar_carpeta_igual(&carpeta)?;
        }
        Ok(Fin::Doble)
    }

    /// Una carpeta que había que quitar tiene algo que no pasa al otro Mac, o que se acaba de poner. Se queda, y si en su
    /// sitio iba un archivo, es él quien se aparta allí.
    fn se_queda_la_carpeta(
        &self,
        mia: Option<Apunte>,
        hecha: &[(String, Entrada); 1],
    ) -> Result<Fin> {
        let suya = &hecha[0].1;
        let dentro = format!("{}/", suya.ruta);
        let por_hacer = self.base.iguales_por_hacer(&self.id)?;
        // Quizá se vacíe cuando se quite lo de dentro, que va después.
        if por_hacer
            .iter()
            .any(|(_, e)| e.cosa == Cosa::Nada && e.ruta.starts_with(&dentro))
        {
            return Ok(Fin::HaCambiado);
        }
        let mut quedan = Vec::new();
        if let Some(mut mia) = mia.filter(|_| suya.cosa != Cosa::Nada) {
            // Sin decir que se conocía lo suyo: allí lo quitarían sin guardarlo.
            let version = &mia.entrada.version;
            mia.entrada.version = version.cambiada_en(&self.yo.aparato, disco::ahora());
            quedan.push(mia);
        }
        self.base.iguales_hechas(&self.id, hecha, &quedan)?;
        Ok(Fin::Hecha)
    }

    /// El archivo ya preparado: lo que llegó o una copia de otro de aquí. Nada por fuera si ya no se puede.
    fn lo_traido(&self, tarea: &Tarea) -> Result<Option<Option<PathBuf>>> {
        let Some(suma) = tarea.entrada.cosa.suma() else {
            return Ok(Some(None));
        };
        let baja = match &tarea.trae {
            Some(baja) if baja.is_file() => baja.clone(),
            // Otro igual lo acaba de gastar, o nunca hubo que traerlo.
            _ => {
                let baja = disco::sitio_de_paso(&self.raiz, suma)?;
                let de_aqui = self.base.iguales_con_suma(&self.id, suma)?;
                if !de_aqui
                    .iter()
                    .any(|o| disco::traer_de_aqui(&self.raiz, o, &baja))
                {
                    return Ok(None);
                }
                baja
            }
        };
        Ok(disco::ha_llegado(&baja, suma, &|| true)?.then_some(Some(baja)))
    }

    fn esta_en_otro_sitio(&self, mia: &Apunte) -> Result<bool> {
        let Some(suma) = mia.entrada.cosa.suma() else {
            return Ok(false);
        };
        let otros = self.base.iguales_con_suma(&self.id, suma)?;
        let otros = otros.iter().filter(|o| o.entrada.ruta != mia.entrada.ruta);
        // De verdad, y no solo en la base.
        Ok(otros.into_iter().any(|o| {
            let sitio = self.raiz.ruta().join(&o.entrada.ruta);
            let datos = sitio.symlink_metadata().ok();
            let ahora = datos.map(|d| undaload_compartir::raiz::Huella::en(&sitio, &d));
            ahora.zip(o.huella).is_some_and(|(a, h)| a.es_igual(&h))
        }))
    }

    /// Lleva a la Papelera de una vez las carpetas que se quitan enteras: una carpeta borrada es una cosa, y no mil. Da las
    /// tareas que quedan.
    ///
    /// # Errors
    /// Si no se puede usar la base.
    pub fn quitar_enteras(&self, tareas: Vec<Tarea>) -> Result<Vec<Tarea>> {
        let quitan: BTreeMap<&str, &Tarea> = tareas
            .iter()
            .filter(|t| t.entrada.cosa == Cosa::Nada)
            .map(|t| (t.entrada.ruta.as_str(), t))
            .collect();
        let mut fuera: BTreeSet<String> = BTreeSet::new();
        for ruta in quitan.keys() {
            let ya = ruta
                .match_indices('/')
                .any(|(i, _)| fuera.contains(&ruta[..i]));
            if ya || !self.se_quita_entera(ruta, &quitan)? {
                continue;
            }
            let Ok(tirado) = disco::a_la_papelera(&self.raiz, &self.raiz.ruta().join(ruta)) else {
                continue;
            };
            apuntar(&self.base, tirado);
            fuera.insert((*ruta).to_owned());
        }
        let en_una = |ruta: &str| {
            let encima = ruta.match_indices('/').map(|(i, _)| &ruta[..i]);
            fuera.contains(ruta) || encima.into_iter().any(|c| fuera.contains(c))
        };
        let (mut quedan, mut hechas, mut apuntes) = (Vec::new(), Vec::new(), Vec::new());
        for t in tareas {
            if t.entrada.cosa == Cosa::Nada && en_una(&t.entrada.ruta) {
                let mia = self.base.igual_de_aqui(&self.id, &t.entrada.ruta)?;
                apuntes.push(junta(mia, &t.entrada));
                hechas.push((t.aparato, t.entrada));
            } else {
                quedan.push(t);
            }
        }
        if !hechas.is_empty() {
            self.base.iguales_hechas(&self.id, &hechas, &apuntes)?;
        }
        Ok(quedan)
    }

    /// Es una carpeta, todo lo que se sabe de ella se quita, y en el disco no hay nada más ni nada distinto.
    fn se_quita_entera(&self, ruta: &str, quitan: &BTreeMap<&str, &Tarea>) -> Result<bool> {
        let dentro = self.base.iguales_de_aqui(&self.id, ruta)?;
        if dentro
            .get(ruta)
            .is_none_or(|c| c.entrada.cosa != Cosa::Carpeta)
        {
            return Ok(false);
        }
        let hay = dentro.values().filter(|a| a.entrada.cosa != Cosa::Nada);
        let mut archivos = 0;
        for a in hay {
            let Some(t) = quitan.get(a.entrada.ruta.as_str()) else {
                return Ok(false);
            };
            if decidir(Some(&a.entrada), &t.entrada) != Paso::Poner {
                return Ok(false);
            }
            // Lo que se ha movido a otro sitio no se tira: se quita de aquí, y ya está.
            if a.huella.is_some() {
                archivos += 1;
                if self.esta_en_otro_sitio(a)? {
                    return Ok(false);
                }
            }
        }
        if archivos == 0 {
            return Ok(false);
        }
        let donde = Donde::Estas(BTreeSet::from([ruta.to_owned()]));
        let visto = disco::mirar_entera(&self.raiz, &dentro, &donde, &self.yo)?;
        Ok(visto.cambios.is_empty() && !visto.luego && visto.no_pasan.is_empty())
    }
}

/// Lo que se quita aquí porque se quitó en el otro Mac se puede devolver desde la Papelera de la app, como lo demás. Si no
/// se puede apuntar, está en la del Mac.
fn apuntar(base: &Store, tirado: Option<Tirado>) {
    let Some(Tirado { de, a }) = tirado else {
        return;
    };
    let titulo = tf!("Quitar «{}», como en tu otro Mac", diario::nombre(&de));
    let como = Como::Papelera {
        torrent: None,
        ficha: None,
        seguia: None,
        ida: false,
        borrandose: false,
    };
    let ahora = i64::try_from(disco::ahora()).unwrap_or_default();
    let pasos = [diario::Paso::hecho(de, a, como)];
    if let Err(e) = base.apuntar_ya_tirados(&titulo, ahora, &pasos) {
        undaload_sistema::diario::anotar("iguales", e);
    }
}

/// Lleva a la Papelera lo que había antes de un corte, y lo apunta con el sitio del que era.
fn recoger(base: &Store, id: &str, raiz: &Raiz) {
    let quedan = disco::de_antes(raiz);
    if quedan.is_empty() {
        return;
    }
    let sabidas = base.iguales_de_aqui(id, "").unwrap_or_default();
    for quedado in quedan {
        match disco::a_la_papelera(raiz, &quedado) {
            Ok(tirado) => {
                let suya = sabidas.keys().find(|r| disco::es_de(&quedado, r));
                let de = suya.map(|r| raiz.ruta().join(r));
                let tirado = tirado.map(|t| Tirado {
                    de: de.unwrap_or(t.de),
                    a: t.a,
                });
                apuntar(base, tirado);
            }
            Err(e) => undaload_sistema::diario::anotar("iguales", e),
        }
    }
}

/// Deja de ser igual a ninguna: le quita la marca y lo que quedara de paso.
pub fn soltar(base: &Store, id: &str, raiz: &Raiz) {
    recoger(base, id, raiz);
    disco::soltar(raiz);
}

/// Lo que se sabe después de hacer caso a otro.
fn junta(mia: Option<Apunte>, suya: &Entrada) -> Apunte {
    let igual = mia.as_ref().is_some_and(|m| m.entrada.cosa == suya.cosa);
    let version = mia.as_ref().map(|m| m.entrada.version.con(&suya.version));
    let huella = mia.as_ref().and_then(|m| m.huella).filter(|_| igual);
    let entrada = match mia {
        Some(m) if igual => m.entrada,
        _ => suya.clone(),
    };
    Apunte {
        entrada: Entrada {
            version: version.unwrap_or_else(|| suya.version.clone()),
            ..entrada
        },
        huella,
    }
}

#[cfg(test)]
mod pruebas;
