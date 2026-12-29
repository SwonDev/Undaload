//! Quien da la carpeta. No sabe por dónde le llegan: recibe flujos ya abiertos.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::{Duration, Instant};

use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

use crate::catalogo::Catalogo;
use crate::invitacion::{Ficha, Invitado, Quien, Sello, Usos, ahora};
use crate::lector::{ESPERA, Lector, PASO};
use crate::protocolo::{
    self, Codigo, Hola, POR_PAGINA, Pagina, Peticion, SALUDO, TROZO, cabecera, cerrar_pagina,
};
use crate::raiz::Raiz;
use crate::ritmo::Ritmo;

/// Conexiones a la vez de una misma invitación.
pub const POR_INVITADO: usize = 16;
/// Y de todas.
const EN_TOTAL: usize = 96;
/// Las que aún no han enseñado ninguna: si están ocupadas, no se atiende a más.
const SIN_ENTRAR: usize = 32;
/// Archivos que se leen a la vez.
const LECTURAS: usize = 6;

/// Lo que se espera a que enseñen la invitación.
const PLAZO_SALUDO: Duration = Duration::from_secs(20);
/// Lo que se deja abierta una conexión que no pide nada.
const SIN_PEDIR: Duration = Duration::from_secs(5 * 60);
/// Lo que puede tardar en irse una respuesta.
const PLAZO_ENVIO: Duration = Duration::from_secs(5 * 60);
/// Lo que se hace esperar a quien no tiene invitación, para que probar no salga a cuenta.
const CASTIGO: Duration = Duration::from_secs(2);

/// Lo que sigue valiendo una de un solo uso cuando ya se lo ha llevado todo, si nadie dice que lo tiene: por si
/// el último trozo no llegó a guardarse.
const POR_SI_ACASO: Duration = Duration::from_secs(10 * 60);

/// Lo que ha pasado con una invitación desde la última vez que se preguntó.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Novedades {
    pub bytes: u64,
    /// Los que ya se ha llevado enteros, con su sitio en la carpeta.
    pub enteros: Vec<String>,
    /// La última vez que ha pedido algo, en segundos de Unix.
    pub visto: Option<u64>,
    /// Conexiones abiertas ahora.
    pub dentro: u32,
    /// Era de un solo uso y ya es de alguien. Se dice una vez.
    pub cogida: Option<Quien>,
    /// Era de un solo uso y se lo ha llevado: ya no vale.
    pub gastada: bool,
}

/// Una carpeta que se está dando.
#[derive(Clone, Debug)]
pub struct Anfitrion {
    yo: Arc<Dentro>,
}

#[derive(Debug)]
struct Dentro {
    lector: Arc<Lector>,
    nombre: RwLock<String>,
    catalogo: RwLock<Catalogo>,
    invitados: RwLock<HashMap<Sello, Arc<Entrada>>>,
    ritmo: Arc<Ritmo>,
    en_total: Arc<Semaphore>,
    sin_entrar: Semaphore,
    lecturas: Semaphore,
    en_pausa: AtomicBool,
}

#[derive(Debug)]
struct Entrada {
    invitado: Invitado,
    corte: CancellationToken,
    flujos: Arc<Semaphore>,
    abiertos: AtomicU32,
    cuenta: Mutex<Cuenta>,
    /// De quién es, si es de un solo uso y ya la ha usado alguien.
    de: Mutex<Option<Quien>>,
    gastada: AtomicBool,
}

impl Entrada {
    fn una_vez(&self) -> bool {
        matches!(self.invitado.usos, Usos::Uno(_))
    }

    fn vale(&self) -> bool {
        let se_lo_ha_llevado = || {
            cogido(self.cuenta.lock())
                .todo_dado
                .is_some_and(|cuando| cuando.elapsed() >= POR_SI_ACASO)
        };
        self.invitado.vigente() && !self.esta_gastada() && !se_lo_ha_llevado()
    }

    fn esta_gastada(&self) -> bool {
        self.gastada.load(Ordering::Acquire)
    }

    /// Una de un solo uso que ya es de otro no abre a nadie más.
    fn es_de_otro(&self, quien: Quien) -> bool {
        self.una_vez() && cogido(self.de.lock()).is_some_and(|suyo| suyo != quien)
    }

    /// La coge quien se lleva el primer trozo: pedirlo mal o no poder dárselo no la gasta. Dice si es suya.
    fn coger(&self, quien: Quien) -> bool {
        if !self.una_vez() {
            return true;
        }
        let mut de = cogido(self.de.lock());
        if de.is_none() {
            *de = Some(quien);
            cogido(self.cuenta.lock()).nuevas.cogida = Some(quien);
        }
        *de == Some(quien)
    }

    /// Se acaba cuando quien la cogió dice que ya está y consta que se le ha dado todo. Pueden llegar en
    /// cualquier orden: lo dice por otra conexión.
    fn acabar_si_toca(&self, todo: u64) {
        let cuenta = cogido(self.cuenta.lock());
        let entre_varios_dias =
            self.invitado.llevaba > 0 && self.invitado.llevaba.saturating_add(cuenta.dado) >= todo;
        if cuenta.dice_que_ya && (cuenta.todo_dado.is_some() || entre_varios_dias) {
            self.gastada.store(true, Ordering::Release);
        }
    }
}

#[derive(Debug, Default)]
struct Cuenta {
    nuevas: Novedades,
    /// Qué partes de cada archivo se ha llevado, por número.
    partes: HashMap<u32, BTreeMap<u64, u64>>,
    /// Los que se ha llevado enteros, y desde cuándo los tiene todos.
    enteros: HashSet<u32>,
    todo_dado: Option<Instant>,
    /// Bytes desde que se abrió la app.
    dado: u64,
    /// Quien la cogió dice que lo tiene todo guardado.
    dice_que_ya: bool,
}

fn cogido<T>(c: Result<T, PoisonError<T>>) -> T {
    c.unwrap_or_else(PoisonError::into_inner)
}

impl Anfitrion {
    #[must_use]
    pub fn nuevo(raiz: Raiz, nombre: String, catalogo: Catalogo, ritmo: Arc<Ritmo>) -> Self {
        Self::con(Arc::new(Lector::nuevo(raiz)), nombre, catalogo, ritmo)
    }

    /// Con un lector que conserva quien comparte: si la carpeta cambia de sitio, se lo dice a él.
    #[must_use]
    pub fn con(lector: Arc<Lector>, nombre: String, catalogo: Catalogo, ritmo: Arc<Ritmo>) -> Self {
        Self {
            yo: Arc::new(Dentro {
                lector,
                nombre: RwLock::new(nombre),
                catalogo: RwLock::new(catalogo),
                invitados: RwLock::default(),
                ritmo,
                en_total: Arc::new(Semaphore::new(EN_TOTAL)),
                sin_entrar: Semaphore::new(SIN_ENTRAR),
                lecturas: Semaphore::new(LECTURAS),
                en_pausa: AtomicBool::new(false),
            }),
        }
    }

    /// Lo que se da desde ahora.
    pub fn poner_catalogo(&self, catalogo: Catalogo) {
        *cogido(self.yo.catalogo.write()) = catalogo;
    }

    /// Cómo se llama para quien entra.
    pub fn llamar(&self, nombre: &str) {
        *cogido(self.yo.nombre.write()) = nombre.to_owned();
    }

    /// En pausa se sigue entrando, pero no se da nada.
    pub fn pausar(&self, en_pausa: bool) {
        self.yo.en_pausa.store(en_pausa, Ordering::Release);
    }

    /// Deja entrar con una invitación.
    pub fn invitar(&self, invitado: Invitado) {
        let entrada = Entrada {
            corte: CancellationToken::new(),
            flujos: Arc::new(Semaphore::new(POR_INVITADO)),
            abiertos: AtomicU32::new(0),
            cuenta: Mutex::default(),
            de: Mutex::new(match invitado.usos {
                Usos::Uno(de) => de,
                Usos::Muchos => None,
            }),
            gastada: AtomicBool::new(false),
            invitado,
        };
        let sello = entrada.invitado.sello();
        cogido(self.yo.invitados.write()).insert(sello, Arc::new(entrada));
    }

    /// Retira una invitación: no vuelve a valer y lo que estuviera bajando con ella se corta ya.
    pub fn retirar(&self, id: i64) -> bool {
        let mut todos = cogido(self.yo.invitados.write());
        let suyas = todos.extract_if(|_, e| e.invitado.id == id);
        suyas.map(|(_, e)| e.corte.cancel()).count() > 0
    }

    /// Echa a todos y no deja entrar a nadie más.
    pub fn cerrar(&self) {
        for (_, entrada) in cogido(self.yo.invitados.write()).drain() {
            entrada.corte.cancel();
        }
    }

    /// Lo nuevo de cada invitación desde la última vez.
    #[must_use]
    pub fn novedades(&self) -> Vec<(i64, Novedades)> {
        cogido(self.yo.invitados.read())
            .values()
            .map(|e| {
                let mut nuevas = std::mem::take(&mut cogido(e.cuenta.lock()).nuevas);
                nuevas.dentro = e.abiertos.load(Ordering::Relaxed);
                nuevas.gastada = e.una_vez() && e.invitado.vigente() && !e.vale();
                (e.invitado.id, nuevas)
            })
            .collect()
    }

    /// Atiende una conexión hasta que se cierra, se retira su invitación o caduca.
    pub async fn atender<F: AsyncRead + AsyncWrite + Unpin + Send>(&self, mut flujo: F) {
        let Ok(turno) = self.yo.sin_entrar.try_acquire() else {
            return;
        };
        let Ok(Ok((ficha, quien))) =
            tokio::time::timeout(PLAZO_SALUDO, leer_saludo(&mut flujo)).await
        else {
            return;
        };
        let entrada = cogido(self.yo.invitados.read())
            .get(&Sello::from(&ficha))
            .cloned();
        let Some(entrada) = entrada.filter(|e| e.vale() && !e.es_de_otro(quien)) else {
            // Con el turno cogido: mil intentos a la vez no son mil respuestas.
            tokio::time::sleep(CASTIGO).await;
            let _ = contestar_entrada(&mut flujo, Codigo::NoEntra).await;
            return;
        };
        drop(turno);
        let sitios = (
            Arc::clone(&entrada.flujos).try_acquire_owned(),
            Arc::clone(&self.yo.en_total).try_acquire_owned(),
        );
        let (Ok(_suyo), Ok(_de_todos)) = sitios else {
            let _ = contestar_entrada(&mut flujo, Codigo::AhoraNo).await;
            return;
        };
        entrada.abiertos.fetch_add(1, Ordering::Relaxed);
        let _al_salir = AlSalir(&entrada.abiertos);
        tokio::select! {
            biased;
            () = entrada.corte.cancelled() => {}
            () = hasta_que_caduque(&entrada.invitado) => {}
            _ = self.servir(&mut flujo, &entrada, quien) => {}
        }
    }

    async fn servir<F: AsyncRead + AsyncWrite + Unpin + Send>(
        &self,
        flujo: &mut F,
        entrada: &Entrada,
        quien: Quien,
    ) -> io::Result<()> {
        contestar_entrada(flujo, Codigo::Bien).await?;
        loop {
            let pedido = tokio::time::timeout(SIN_PEDIR, protocolo::leer_peticion(flujo)).await;
            let peticion = match pedido {
                Err(_) | Ok(Ok(None)) => return Ok(()),
                Ok(Ok(Some(peticion))) => peticion,
                Ok(Err(e)) => {
                    // Lo que venga detrás ya no se sabe dónde empieza.
                    enviar(flujo, &self.yo.ritmo, Codigo::Mal, &[]).await?;
                    return Err(e);
                }
            };
            // En cada petición, no solo al entrar.
            if entrada.es_de_otro(quien) || !entrada.vale() || entrada.corte.is_cancelled() {
                return enviar(flujo, &self.yo.ritmo, Codigo::NoEntra, &[]).await;
            }
            cogido(entrada.cuenta.lock()).nuevas.visto = Some(ahora());
            let (codigo, datos) = match &peticion {
                Peticion::Hola => (Codigo::Bien, self.hola(&entrada.invitado)?),
                Peticion::Hecho => {
                    // Solo la acaba quien se lo ha llevado: a otro le bastaría con decirlo para estropearla.
                    if cogido(entrada.de.lock()).is_some_and(|suyo| suyo == quien) {
                        cogido(entrada.cuenta.lock()).dice_que_ya = true;
                        entrada.acabar_si_toca(self.bytes());
                    }
                    (Codigo::Bien, Vec::new())
                }
                _ if self.yo.en_pausa.load(Ordering::Acquire) => (Codigo::AhoraNo, Vec::new()),
                Peticion::Catalogo { desde, version } => self.pagina(*desde, *version)?,
                Peticion::Trozo {
                    id,
                    sello,
                    desde,
                    largo,
                } => self.trozo(*id, *sello, *desde, *largo).await,
            };
            let servido = codigo == Codigo::Bien && matches!(peticion, Peticion::Trozo { .. });
            if servido && !entrada.coger(quien) {
                // Otro se ha llevado el primero mientras se leía este.
                return enviar(flujo, &self.yo.ritmo, Codigo::NoEntra, &[]).await;
            }
            enviar(flujo, &self.yo.ritmo, codigo, &datos).await?;
            if codigo == Codigo::Bien
                && let Peticion::Trozo { id, desde, .. } = peticion
            {
                self.apuntar(entrada, id, desde, datos.len() as u64);
                entrada.acabar_si_toca(self.bytes());
            }
        }
    }

    fn bytes(&self) -> u64 {
        cogido(self.yo.catalogo.read()).bytes()
    }

    fn hola(&self, invitado: &Invitado) -> io::Result<Vec<u8>> {
        let catalogo = cogido(self.yo.catalogo.read()).clone();
        let hola = Hola {
            nombre: cogido(self.yo.nombre.read()).clone(),
            cuantos: catalogo.cuantas() as u64,
            bytes: catalogo.bytes(),
            caduca: invitado.caduca,
            una_vez: matches!(invitado.usos, Usos::Uno(_)),
        };
        Ok(serde_json::to_vec(&hola)?)
    }

    fn pagina(&self, desde: u32, version: u64) -> io::Result<(Codigo, Vec<u8>)> {
        let catalogo = cogido(self.yo.catalogo.read()).clone();
        if version != 0 && version != catalogo.version() {
            return Ok((Codigo::Cambiado, Vec::new()));
        }
        let mut siguientes = catalogo.piezas().range(desde..).map(|(_, p)| p);
        let piezas = siguientes
            .by_ref()
            .take(POR_PAGINA)
            .map(|p| (p.id, p.fuera.clone(), p.huella.tamano, p.sello))
            .collect();
        let pagina = Pagina {
            version: catalogo.version(),
            piezas,
            sigue: siguientes.next().map(|p| p.id),
        };
        Ok((Codigo::Bien, cerrar_pagina(&pagina)?))
    }

    async fn trozo(&self, id: u32, sello: u64, desde: u64, largo: u32) -> (Codigo, Vec<u8>) {
        let pieza = cogido(self.yo.catalogo.read()).piezas().get(&id).cloned();
        let Some(pieza) = pieza.filter(|p| p.sello == sello) else {
            return (Codigo::Cambiado, Vec::new());
        };
        let cabe = largo <= TROZO
            && desde
                .checked_add(u64::from(largo))
                .is_some_and(|hasta| hasta <= pieza.huella.tamano)
            && (largo > 0 || pieza.huella.tamano == 0);
        if !cabe {
            return (Codigo::Mal, Vec::new());
        }
        let hasta = Instant::now() + ESPERA;
        loop {
            let Ok(turno) = self.yo.lecturas.acquire().await else {
                return (Codigo::AhoraNo, Vec::new());
            };
            let (yo, suya) = (Arc::clone(&self.yo), Arc::clone(&pieza));
            let leido = tokio::task::spawn_blocking(move || {
                let leido = yo.lector.leer_ya(&suya, desde, largo as usize);
                leido.map_err(|e| (e.kind(), yo.lector.esta()))
            })
            .await;
            // El turno, fuera: mientras se espera puede leer otro.
            drop(turno);
            match leido {
                Ok(Ok(datos)) => return (Codigo::Bien, datos),
                Ok(Err((io::ErrorKind::NotFound, esta))) if self.sigue_saliendo(id, sello) => {
                    if Instant::now() < hasta {
                        tokio::time::sleep(PASO).await;
                    } else if esta {
                        return (Codigo::Cambiado, Vec::new());
                    } else {
                        // La que falta es la carpeta entera: el archivo no ha cambiado.
                        return (Codigo::AhoraNo, Vec::new());
                    }
                }
                // Ya no está, no se puede leer o no se le ha podido quitar el lugar: no sale.
                _ => return (Codigo::Cambiado, Vec::new()),
            }
        }
    }

    fn sigue_saliendo(&self, id: u32, sello: u64) -> bool {
        let catalogo = cogido(self.yo.catalogo.read());
        catalogo.piezas().get(&id).is_some_and(|p| p.sello == sello)
    }

    fn apuntar(&self, entrada: &Entrada, id: u32, desde: u64, largo: u64) {
        let catalogo = cogido(self.yo.catalogo.read()).clone();
        let pieza = catalogo.piezas().get(&id).cloned();
        let mut cuenta = cogido(entrada.cuenta.lock());
        cuenta.nuevas.bytes += largo;
        cuenta.dado += largo;
        let Some(pieza) = pieza else { return };
        let partes = cuenta.partes.entry(id).or_default();
        let antes = entera(partes, pieza.huella.tamano);
        sumar(partes, desde, desde + largo);
        let ahora = entera(partes, pieza.huella.tamano);
        // Uno vacío está entero desde antes de pedirlo, y se puede pedir dos veces si se corta.
        let vacio = pieza.huella.tamano == 0 && !cuenta.enteros.contains(&id);
        if ahora && (!antes || vacio) {
            cuenta.nuevas.enteros.push(pieza.real.clone());
            cuenta.enteros.insert(id);
            let todo = catalogo.piezas().keys().all(|n| cuenta.enteros.contains(n));
            if entrada.una_vez() && todo {
                cuenta.todo_dado.get_or_insert_with(Instant::now);
            }
        }
    }
}

struct AlSalir<'a>(&'a AtomicU32);

impl Drop for AlSalir<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Junta `desde..hasta` con lo que ya se había llevado.
fn sumar(partes: &mut BTreeMap<u64, u64>, mut desde: u64, mut hasta: u64) {
    /// Quien pida migajas salteadas no llena la memoria: deja de llevarse la cuenta de ese archivo.
    const PEDAZOS: usize = 1_024;
    if partes.len() >= PEDAZOS {
        return;
    }
    while let Some((&a, &b)) = partes.range(..=hasta).next_back() {
        if b < desde {
            break;
        }
        desde = desde.min(a);
        hasta = hasta.max(b);
        partes.remove(&a);
    }
    partes.insert(desde, hasta);
}

fn entera(partes: &BTreeMap<u64, u64>, tamano: u64) -> bool {
    partes.get(&0).is_some_and(|hasta| *hasta >= tamano)
}

async fn hasta_que_caduque(invitado: &Invitado) {
    let Some(caduca) = invitado.caduca else {
        return std::future::pending().await;
    };
    while invitado.vigente() {
        // El reloj puede cambiar y el Mac, dormirse: se vuelve a mirar cada poco.
        let falta = Duration::from_secs(caduca.saturating_sub(ahora()).clamp(1, 30));
        tokio::time::sleep(falta).await;
    }
}

async fn leer_saludo<F: AsyncRead + Unpin>(flujo: &mut F) -> io::Result<(Ficha, Quien)> {
    let mut saludo = [0; 8];
    flujo.read_exact(&mut saludo).await?;
    if &saludo != SALUDO {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut ficha = [0; 32];
    flujo.read_exact(&mut ficha).await?;
    let mut quien = [0; 16];
    flujo.read_exact(&mut quien).await?;
    Ok((Ficha(ficha), Quien(quien)))
}

async fn contestar_entrada<F: AsyncWrite + Unpin>(flujo: &mut F, codigo: Codigo) -> io::Result<()> {
    flujo.write_all(&[codigo as u8]).await?;
    flujo.flush().await
}

async fn enviar<F: AsyncWrite + Unpin>(
    flujo: &mut F,
    ritmo: &Ritmo,
    codigo: Codigo,
    datos: &[u8],
) -> io::Result<()> {
    /// Con un límite puesto sale a poquitos, no de golpe.
    const SORBO: usize = 8 << 10;
    flujo.write_all(&cabecera(codigo, datos.len())).await?;
    for sorbo in datos.chunks(SORBO) {
        ritmo.pasar(sorbo.len()).await;
        tokio::time::timeout(PLAZO_ENVIO, flujo.write_all(sorbo)).await??;
    }
    tokio::time::timeout(PLAZO_ENVIO, flujo.flush()).await?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn las_partes_se_juntan() {
        let mut p = BTreeMap::new();
        for (a, b) in [(10, 20), (30, 40), (0, 5), (18, 31)] {
            sumar(&mut p, a, b);
        }
        assert_eq!(
            p.clone().into_iter().collect::<Vec<_>>(),
            [(0, 5), (10, 40)]
        );
        assert!(!entera(&p, 40));
        // Dos veces la misma mitad no es el archivo entero.
        sumar(&mut p, 0, 5);
        assert!(!entera(&p, 40));
        sumar(&mut p, 5, 10);
        assert!(entera(&p, 40) && !entera(&p, 41));
        let mut vacio = BTreeMap::new();
        assert!(!entera(&vacio, 0));
        sumar(&mut vacio, 0, 0);
        assert!(entera(&vacio, 0));
    }
}
