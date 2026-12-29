//! Lo que Undine apunta de la persona para otro día: qué le gusta, en qué idioma lo quiere, qué ha visto.
//!
//! Primero se escribe en el cuaderno de la app, que manda, y después se le da a Engram, que es con quien se busca. Lo apuntado no depende
//! de que él vaya: si está caído, colgado o su base se ha estropeado, se contesta con el cuaderno y él se rehace de ahí.
//!
//! Lo guarda también [Engram](https://github.com/Gentleman-Programming/engram), un programa pequeño que va encerrado: solo ve su carpeta, no
//! llega a Internet y contesta únicamente a quien tiene la llave de esta vez. Los datos son de Undaload; si la persona usa Engram para
//! otra cosa, el suyo ni se mira. Se abre al hacer falta, a los pocos minutos sin usarlo se cierra, y si la app desaparece acaba solo.
//!
//! Engram, al borrar, deja el texto en su archivo hasta que otro lo pise. Aquí se compacta cada vez: lo que se borra, se borra.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::io::{AsyncBufReadExt as _, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::Mutex;
use undaload_sistema::caja::{Caja, Permisos};

use crate::Result;
use crate::componentes::GestorComponentes;
pub use crate::cuaderno::Pendiente;
use crate::cuaderno::{self, Cuaderno, Hoja, Nota};

/// Todo lo de Undine va bajo un solo nombre: aquí no hay proyectos.
const DE_QUIEN: &str = "undine";
/// Lo que se espera a que arranque. La primera vez prepara su base.
const ARRANQUE: Duration = Duration::from_secs(10);
/// Lo que se espera a cada respuesta: son milisegundos.
const PLAZO: Duration = Duration::from_secs(5);
/// Sin usarlo este rato, se cierra.
const REPOSO: Duration = Duration::from_secs(180);
/// Letras de un apunte. Más no es un apunte.
pub const MAX_APUNTE: usize = 600;
const MAX_TEMA: usize = 80;
/// Lo que se espera a que busque. Pasado, se busca en el cuaderno.
const BUSCAR: Duration = Duration::from_millis(800);
/// Si no se le puede dar lo apuntado, cada cuánto se vuelve a probar.
const REINTENTOS: [Duration; 5] = [
    Duration::from_secs(2),
    Duration::from_secs(10),
    Duration::from_secs(60),
    Duration::from_secs(300),
    Duration::from_secs(1_200),
];
/// Los que se guardan. Al llegar aquí no se apunta nada más hasta que se borre algo.
pub const MAX_APUNTES: usize = 20_000;
const SU_BASE: &str = "engram.db";
/// Cómo se llama en Engram cada apunte del cuaderno.
const CLAVE: &str = "undine-";

/// Algo que Undine recuerda.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Apunte {
    /// Con qué se corrige o se borra.
    pub id: i64,
    /// De qué va, en dos o tres palabras. De cada tema hay uno: el nuevo sustituye al de antes.
    pub tema: String,
    /// Lo apuntado.
    pub dice: String,
    /// Cuándo se apuntó o se cambió, en hora universal: «2026-12-29 04:49:42».
    pub cuando: String,
    /// De dónde sale.
    pub de: Origen,
}

/// Lo que sabe, para llevarlo a otro Mac: también lo que ha contado y aún no se ha mirado.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Traslado {
    pub apuntes: Vec<Apunte>,
    pub pendientes: Vec<Pendiente>,
}

impl Traslado {
    #[must_use]
    pub fn vacio(&self) -> bool {
        self.apuntes.is_empty() && self.pendientes.is_empty()
    }
}

/// De dónde sale un apunte, y cómo hay que tratarlo.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Origen {
    /// Dónde lo ha dicho, lo último al final: al cambiar un apunte se sigue sabiendo dónde dijo lo de antes.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub donde: Vec<Sitio>,
    /// Algo que duele: se sabe, y no se saca.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub delicado: bool,
}

/// Dónde dijo algo.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sitio {
    /// La conversación.
    pub charla: String,
    /// Cuándo, en segundos Unix.
    pub cuando: i64,
    /// Sus palabras, como las escribió. Con ellas se encuentra también al buscar.
    pub dicho: String,
}

/// Como lo tiene Engram. En su texto va lo apuntado y, en otra línea, de dónde sale.
#[derive(Clone, Debug, Deserialize)]
struct Guardado {
    id: i64,
    title: String,
    content: String,
    #[serde(default)]
    topic_key: Option<String>,
    #[serde(default)]
    updated_at: String,
}

impl Guardado {
    /// Qué apunte del cuaderno es.
    fn suyo(&self) -> Option<i64> {
        self.topic_key.as_deref()?.strip_prefix(CLAVE)?.parse().ok()
    }

    /// Lo que dice y de dónde sale.
    fn partido(&self) -> (String, Origen) {
        let leida = self.content.rsplit_once('\n').and_then(|(dice, de)| {
            Some((dice.to_owned(), serde_json::from_str::<Origen>(de).ok()?))
        });
        leida.unwrap_or_else(|| (self.content.clone(), Origen::default()))
    }

    fn es(&self, nota: &Nota) -> bool {
        self.suyo() == Some(nota.id) && self.title == nota.tema && self.content == en_su_texto(nota)
    }
}

fn en_su_texto(nota: &Nota) -> String {
    let de = serde_json::to_string(&nota.de).unwrap_or_default();
    format!("{}\n{de}", nota.dice)
}

struct EnMarcha {
    proceso: Child,
    /// Mientras esté abierta sigue en marcha. Se cierra sola con la app, también si la matan.
    _entrada: ChildStdin,
    raiz: String,
    llave: String,
    http: reqwest::Client,
    usado: Instant,
}

/// Los apuntes de Undine.
#[derive(Clone)]
pub struct Apuntes {
    gestor: Option<GestorComponentes>,
    /// El programa, si no lo trae el gestor.
    puesto: Option<PathBuf>,
    datos: PathBuf,
    cuaderno: Cuaderno,
    en_marcha: Arc<Mutex<Option<EnMarcha>>>,
    /// Ya hay quien le está dando lo que falta, y ha llegado algo más mientras.
    pasando: Arc<(AtomicBool, AtomicBool)>,
    /// En esta sesión ya se ha mirado que tenga lo mismo que el cuaderno.
    conciliado: Arc<AtomicBool>,
}

impl std::fmt::Debug for Apuntes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Apuntes").finish_non_exhaustive()
    }
}

impl Apuntes {
    /// El cuaderno va en `cuaderno` y lo de Engram en `datos`. Las dos carpetas son suyas enteras. Trae el programa con `gestor` si falta.
    #[must_use]
    pub fn nuevos(
        gestor: GestorComponentes,
        cuaderno: impl Into<PathBuf>,
        datos: impl Into<PathBuf>,
    ) -> Self {
        Self::con(
            Some(gestor),
            dentro_de_la_app(),
            cuaderno.into(),
            datos.into(),
        )
    }

    /// Con ese programa, sin traer nada.
    #[must_use]
    pub fn con_programa(programa: impl Into<PathBuf>, datos: impl Into<PathBuf>) -> Self {
        let datos = datos.into();
        let cuaderno = datos.with_file_name("cuaderno-de-undine");
        Self::con(None, Some(programa.into()), cuaderno, datos)
    }

    fn con(
        gestor: Option<GestorComponentes>,
        puesto: Option<PathBuf>,
        cuaderno: PathBuf,
        datos: PathBuf,
    ) -> Self {
        Self {
            gestor,
            puesto,
            cuaderno: Cuaderno::en(cuaderno),
            datos,
            en_marcha: Arc::default(),
            pasando: Arc::default(),
            conciliado: Arc::default(),
        }
    }

    /// ¿Se ha apuntado algo alguna vez? No arranca nada.
    #[must_use]
    pub fn hay(&self) -> bool {
        self.cuaderno.hay() || self.datos.join(SU_BASE).is_file()
    }

    async fn leer(&self) -> Result<Option<Hoja>> {
        let suyo = self.cuaderno.clone();
        tokio::task::spawn_blocking(move || suyo.leer()).await?
    }

    async fn cambiar<R: Send + 'static>(
        &self,
        cambio: impl FnOnce(&mut Hoja) -> R + Send + 'static,
    ) -> Result<R> {
        let suyo = self.cuaderno.clone();
        tokio::task::spawn_blocking(move || suyo.cambiar(cambio)).await?
    }

    /// Apunta algo. Si ya había un apunte de ese tema, lo sustituye.
    ///
    /// # Errors
    /// Si está vacío, no cabe o no se puede escribir.
    pub async fn guardar(&self, tema: &str, dice: &str) -> Result<Apunte> {
        self.guardar_de(tema, dice, Origen::default()).await
    }

    /// Lo mismo, diciendo de dónde sale.
    ///
    /// # Errors
    /// Si está vacío, no cabe o no se puede escribir.
    pub async fn guardar_de(&self, tema: &str, dice: &str, de: Origen) -> Result<Apunte> {
        let uno = limpio(tema, dice, de).ok_or("no hay nada que apuntar")?;
        let puesto = self.cambiar(move |h| poner(h, uno)).await?;
        self.pasar_luego();
        puesto.map(Into::into)
    }

    /// Ya se han mirado los primeros `vistos` mensajes de lo que contó en esa conversación: se apunta lo que ha salido, se quita lo que ya
    /// no es, y lo contado deja de estar pendiente. Todo de una vez: o las tres cosas, o ninguna.
    ///
    /// # Errors
    /// Si no se puede escribir. Lo contado sigue pendiente.
    pub async fn mirado(
        &self,
        charla: &str,
        vistos: usize,
        apunta: Vec<(String, String, Origen)>,
        quita: Vec<String>,
    ) -> Result<()> {
        let charla = charla.to_owned();
        let apunta = apunta.into_iter();
        let apunta: Vec<_> = apunta
            .filter_map(|(tema, dice, de)| limpio(&tema, &dice, de))
            .collect();
        self.cambiar(move |h| {
            // O cabe todo o no se toca nada: lo contado sigue pendiente, y se le sigue contando con sus palabras.
            let nuevo = |tema: &String| h.notas.iter().all(|n| n.tema != *tema);
            let nuevos = apunta.iter().filter(|(tema, ..)| nuevo(tema)).count();
            if h.notas.len() + nuevos > MAX_APUNTES {
                return Err("ya no caben más apuntes");
            }
            for (tema, dice, de) in apunta {
                h.poner(&tema, &dice, de, &cuaderno::ahora());
            }
            let sobran = h.notas.iter().filter(|n| quita.contains(&n.tema));
            for id in sobran.map(|n| n.id).collect::<Vec<_>>() {
                h.quitar(id);
            }
            h.mirados(&charla, vistos);
            Ok(())
        })
        .await??;
        self.pasar_luego();
        Ok(())
    }

    /// Deja escrito lo que ha contado en una conversación y aún no se ha mirado. Sustituye a lo que hubiera de esa. Para el hilo de las
    /// escrituras: espera al disco.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn dejar_pendiente(&self, suyo: Pendiente) -> Result<()> {
        // Sin nada que dejar no se estrena un cuaderno.
        if suyo.turnos.iter().any(|(suya, _)| *suya) || self.cuaderno.hay() {
            self.cuaderno.cambiar(|h| h.dejar(suyo))?;
        }
        Ok(())
    }

    /// Lo que ha contado y aún no se ha mirado.
    ///
    /// # Errors
    /// Si no se puede leer.
    pub async fn pendientes(&self) -> Result<Vec<Pendiente>> {
        Ok(self.leer().await?.unwrap_or_default().pendientes)
    }

    /// Los que tienen que ver con `que`, el que más primero. Vale con que coincida una palabra. Si Engram no contesta, se busca en el
    /// cuaderno.
    ///
    /// # Errors
    /// Si no se puede leer el cuaderno.
    pub async fn buscar(&self, que: &str, cuantos: usize) -> Result<Vec<Apunte>> {
        let que = en_una_linea(que, MAX_APUNTE);
        let notas = self.notas().await?;
        if notas.is_empty() || que.is_empty() {
            return Ok(Vec::new());
        }
        let suyos = tokio::time::timeout(BUSCAR, self.en_engram(&que, cuantos)).await;
        let mut orden: Vec<i64> = match suyos {
            Ok(Ok(suyos)) => suyos,
            otro => {
                if let Ok(Err(e)) = otro {
                    undaload_sistema::diario::anotar("apuntes", e);
                }
                // Puede haberse quedado colgado: que se compruebe, y si hace falta se levante otro.
                self.conciliado.store(false, Ordering::Release);
                self.pasar_luego();
                Vec::new()
            }
        };
        for id in en_el_cuaderno(&notas, &que) {
            if !orden.contains(&id) {
                orden.push(id);
            }
        }
        let suya = |id: &i64| notas.iter().find(|n| n.id == *id).cloned();
        Ok(orden
            .iter()
            .filter_map(suya)
            .take(cuantos)
            .map(Into::into)
            .collect())
    }

    async fn en_engram(&self, que: &str, cuantos: usize) -> Result<Vec<i64>> {
        let mut suyo = self.en_marcha.lock().await;
        let con = self.abierto(&mut suyo).await?;
        let cuantos = cuantos.to_string();
        let ruta = reqwest::Url::parse_with_params(
            &format!("{}/search", con.raiz),
            [
                ("project", DE_QUIEN),
                ("match_mode", "any"),
                ("limit", cuantos.as_str()),
                ("q", que),
            ],
        )?;
        let hallados: Vec<Guardado> = con.leer(con.http.get(ruta)).await?;
        self.dentro_de_un_rato();
        Ok(hallados.iter().filter_map(Guardado::suyo).collect())
    }

    /// Las notas del cuaderno. Si se ha estropeado del todo, o no lo había, antes se recoge lo que tenga Engram.
    async fn notas(&self) -> Result<Vec<Nota>> {
        let hoja = self.leer().await?;
        if hoja.as_ref().is_none_or(|h| h.por_recoger) && self.datos.join(SU_BASE).is_file() {
            self.pasar().await?;
            return Ok(self.leer().await?.unwrap_or_default().notas);
        }
        Ok(hoja.unwrap_or_default().notas)
    }

    /// Todos, el último primero. No espera a Engram.
    ///
    /// # Errors
    /// Si no se puede leer el cuaderno.
    pub async fn todos(&self) -> Result<Vec<Apunte>> {
        if !self.hay() {
            return Ok(Vec::new());
        }
        let mut notas = self.notas().await?;
        notas.sort_by(|a, b| (&b.cuando, b.id).cmp(&(&a.cuando, a.id)));
        Ok(notas.into_iter().map(Into::into).collect())
    }

    /// Cambia lo que dice uno. De lo que decía antes no queda nada.
    ///
    /// # Errors
    /// Si ya no está o no se puede escribir.
    pub async fn corregir(&self, id: i64, dice: &str) -> Result<Apunte> {
        let dice = en_una_linea(dice, MAX_APUNTE);
        if dice.is_empty() {
            return Err("no hay nada que apuntar".into());
        }
        let puesto = self
            .cambiar(move |h| {
                let antes = h.notas.iter().find(|n| n.id == id).cloned()?;
                // Con otro número: así Engram borra el de antes, con sus versiones.
                h.quitar(id);
                Some(h.poner(&antes.tema, &dice, antes.de, &cuaderno::ahora()))
            })
            .await?;
        let puesto = puesto.ok_or("ese apunte ya no está")?;
        self.olvidar_en_engram().await?;
        Ok(puesto.into())
    }

    /// Borra uno, y no queda ni en los archivos. De lo que esté sin mirar quita también lo que cumpla `es`.
    ///
    /// # Errors
    /// Si no se puede escribir, o si Engram se queda con ello.
    pub async fn borrar(&self, id: i64, es: impl Fn(&str) -> bool + Send + 'static) -> Result<()> {
        if !self.hay() {
            return Ok(());
        }
        self.cambiar(move |h| {
            h.quitar(id);
            for suyos in [&mut h.pendientes, &mut h.rescatados] {
                for p in suyos.iter_mut() {
                    p.turnos.retain(|(suya, texto)| !suya || !es(texto));
                }
                suyos.retain(|p| p.turnos.iter().any(|(suya, _)| *suya));
            }
        })
        .await?;
        self.olvidar_en_engram().await
    }

    /// Todo lo que sabe, para una copia. Espera al disco.
    ///
    /// # Errors
    /// Si no se puede leer.
    pub fn para_copia(&self) -> Result<Traslado> {
        let hoja = self.cuaderno.leer()?.unwrap_or_default();
        let mut pendientes = hoja.pendientes;
        for p in hoja.rescatados {
            if pendientes.iter().all(|q| q.charla != p.charla) {
                pendientes.push(p);
            }
        }
        Ok(Traslado {
            apuntes: hoja.notas.into_iter().map(Into::into).collect(),
            pendientes,
        })
    }

    /// Lo que añade o cambia algo aquí de lo que trae una copia: es lo mismo que pondría [`Self::traer`], para enseñarlo antes. De un mismo
    /// tema vale el último.
    ///
    /// # Errors
    /// Si no se puede leer.
    pub fn que_anade(&self, mut de: Traslado) -> Result<Traslado> {
        let hoja = self.cuaderno.leer()?.unwrap_or_default();
        de.apuntes.retain(|a| anade(&hoja, a));
        de.pendientes
            .retain(|p| hoja.pendientes.iter().all(|q| q.charla != p.charla));
        Ok(de)
    }

    /// Suma lo de una copia a lo de aquí. A Engram se le da después. Espera al disco.
    ///
    /// # Errors
    /// Si no se puede escribir: entonces no se trae nada.
    pub fn traer(&self, de: Traslado) -> Result<()> {
        if de.vacio() {
            return Ok(());
        }
        self.cuaderno.cambiar(|h| {
            for a in de.apuntes {
                if let Some((tema, dice, suyo)) = limpio(&a.tema, &a.dice, a.de.clone())
                    && anade(h, &a)
                    && h.notas.len() < MAX_APUNTES
                {
                    h.poner(&tema, &dice, suyo, &a.cuando);
                }
            }
            for p in de.pendientes {
                if h.pendientes.iter().all(|q| q.charla != p.charla) {
                    h.dejar(p);
                }
            }
        })
    }

    /// De una conversación que se borra tampoco queda lo que no se ha mirado.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub fn sin_lo_de(&self, charlas: &[String]) -> Result<()> {
        if self.cuaderno.hay() {
            self.cuaderno.cambiar(|h| {
                h.pendientes.retain(|p| !charlas.contains(&p.charla));
                h.rescatados.retain(|p| !charlas.contains(&p.charla));
            })?;
        }
        Ok(())
    }

    /// ¿Se ha perdido algo que haya que buscar en las conversaciones guardadas? Dice desde qué fecha; vacía, desde el principio. Antes se
    /// recoge lo que tenga Engram. Sin cuaderno ni Engram dice que sí: quien pregunta sabe si ha contado algo alguna vez.
    ///
    /// # Errors
    /// Si el cuaderno no se deja leer.
    pub async fn falta_algo(&self) -> Result<Option<String>> {
        let en_engram = self.datos.join(SU_BASE);
        if self.hay()
            && let Err(e) = self.pasar().await
        {
            undaload_sistema::diario::anotar("apuntes", e);
        }
        Ok(match self.leer().await? {
            // Engram puede tenerlo todavía: otra vez será.
            Some(h) if h.por_recoger && en_engram.is_file() => None,
            Some(h) => h.por_rescatar,
            None => Some(String::new()),
        })
    }

    /// Pone a la espera lo que se ha encontrado en las conversaciones guardadas de después de esa fecha. Se mira con calma, de lo más viejo a
    /// lo más nuevo.
    ///
    /// # Errors
    /// Si no se puede escribir.
    pub async fn rescatar(&self, mut de: Vec<Pendiente>, desde: &str) -> Result<()> {
        de.retain(|p| cuaderno::fecha_de(p.cuando).as_str() > desde);
        if de.is_empty() && !self.cuaderno.hay() {
            return Ok(());
        }
        self.cambiar(move |h| h.rescatar(de)).await
    }

    /// Lo rescatado que falta por mirar. Nada, si no se ha perdido nada.
    ///
    /// # Errors
    /// Si no se puede leer.
    pub async fn rescatados(&self) -> Result<Option<Vec<Pendiente>>> {
        let hoja = self.leer().await?.unwrap_or_default();
        let faltan = hoja.por_rescatar.is_some() || !hoja.rescatados.is_empty();
        Ok(faltan.then_some(hoja.rescatados))
    }

    /// Como [`Self::mirado`], con lo rescatado. Vale desde cuando lo dijo: si de eso se sabe algo posterior, se queda lo posterior.
    ///
    /// # Errors
    /// Si no se puede escribir. Lo rescatado sigue a la espera.
    pub async fn mirado_lo_rescatado(
        &self,
        charla: &str,
        vistos: usize,
        apunta: Vec<(String, String, Origen)>,
        quita: Vec<String>,
    ) -> Result<()> {
        let charla = charla.to_owned();
        let apunta = apunta.into_iter();
        let apunta: Vec<_> = apunta
            .filter_map(|(tema, dice, de)| limpio(&tema, &dice, de))
            .collect();
        self.cambiar(move |h| {
            let Some(i) = h.rescatados.iter().position(|p| p.charla == charla) else {
                return Ok(());
            };
            let entonces = cuaderno::fecha_de(h.rescatados[i].cuando);
            for (tema, dice, de) in apunta {
                match h.notas.iter().find(|n| n.tema == tema) {
                    Some(n) if n.cuando > entonces => continue,
                    None if h.notas.len() >= MAX_APUNTES => return Err("ya no caben más apuntes"),
                    _ => {}
                }
                h.poner(&tema, &dice, de, &entonces);
            }
            let sobran = h.notas.iter();
            let sobran = sobran.filter(|n| quita.contains(&n.tema) && n.cuando <= entonces);
            for id in sobran.map(|n| n.id).collect::<Vec<_>>() {
                h.quitar(id);
            }
            let turnos = &mut h.rescatados[i].turnos;
            turnos.drain(..vistos.min(turnos.len()));
            if !turnos.iter().any(|(suya, _)| *suya) {
                h.rescatados.remove(i);
            }
            Ok(())
        })
        .await??;
        self.pasar_luego();
        Ok(())
    }

    /// Lo olvidado se borra de Engram ya. Si no hay manera, se le quita la base entera, y se rehace con lo que queda en el cuaderno.
    async fn olvidar_en_engram(&self) -> Result<()> {
        if self.pasar().await.is_ok() {
            return Ok(());
        }
        let mut suyo = self.en_marcha.lock().await;
        self.vaciar(&mut suyo).await?;
        drop(suyo);
        self.pasar_luego();
        Ok(())
    }

    /// Los borra todos, y también lo que ha contado y no se ha mirado: se quitan las dos carpetas enteras.
    ///
    /// # Errors
    /// Si no se pueden quitar.
    pub async fn borrar_todos(&self) -> Result<()> {
        let mut suyo = self.en_marcha.lock().await;
        cerrar(suyo.take()).await;
        let cuaderno = self.cuaderno.clone();
        tokio::task::spawn_blocking(move || cuaderno.borrar()).await??;
        quitar(&self.datos).await
    }

    /// Lo cierra ya, si está abierto.
    pub async fn soltar(&self) {
        cerrar(self.en_marcha.lock().await.take()).await;
    }

    /// Le da a Engram lo que le falte, sin que nadie espere. Si no puede, lo vuelve a probar al rato.
    pub fn pasar_luego(&self) {
        let (va, mas) = &*self.pasando;
        mas.store(true, Ordering::Release);
        if va.swap(true, Ordering::AcqRel) {
            return;
        }
        let suyo = self.clone();
        tokio::spawn(async move {
            let (va, mas) = &*suyo.pasando;
            let mut veces = REINTENTOS.iter();
            loop {
                mas.store(false, Ordering::Release);
                match suyo.pasar().await {
                    Ok(()) => veces = REINTENTOS.iter(),
                    Err(e) => {
                        undaload_sistema::diario::anotar("apuntes", e);
                        let Some(espera) = veces.next() else { break };
                        tokio::time::sleep(*espera).await;
                        continue;
                    }
                }
                if !mas.load(Ordering::Acquire) {
                    break;
                }
            }
            va.store(false, Ordering::Release);
            // Pudo llegar algo justo al acabar.
            if mas.load(Ordering::Acquire) {
                suyo.pasar_luego();
            }
        });
    }

    /// Deja a Engram con lo mismo que el cuaderno, y comprueba que lo tiene. Si a la segunda no puede, se le quita la base y se rehace.
    ///
    /// # Errors
    /// Si el programa no está o no hay manera. El cuaderno no cambia.
    async fn pasar(&self) -> Result<()> {
        let Some(hoja) = self.leer_o_recoger().await? else {
            return Ok(());
        };
        if hoja.al_dia() && self.conciliado.load(Ordering::Acquire) {
            return Ok(());
        }
        let mut suyo = self.en_marcha.lock().await;
        // Que no esté el programa no dice nada de su base.
        self.programa().await?;
        for vez in 0..3 {
            match self.igualar(&mut suyo).await {
                Ok(()) => {
                    self.conciliado.store(true, Ordering::Release);
                    self.dentro_de_un_rato();
                    return Ok(());
                }
                Err(e) if vez == 2 => return Err(e),
                Err(e) => {
                    undaload_sistema::diario::anotar("apuntes", e);
                    cerrar(suyo.take()).await;
                    if vez == 1 {
                        self.vaciar(&mut suyo).await?;
                    }
                }
            }
        }
        Ok(())
    }

    /// La hoja. Si no hay cuaderno y Engram tiene algo, una nueva, para recogerlo.
    async fn leer_o_recoger(&self) -> Result<Option<Hoja>> {
        let hoja = self.leer().await?;
        if hoja.is_none() && self.datos.join(SU_BASE).is_file() {
            return Ok(Some(Hoja::default()));
        }
        Ok(hoja)
    }

    /// Se le quita todo lo que tiene. El cuaderno sabe que hay que dárselo otra vez.
    async fn vaciar(&self, suyo: &mut Option<EnMarcha>) -> Result<()> {
        cerrar(suyo.take()).await;
        self.conciliado.store(false, Ordering::Release);
        // Si el cuaderno es nuevo, puede tener lo único que queda: se saca de su archivo lo que se deje leer.
        let base = self.datos.join(SU_BASE);
        let salvado = tokio::task::spawn_blocking(move || salvar(&base)).await?;
        self.cambiar(move |h| {
            if std::mem::take(&mut h.por_recoger) {
                let habia = h.notas.len();
                recoger(h, &salvado);
                h.recogidos(habia);
            }
            h.otra_vez();
        })
        .await?;
        quitar(&self.datos).await
    }

    async fn igualar(&self, suyo: &mut Option<EnMarcha>) -> Result<()> {
        let mut tiene = todos(self.abierto(suyo).await?).await?;
        let hoja = self
            .cambiar({
                let tiene = tiene.clone();
                move |h| {
                    if std::mem::take(&mut h.por_recoger) {
                        let habia = h.notas.len();
                        recoger(h, &tiene);
                        h.recogidos(habia);
                    }
                    h.clone()
                }
            })
            .await?;
        // Lo olvidado, lo repetido y lo que no conste en el cuaderno se va, y no queda ni en su archivo.
        let mut sobran = Vec::new();
        let constan: HashSet<i64> = hoja.notas.iter().map(|n| n.id).collect();
        let mut quedan: HashMap<i64, Guardado> = HashMap::new();
        for g in std::mem::take(&mut tiene) {
            match g.suyo().filter(|id| constan.contains(id)) {
                Some(id) if !quedan.contains_key(&id) => {
                    quedan.insert(id, g);
                }
                _ => sobran.push(g.id),
            }
        }
        if !sobran.is_empty() {
            let con = self.abierto(suyo).await?;
            for id in &sobran {
                let ruta = format!("/observations/{id}?hard=true&expected_project={DE_QUIEN}");
                let _: Value = con.pide(reqwest::Method::DELETE, &ruta, None).await?;
            }
        }
        if !sobran.is_empty() || !hoja.por_borrar.is_empty() {
            cerrar(suyo.take()).await;
            let base = self.datos.join(SU_BASE);
            tokio::task::spawn_blocking(move || compactar(&base)).await??;
        }
        let con = self.abierto(suyo).await?;
        for nota in &hoja.notas {
            if quedan.get(&nota.id).is_some_and(|g| g.es(nota)) {
                continue;
            }
            let clave = format!("{CLAVE}{}", nota.id);
            let _: Value = con
                .pide(
                    reqwest::Method::POST,
                    "/observations",
                    Some(&json!({
                        "session_id": DE_QUIEN, "project": DE_QUIEN, "scope": "personal", "type": "apunte",
                        "title": nota.tema, "content": en_su_texto(nota), "topic_key": clave, "capture_prompt": false,
                    })),
                )
                .await?;
        }
        // Que haya dicho que sí no basta: se vuelve a leer.
        let tiene = todos(con).await?;
        let cuantos = tiene.len();
        let suyos = tiene.into_iter().filter_map(|g| Some((g.suyo()?, g)));
        let tiene: HashMap<i64, Guardado> = suyos.collect();
        let esta = |n: &Nota| tiene.get(&n.id).is_some_and(|g| g.es(n));
        if !hoja.notas.iter().all(esta) || cuantos != hoja.notas.len() {
            return Err("Engram no ha guardado bien los apuntes".into());
        }
        self.cambiar(move |h| {
            h.por_borrar.retain(|id| !hoja.por_borrar.contains(id));
            let dadas: HashMap<i64, Nota> = hoja.notas.into_iter().map(|n| (n.id, n)).collect();
            for n in &mut h.notas {
                // Si ha cambiado mientras, esa aún no la tiene.
                let dada = dadas.get(&n.id);
                n.pasado |= dada.is_some_and(|m| m.dice == n.dice && m.de == n.de);
            }
        })
        .await
    }

    /// Dónde está el programa.
    async fn programa(&self) -> Result<PathBuf> {
        match (&self.puesto, &self.gestor) {
            (Some(puesto), _) if puesto.is_file() => Ok(puesto.clone()),
            (None, Some(gestor)) => gestor.asegurar_apuntes(&|_, _| {}).await,
            _ => Err("no está instalado".into()),
        }
    }

    /// El que está en marcha; si no hay ninguno, lo arranca.
    async fn abierto<'a>(&self, suyo: &'a mut Option<EnMarcha>) -> Result<&'a EnMarcha> {
        let vivo = suyo
            .as_mut()
            .is_some_and(|e| matches!(e.proceso.try_wait(), Ok(None)));
        if !vivo {
            *suyo = None;
            let programa = self.programa().await?;
            *suyo = Some(arrancar(&programa, &self.datos).await?);
        }
        let con = suyo.as_mut().ok_or("Engram no ha arrancado")?;
        con.usado = Instant::now();
        Ok(con)
    }

    /// Se cierra si pasa el rato sin que lo use nadie.
    fn dentro_de_un_rato(&self) {
        let suyo = Arc::clone(&self.en_marcha);
        tokio::spawn(async move {
            tokio::time::sleep(REPOSO).await;
            let mut suyo = suyo.lock().await;
            if suyo.as_ref().is_some_and(|e| e.usado.elapsed() >= REPOSO) {
                cerrar(suyo.take()).await;
            }
        });
    }
}

/// Sin saltos ni espacios de más, y con un tope de letras.
fn en_una_linea(texto: &str, tope: usize) -> String {
    let junto = texto.split_whitespace().collect::<Vec<_>>().join(" ");
    junto
        .chars()
        .take(tope)
        .collect::<String>()
        .trim()
        .to_owned()
}

/// Lo que se apunta, recortado a lo que cabe. Nada, si no dice nada.
fn limpio(tema: &str, dice: &str, mut de: Origen) -> Option<(String, String, Origen)> {
    let (tema, dice) = (en_una_linea(tema, MAX_TEMA), en_una_linea(dice, MAX_APUNTE));
    for sitio in &mut de.donde {
        sitio.dicho = en_una_linea(&sitio.dicho, MAX_APUNTE);
    }
    (!tema.is_empty() && !dice.is_empty()).then_some((tema, dice, de))
}

fn anade(h: &Hoja, a: &Apunte) -> bool {
    let suyo = h.notas.iter().find(|n| n.tema == a.tema);
    suyo.is_none_or(|n| n.cuando < a.cuando && n.dice != a.dice)
}

fn poner(h: &mut Hoja, (tema, dice, de): (String, String, Origen)) -> Result<Nota> {
    if h.notas.len() >= MAX_APUNTES && h.notas.iter().all(|n| n.tema != tema) {
        return Err("ya no caben más apuntes".into());
    }
    Ok(h.poner(&tema, &dice, de, &cuaderno::ahora()))
}

/// Lo que tenía Engram y no está en el cuaderno. De un tema que ya esté manda el cuaderno.
fn recoger(h: &mut Hoja, tiene: &[Guardado]) {
    let mut suyos: Vec<&Guardado> = tiene.iter().collect();
    suyos.sort_by(|a, b| a.updated_at.cmp(&b.updated_at));
    // Lo que se ha olvidado y él aún no ha borrado no vuelve.
    let olvidados = h.por_borrar.clone();
    for g in suyos
        .into_iter()
        .filter(|g| g.suyo().is_none_or(|id| !olvidados.contains(&id)))
    {
        if h.notas
            .iter()
            .any(|n| n.tema == g.title && n.cuando >= g.updated_at)
        {
            continue;
        }
        let (dice, de) = g.partido();
        h.poner(&g.title, &dice, de, &g.updated_at);
    }
}

/// Lo que se deje leer de su base sin pasar por él, hasta donde llegue.
fn salvar(base: &Path) -> Vec<Guardado> {
    let lee = || -> rusqlite::Result<Vec<Guardado>> {
        let base = rusqlite::Connection::open_with_flags(
            base,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        let mut filas = base.prepare(
            "SELECT id, title, content, topic_key, updated_at FROM observations WHERE deleted_at IS NULL",
        )?;
        let filas = filas.query_map([], |f| {
            Ok(Guardado {
                id: f.get(0)?,
                title: f.get(1)?,
                content: f.get(2)?,
                topic_key: f.get(3)?,
                updated_at: f.get(4)?,
            })
        })?;
        Ok(filas.map_while(rusqlite::Result::ok).collect())
    };
    lee().unwrap_or_default()
}

/// Los del cuaderno que llevan alguna de esas palabras, el que más lleva primero.
fn en_el_cuaderno(notas: &[Nota], que: &str) -> Vec<i64> {
    let llano = |t: &str| undaload_sources::rank::plegar(t).to_lowercase();
    // Las palabras, enteras o por dentro: «películas» lleva «película», pero 17 no es 7.
    let (mut enteras, mut trozos) = (Vec::new(), Vec::new());
    for palabra in llano(que).split(|c: char| !c.is_alphanumeric()) {
        let letras: Vec<char> = palabra.chars().collect();
        if letras.iter().any(|c| u32::from(*c) > 0x2e80) {
            trozos.extend(letras.windows(2).map(|p| p.iter().collect::<String>()));
        } else if letras.iter().any(char::is_ascii_digit) {
            enteras.push(palabra.to_owned());
        } else if letras.len() > 2 {
            // «de», «mi» y «la» están en todas.
            trozos.push(palabra.to_owned());
        }
    }
    let mut suyos: Vec<(usize, i64)> = notas
        .iter()
        .filter_map(|n| {
            let dichos = n.de.donde.iter().map(|d| d.dicho.as_str());
            let todo: Vec<&str> = [n.tema.as_str(), &n.dice]
                .into_iter()
                .chain(dichos)
                .collect();
            let todo = llano(&todo.join(" "));
            let suelta = |p: &&String| {
                todo.split(|c: char| !c.is_alphanumeric())
                    .any(|t| t == p.as_str())
            };
            let lleva = trozos.iter().filter(|p| todo.contains(p.as_str())).count()
                + enteras.iter().filter(suelta).count();
            (lleva > 0).then_some((lleva, n.id))
        })
        .collect();
    suyos.sort_by(|a, b| b.cmp(a));
    suyos.into_iter().map(|(_, id)| id).collect()
}

/// El que va dentro de la app, firmado con ella.
fn dentro_de_la_app() -> Option<PathBuf> {
    let programa = std::env::current_exe().ok()?.canonicalize().ok()?;
    let suyo = programa.with_file_name("undaload-apuntes");
    suyo.is_file().then_some(suyo)
}

async fn quitar(carpeta: &Path) -> Result<()> {
    match tokio::fs::remove_dir_all(carpeta).await {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

async fn todos(con: &EnMarcha) -> Result<Vec<Guardado>> {
    let ruta = format!("/observations?project={DE_QUIEN}&limit={}", MAX_APUNTES * 2);
    con.pide(reqwest::Method::GET, &ruta, None).await
}

impl EnMarcha {
    async fn pide<T: serde::de::DeserializeOwned>(
        &self,
        como: reqwest::Method,
        ruta: &str,
        cuerpo: Option<&Value>,
    ) -> Result<T> {
        let mut pide = self.http.request(como, format!("{}{ruta}", self.raiz));
        if let Some(cuerpo) = cuerpo {
            pide = pide.json(cuerpo);
        }
        self.leer(pide).await
    }

    async fn leer<T: serde::de::DeserializeOwned>(
        &self,
        pide: reqwest::RequestBuilder,
    ) -> Result<T> {
        let respuesta = pide.bearer_auth(&self.llave).timeout(PLAZO).send().await?;
        let estado = respuesta.status();
        if !estado.is_success() {
            // Lo que cuenta puede llevar lo apuntado: al diario solo va el número.
            return Err(crate::fallos::ajeno(
                "Undine no ha podido mirar sus apuntes",
                format_args!("engram: {estado}"),
            ));
        }
        Ok(respuesta.json().await?)
    }
}

/// Lo que dice al estar listo.
#[derive(Deserialize)]
struct Listo {
    endpoint: String,
}

async fn arrancar(programa: &Path, datos: &Path) -> Result<EnMarcha> {
    cuaderno::crear_carpeta(datos)?;
    let llave = llave()?;
    let programa = programa.canonicalize()?;
    let mut orden = Caja {
        programa: &programa,
        lee: None,
        escribe: Some(datos),
        puerto: None,
    }
    .orden_con(&Permisos {
        atiende_donde_le_den: true,
        ..Permisos::default()
    })?;
    orden
        .args(["serve", "--session-owned"])
        .current_dir(datos)
        // Su carpeta personal es esta: ni la del Engram de la persona ni sus ajustes.
        .env("HOME", datos)
        .env("TMPDIR", datos)
        .env("ENGRAM_DATA_DIR", datos)
        .env("ENGRAM_PROJECT", DE_QUIEN)
        .env("ENGRAM_TOKEN", &llave)
        .env("ENGRAM_NO_UPDATE_CHECK", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut proceso = Command::from(orden).kill_on_drop(true).spawn()?;
    let entrada = proceso.stdin.take().ok_or("sin entrada")?;
    let salida = proceso.stdout.take().ok_or("sin salida")?;
    let mut linea = String::new();
    tokio::time::timeout(ARRANQUE, BufReader::new(salida).read_line(&mut linea))
        .await
        .map_err(|_| "no contesta")??;
    let listo: Listo = serde_json::from_str(&linea).map_err(|_| "Engram no ha arrancado")?;
    if !crate::salida::es_de_este_mac(&listo.endpoint) {
        return Err("Engram no atiende en este Mac".into());
    }
    let con = EnMarcha {
        proceso,
        _entrada: entrada,
        raiz: listo.endpoint,
        llave,
        http: crate::salida::a_este_mac()?,
        usado: Instant::now(),
    };
    let sesion = json!({"id": DE_QUIEN, "project": DE_QUIEN, "directory": ""});
    let _: Value = con
        .pide(reqwest::Method::POST, "/sessions", Some(&sesion))
        .await?;
    Ok(con)
}

/// Se le cierra la entrada, que es como se le dice que acabe, y se espera a que deje su archivo entero.
async fn cerrar(suyo: Option<EnMarcha>) {
    let Some(EnMarcha {
        mut proceso,
        _entrada: entrada,
        ..
    }) = suyo
    else {
        return;
    };
    drop(entrada);
    if tokio::time::timeout(PLAZO, proceso.wait()).await.is_err() {
        let _ = proceso.kill().await;
    }
}

/// La de esta vez, en hexadecimal: 32 bytes al azar.
fn llave() -> Result<String> {
    use std::io::Read as _;
    let mut azar = [0_u8; 32];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut azar)?;
    Ok(crate::hash::hexadecimal(&azar))
}

/// Rehace el archivo sin lo que se ha borrado.
fn compactar(base: &Path) -> Result<()> {
    let base = rusqlite::Connection::open(base)?;
    base.busy_timeout(PLAZO)?;
    base.execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn carpeta(caso: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("undaload-apuntes-{caso}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn queda(dir: &Path, frase: &str) -> bool {
        let archivos = std::fs::read_dir(dir).expect("carpeta").flatten();
        archivos
            .filter_map(|a| std::fs::read(a.path()).ok())
            .any(|d| d.windows(frase.len()).any(|t| t == frase.as_bytes()))
    }

    #[test]
    fn un_apunte_va_en_una_linea_y_no_crece_sin_fin() {
        assert_eq!(
            en_una_linea("  le gusta\n el  terror ", 600),
            "le gusta el terror"
        );
        assert_eq!(en_una_linea("看过《卧虎藏龙》", 2), "看过");
        assert!(en_una_linea(" \n ", 600).is_empty());
    }

    #[test]
    fn lleva_de_donde_sale_y_uno_de_antes_se_lee_igual() {
        let leer = |content: &str| -> (String, Origen) {
            let suyo = json!({"id": 3, "title": "equipo", "content": content, "updated_at": "2026-12-29 04:49:42"});
            serde_json::from_value::<Guardado>(suyo)
                .expect("se lee")
                .partido()
        };
        assert_eq!(
            leer("Es del Betis"),
            ("Es del Betis".to_owned(), Origen::default())
        );
        let (dice, de) = leer(
            "Es del Betis\n{\"donde\":[{\"charla\":\"17-a\",\"cuando\":7,\"dicho\":\"soy del betis\"}]}",
        );
        assert_eq!(dice, "Es del Betis");
        assert_eq!((de.donde[0].charla.as_str(), de.delicado), ("17-a", false));
    }

    #[tokio::test]
    async fn sin_nada_apuntado_no_se_arranca_ni_se_baja_nada() {
        let dir = carpeta("nada");
        let apuntes = Apuntes::con_programa("/no/existe", &dir);
        assert!(!apuntes.hay());
        assert!(apuntes.todos().await.expect("vacío").is_empty());
        assert!(apuntes.buscar("terror", 5).await.expect("vacío").is_empty());
        apuntes.borrar(3, |_| false).await.expect("nada que borrar");
        apuntes.borrar_todos().await.expect("nada que borrar");
        assert!(!dir.exists());
    }

    fn uno(dicho: &str, delicado: bool) -> Origen {
        Origen {
            donde: vec![Sitio {
                charla: "17-a".to_owned(),
                cuando: 1_798_000_000,
                dicho: dicho.to_owned(),
            }],
            delicado,
        }
    }

    /// Sin Engram, o con uno que no va, todo sigue: se apunta, se busca, se corrige y se olvida.
    #[tokio::test]
    async fn sin_engram_no_se_nota() {
        let dir = carpeta("sin").join("apuntes");
        let a = Apuntes::con_programa("/no/existe", &dir);
        let suya = a.guardar_de(
            "su madre",
            "La operan pronto",
            uno("a mi madre la operan de la cadera", true),
        );
        let suya = suya.await.expect("se apunta");
        a.guardar("equipo", "Es del Cádiz")
            .await
            .expect("se apunta");
        a.guardar("球队", "支持曼联，已经二十年了")
            .await
            .expect("se apunta");
        for (que, tema) in [
            ("cadera operación", "su madre"),
            ("¿de qué equipo es?", "equipo"),
            ("曼联", "球队"),
            ("CADIZ", "equipo"),
        ] {
            let hay = a.buscar(que, 5).await.expect("busca");
            assert_eq!(hay.first().map(|a| a.tema.as_str()), Some(tema), "{que}");
        }
        assert!(a.buscar("coche", 5).await.expect("busca").is_empty());
        let cambiada = a
            .corregir(suya.id, "Ya está en casa")
            .await
            .expect("corrige");
        assert_eq!(cambiada.de, suya.de);
        a.borrar(cambiada.id, |_| false).await.expect("borra");
        // Al volver a abrir la app sigue igual.
        let otra = Apuntes::con_programa("/no/existe", &dir);
        let temas: Vec<String> = otra
            .todos()
            .await
            .expect("todos")
            .into_iter()
            .map(|a| a.tema)
            .collect();
        assert_eq!(temas.len(), 2, "{temas:?}");
        assert!(!queda(&dir.with_file_name("cuaderno-de-undine"), "cadera"));
        otra.borrar_todos().await.expect("borra todo");
        assert!(!otra.hay());
        std::fs::remove_dir_all(dir.parent().expect("suya")).expect("limpio");
    }

    /// Lo que cuenta queda escrito antes de mirarlo, y al olvidarlo se va también de ahí.
    #[tokio::test]
    async fn lo_contado_espera_en_el_cuaderno_y_se_puede_olvidar() {
        let dir = carpeta("espera").join("apuntes");
        let a = Apuntes::con_programa("/no/existe", &dir);
        let dicho = |t: &str| (true, t.to_owned());
        let suyo = |charla: &str, turnos| Pendiente {
            charla: charla.to_owned(),
            cuando: 7,
            turnos,
        };
        a.dejar_pendiente(suyo("x", Vec::new())).expect("nada");
        assert!(!a.hay(), "sin nada que dejar no se estrena");
        a.dejar_pendiente(suyo(
            "a",
            vec![dicho("soy del Racing"), dicho("tengo fiebre")],
        ))
        .expect("deja");
        a.dejar_pendiente(suyo("b", vec![dicho("leo en un Kobo")]))
            .expect("deja");
        a.borrar(0, |t| t.contains("fiebre")).await.expect("olvida");
        a.mirado(
            "a",
            1,
            vec![(
                "equipo".to_owned(),
                "Es del Racing".to_owned(),
                Origen::default(),
            )],
            Vec::new(),
        )
        .await
        .expect("mira");
        assert_eq!(
            a.pendientes().await.expect("lee"),
            [suyo("b", vec![dicho("leo en un Kobo")])]
        );
        a.sin_lo_de(&["b".to_owned()]).expect("borra la charla");
        assert!(a.pendientes().await.expect("lee").is_empty());
        assert_eq!(a.todos().await.expect("todos").len(), 1);
        std::fs::remove_dir_all(dir.parent().expect("suya")).expect("limpio");
    }

    /// Con todo dañado menos las conversaciones: lo que se encuentre en ellas espera, se mira de lo viejo a lo nuevo y no pisa lo posterior.
    #[tokio::test]
    async fn lo_perdido_vuelve_de_las_conversaciones() {
        let dir = carpeta("rescate").join("apuntes");
        let a = Apuntes::con_programa("/no/existe", &dir);
        assert_eq!(a.falta_algo().await.expect("mira").as_deref(), Some(""));
        a.rescatar(Vec::new(), "").await.expect("nada");
        assert!(!a.hay(), "sin nada que rescatar no se estrena");
        a.guardar("equipo", "Es del Betis").await.expect("apunta");
        assert_eq!(a.falta_algo().await.expect("mira"), None);
        assert_eq!(a.rescatados().await.expect("lee"), None);
        let suya = dir.with_file_name("cuaderno-de-undine");
        for n in [
            "cuaderno.json",
            "cuaderno.copia.json",
            "cuaderno.esperando.json",
        ] {
            std::fs::write(suya.join(n), "nada que se entienda").expect("estropea");
        }
        assert_eq!(a.rescatados().await.expect("lee"), Some(Vec::new()));
        assert_eq!(a.falta_algo().await.expect("mira").as_deref(), Some(""));
        let suyo = |charla: &str, cuando, dice: &str| Pendiente {
            charla: charla.to_owned(),
            cuando,
            turnos: vec![(true, dice.to_owned())],
        };
        let (viejo, nuevo) = (
            suyo("a", 1_000, "soy del Betis"),
            suyo("b", 2_000, "ahora del Cádiz"),
        );
        a.rescatar(vec![nuevo.clone(), viejo.clone()], "")
            .await
            .expect("espera");
        assert_eq!(a.falta_algo().await.expect("mira"), None);
        assert_eq!(a.rescatados().await.expect("lee"), Some(vec![viejo, nuevo]));
        let sale = |dice: &str| {
            let tema = "equipo".to_owned();
            vec![(tema, dice.to_owned(), Origen::default())]
        };
        // Aunque lo viejo se mire después, manda lo último que dijo.
        a.mirado_lo_rescatado("b", 1, sale("Es del Cádiz"), Vec::new())
            .await
            .expect("mira");
        a.mirado_lo_rescatado("a", 1, sale("Es del Betis"), vec!["equipo".to_owned()])
            .await
            .expect("mira");
        let hay = a.todos().await.expect("todos");
        assert_eq!((hay.len(), hay[0].dice.as_str()), (1, "Es del Cádiz"));
        assert_eq!(a.rescatados().await.expect("lee"), None);
        std::fs::remove_dir_all(dir.parent().expect("suya")).expect("limpio");
    }

    /// Con el cuaderno lleno no se apunta más, y lo contado no se pierde: sigue pendiente.
    #[tokio::test]
    async fn si_no_cabe_lo_contado_se_queda_pendiente() {
        let dir = carpeta("lleno").join("apuntes");
        let a = Apuntes::con_programa("/no/existe", &dir);
        a.cambiar(|h| {
            for n in 0..MAX_APUNTES {
                h.poner(&format!("tema {n}"), "algo", Origen::default(), "x");
            }
        })
        .await
        .expect("llena");
        let suyo = Pendiente {
            charla: "a".to_owned(),
            cuando: 7,
            turnos: vec![(true, "soy del Racing".to_owned())],
        };
        a.dejar_pendiente(suyo.clone()).expect("deja");
        let sale = |tema: &str| {
            let dice = "Es del Racing".to_owned();
            vec![(tema.to_owned(), dice, Origen::default())]
        };
        let nuevo = a.mirado("a", 1, sale("equipo"), Vec::new()).await;
        assert!(nuevo.is_err());
        assert_eq!(a.pendientes().await.expect("lee"), [suyo]);
        // Lo que cambia uno que ya está, sí.
        a.mirado("a", 1, sale("tema 7"), Vec::new())
            .await
            .expect("cabe");
        assert!(a.pendientes().await.expect("lee").is_empty());
        std::fs::remove_dir_all(dir.parent().expect("suya")).expect("limpio");
    }

    /// A otro Mac van los apuntes y lo que falta por mirar. De un tema vale el último, venga de donde venga.
    #[test]
    fn se_lleva_a_otro_mac_y_se_suma_a_lo_de_alli() {
        let raiz = carpeta("mudanza");
        let en = |mac: &str| Apuntes::con_programa("/no/existe", raiz.join(mac).join("apuntes"));
        let (viejo, nuevo) = (en("viejo"), en("nuevo"));
        let pon = |a: &Apuntes, tema: &str, dice: &str, cuando: &str| {
            a.cuaderno
                .cambiar(|h| h.poner(tema, dice, Origen::default(), cuando))
                .expect("pone");
        };
        pon(&viejo, "equipo", "Es del Betis", "2026-12-01 10:00:00");
        pon(&viejo, "lectura", "Lee en un Kobo", "2026-12-03 10:00:00");
        pon(&nuevo, "equipo", "Es del Cádiz", "2026-12-02 10:00:00");
        pon(&nuevo, "lectura", "Lee en papel", "2026-12-02 10:00:00");
        let falta = Pendiente {
            charla: "17-1".to_owned(),
            cuando: 7,
            turnos: vec![(true, "tengo una perra".to_owned())],
        };
        viejo.dejar_pendiente(falta.clone()).expect("deja");
        // Como viaja: escrito en un archivo.
        let copia = serde_json::to_string(&viejo.para_copia().expect("lee")).expect("json");
        let copia: Traslado = serde_json::from_str(&copia).expect("json");
        let anade = nuevo.que_anade(copia.clone()).expect("mira");
        assert_eq!((anade.apuntes.len(), anade.pendientes.len()), (1, 1));
        assert_eq!(anade.apuntes[0].dice, "Lee en un Kobo");
        nuevo.traer(copia.clone()).expect("trae");
        nuevo.traer(copia).expect("dos veces da lo mismo");
        let hay = nuevo.para_copia().expect("lee");
        let dice: Vec<&str> = hay.apuntes.iter().map(|a| a.dice.as_str()).collect();
        assert_eq!(dice, ["Es del Cádiz", "Lee en un Kobo"]);
        assert_eq!(hay.pendientes, [falta]);
        std::fs::remove_dir_all(raiz).expect("limpio");
    }

    async fn de_verdad(caso: &str) -> (Apuntes, PathBuf, PathBuf) {
        let programa = std::env::var_os("UNDALOAD_ENGRAM").expect("UNDALOAD_ENGRAM");
        let raiz = carpeta(caso);
        let datos = raiz.join("apuntes");
        let programa = PathBuf::from(programa);
        (Apuntes::con_programa(&programa, &datos), raiz, programa)
    }

    /// Lo que tiene Engram de cada apunte, por su nombre.
    async fn en_engram(a: &Apuntes) -> Vec<(String, String)> {
        let mut suyo = a.en_marcha.lock().await;
        let con = a.abierto(&mut suyo).await.expect("abre");
        let hay = todos(con).await.expect("todos");
        let mut hay: Vec<_> = hay
            .iter()
            .map(|g| (g.title.clone(), g.partido().0))
            .collect();
        hay.sort();
        hay
    }

    async fn igual(a: &Apuntes) {
        a.pasar().await.expect("se iguala");
        assert!(a.leer().await.expect("lee").expect("hay").al_dia());
        let suyos = a.todos().await.expect("todos").into_iter();
        let mut suyos: Vec<_> = suyos.map(|x| (x.tema, x.dice)).collect();
        suyos.sort();
        assert_eq!(en_engram(a).await, suyos);
    }

    /// Con el de verdad: `UNDALOAD_ENGRAM=/ruta/a/engram`.
    #[tokio::test]
    #[ignore = "necesita el programa"]
    async fn el_de_verdad_apunta_busca_corrige_y_borra() {
        let (a, raiz, programa) = de_verdad("de-verdad").await;
        a.guardar(
            "cine de terror",
            "Le gusta el terror de los setenta: frase-primera.",
        )
        .await
        .expect("guarda");
        a.guardar("idioma", "Quiere las películas en versión original.")
            .await
            .expect("guarda");
        igual(&a).await;
        // «pelicula», sin tilde y en singular, encuentra «películas».
        let hallados = a
            .en_engram("¿qué pelicula le pongo?", 5)
            .await
            .expect("busca");
        assert!(!hallados.is_empty());
        let suyo = a.guardar_de(
            "familia",
            "Hay una operación pronto",
            uno("a mi madre la operan de la cadera", true),
        );
        let suyo = suyo.await.expect("guarda");
        igual(&a).await;
        let otro = a
            .guardar("cine de terror", "Ya no le gusta el terror: frase-segunda.")
            .await
            .expect("guarda");
        let bueno = a
            .corregir(otro.id, "El terror, solo si es antiguo.")
            .await
            .expect("corrige");
        a.borrar(suyo.id, |_| false).await.expect("borra");
        igual(&a).await;
        a.soltar().await;
        for frase in ["frase-primera", "frase-segunda", "cadera"] {
            assert!(
                !queda(&raiz.join("apuntes"), frase),
                "{frase} sigue en Engram"
            );
            assert!(
                !queda(&raiz.join("cuaderno-de-undine"), frase),
                "{frase} sigue en el cuaderno"
            );
        }
        // Al volver a abrir la app, sigue ahí.
        let otra = Apuntes::con_programa(&programa, raiz.join("apuntes"));
        igual(&otra).await;
        assert!(
            otra.todos()
                .await
                .expect("todos")
                .iter()
                .any(|x| x.dice == bueno.dice)
        );
        otra.borrar_todos().await.expect("borra todo");
        assert_eq!(std::fs::read_dir(&raiz).expect("raíz").count(), 0);
        std::fs::remove_dir_all(raiz).expect("limpio");
    }

    /// Muerto, colgado, con la base rota de tres maneras o sin ella: se sigue contestando al momento, y al acabar tiene lo mismo.
    #[tokio::test]
    #[ignore = "necesita el programa"]
    async fn aunque_engram_falle_no_falta_nada_y_se_levanta_solo() {
        let (a, raiz, _) = de_verdad("falla").await;
        for n in 0..12 {
            a.guardar(&format!("tema {n}"), &format!("dice {n}"))
                .await
                .expect("guarda");
        }
        igual(&a).await;
        let base = raiz.join("apuntes").join(SU_BASE);
        let senal = |suyo: &Option<EnMarcha>, cual: i32| {
            let pid = suyo
                .as_ref()
                .and_then(|e| e.proceso.id())
                .expect("en marcha");
            // SAFETY: es el proceso que ha lanzado esta prueba.
            assert_eq!(unsafe { libc::kill(pid.cast_signed(), cual) }, 0);
        };
        for fallo in [
            "muerto", "colgado", "cortada", "cambiada", "vacía", "sin ella",
        ] {
            match fallo {
                "muerto" => senal(&*a.en_marcha.lock().await, libc::SIGKILL),
                "colgado" => senal(&*a.en_marcha.lock().await, libc::SIGSTOP),
                _ => {
                    a.soltar().await;
                    let entera = std::fs::read(&base).expect("base");
                    match fallo {
                        "cortada" => std::fs::write(&base, &entera[..entera.len() / 3]),
                        "cambiada" => std::fs::write(&base, vec![0x41; entera.len()]),
                        "vacía" => std::fs::write(&base, ""),
                        _ => std::fs::remove_file(&base),
                    }
                    .expect("estropea");
                }
            }
            let empieza = Instant::now();
            let hay = a.buscar("tema 7", 3).await.expect("busca");
            assert!(hay.iter().any(|x| x.tema == "tema 7"), "{fallo}: {hay:?}");
            assert_eq!(a.todos().await.expect("todos").len(), 12, "{fallo}");
            assert!(
                empieza.elapsed() < Duration::from_secs(1),
                "{fallo}: {:?}",
                empieza.elapsed()
            );
            a.guardar("equipo", fallo).await.expect("guarda");
            a.borrar(a.todos().await.expect("todos")[0].id, |_| false)
                .await
                .expect("borra");
            a.conciliado.store(false, Ordering::Release);
            igual(&a).await;
        }
        a.borrar_todos().await.expect("limpio");
        std::fs::remove_dir_all(raiz).expect("limpio");
    }

    /// Lo que hace la prueba siguiente desde fuera: apunta y mira lo contado sin parar, con Engram detrás, y dice lo que ya consta.
    #[tokio::test]
    #[ignore = "lo lanza la otra prueba"]
    async fn apunta_hasta_que_lo_maten() {
        use std::io::Write as _;
        let Some(raiz) = std::env::var_os("UNDALOAD_APUNTES").map(PathBuf::from) else {
            return;
        };
        let programa = std::env::var_os("UNDALOAD_ENGRAM").expect("UNDALOAD_ENGRAM");
        let a = Apuntes::con_programa(programa, raiz.join("apuntes"));
        let mut consta = std::fs::File::options()
            .append(true)
            .open(raiz.join("consta"))
            .expect("abre");
        let desde = std::env::var("UNDALOAD_DESDE").expect("desde");
        for n in desde.parse::<u64>().expect("número").. {
            // Primero lo contado, como está escrito; después, el apunte que sale de ahí.
            let suyo = Pendiente {
                charla: format!("charla {n}"),
                cuando: 7,
                turnos: vec![(true, format!("dice {n}"))],
            };
            a.dejar_pendiente(suyo).expect("deja");
            writeln!(consta, "{n}").expect("consta");
            let sale = (format!("tema {n}"), format!("dice {n}"), Origen::default());
            a.mirado(&format!("charla {n}"), 1, vec![sale], Vec::new())
                .await
                .expect("mira");
        }
    }

    /// Mil cosas contadas, matando de golpe la app y Engram en momentos al azar: cada una está una vez, como apunte o esperando, y al acabar
    /// Engram tiene exactamente lo mismo.
    #[tokio::test]
    #[ignore = "necesita el programa"]
    async fn matando_la_app_y_engram_no_falta_ni_se_repite_nada() {
        let (a, raiz, _) = de_verdad("mata").await;
        std::fs::create_dir_all(&raiz).expect("raíz");
        std::fs::write(raiz.join("consta"), "").expect("empieza");
        let constan = || {
            let dice = std::fs::read_to_string(raiz.join("consta")).expect("se lee");
            let suyos = dice.lines().filter_map(|l| l.parse::<u64>().ok());
            suyos.collect::<Vec<_>>()
        };
        let mut azar = std::process::id();
        let mut al_azar = |hasta: u32| {
            azar = azar.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            u64::from((azar >> 16) % hasta)
        };
        let empieza = Instant::now();
        while constan().len() < 1_000 {
            assert!(
                empieza.elapsed() < Duration::from_secs(600),
                "van {}",
                constan().len()
            );
            let desde = constan().last().map_or(0, |n| n + 1);
            let mut hijo = std::process::Command::new(std::env::current_exe().expect("esta"))
                .args([
                    "--ignored",
                    "--exact",
                    "apuntes::tests::apunta_hasta_que_lo_maten",
                ])
                .env("UNDALOAD_APUNTES", &raiz)
                .env("UNDALOAD_DESDE", desde.to_string())
                .stdout(Stdio::null())
                .spawn()
                .expect("arranca");
            // Unas veces cae antes Engram, y la app sigue un rato sin él.
            std::thread::sleep(Duration::from_millis(100 + al_azar(1_200)));
            if al_azar(2) == 0 {
                let suyo = hijo.id().to_string();
                let _ = std::process::Command::new("/usr/bin/pkill")
                    .args(["-9", "-P", &suyo])
                    .status();
                std::thread::sleep(Duration::from_millis(al_azar(600)));
            }
            hijo.kill().expect("mata");
            hijo.wait().expect("acaba");
            let hoja = a.leer().await.expect("se lee").unwrap_or_default();
            for n in constan() {
                let apuntado = hoja
                    .notas
                    .iter()
                    .filter(|x| x.tema == format!("tema {n}"))
                    .count();
                let espera = hoja
                    .pendientes
                    .iter()
                    .filter(|p| p.charla == format!("charla {n}"))
                    .count();
                assert_eq!(apuntado + espera, 1, "la {n}");
            }
        }
        igual(&a).await;
        a.borrar_todos().await.expect("limpio");
        std::fs::remove_dir_all(raiz).expect("limpio");
    }

    /// Con los dos archivos del cuaderno perdidos se recupera de Engram, y lo que guardó una versión de antes, también.
    #[tokio::test]
    #[ignore = "necesita el programa"]
    async fn sin_cuaderno_se_recoge_lo_que_tenga_engram() {
        let (a, raiz, programa) = de_verdad("recoge").await;
        a.guardar_de("equipo", "Es del Betis", uno("soy del betis", false))
            .await
            .expect("guarda");
        igual(&a).await;
        {
            // Como los guardaba la 0.66: por su tema.
            let mut suyo = a.en_marcha.lock().await;
            let con = a.abierto(&mut suyo).await.expect("abre");
            let _: Value = con.pide(reqwest::Method::POST, "/observations", Some(&json!({
                "session_id": DE_QUIEN, "project": DE_QUIEN, "scope": "personal", "type": "apunte",
                "title": "lectura", "content": "Lee en un Kobo", "topic_key": "lectura", "capture_prompt": false,
            }))).await.expect("pone");
        }
        a.soltar().await;
        std::fs::remove_dir_all(raiz.join("cuaderno-de-undine")).expect("se pierde");
        let otra = Apuntes::con_programa(&programa, raiz.join("apuntes"));
        let hay = otra.todos().await.expect("recoge");
        assert_eq!(hay.len(), 2, "{hay:?}");
        assert!(
            hay.iter()
                .any(|x| x.tema == "equipo" && x.de.donde.len() == 1)
        );
        igual(&otra).await;
        otra.borrar_todos().await.expect("limpio");
        std::fs::remove_dir_all(raiz).expect("limpio");
    }

    /// Con el Engram de otro abierto a la vez, y el mismo programa: ni un archivo suyo cambia, y sigue en marcha.
    #[tokio::test]
    #[ignore = "necesita el programa"]
    async fn el_engram_de_la_persona_ni_se_toca() {
        let (a, raiz, programa) = de_verdad("aparte").await;
        let suyo = Apuntes::con_programa(&programa, raiz.join("persona/apuntes"));
        suyo.guardar("trabajo", "Lo de la persona")
            .await
            .expect("guarda");
        igual(&suyo).await;
        let foto = || {
            let dir = raiz.join("persona/apuntes");
            let hay = std::fs::read_dir(dir).expect("carpeta").flatten();
            let mut hay: Vec<_> = hay
                .filter(|e| e.path().is_file())
                .map(|e| {
                    (
                        e.file_name(),
                        crate::hash::sha256_bytes(&std::fs::read(e.path()).expect("lee")),
                    )
                })
                .collect();
            hay.sort();
            hay
        };
        let (antes, su_pid) = (
            foto(),
            suyo.en_marcha
                .lock()
                .await
                .as_ref()
                .and_then(|e| e.proceso.id()),
        );
        for n in 0..10 {
            a.guardar(&format!("tema {n}"), "algo")
                .await
                .expect("guarda");
        }
        igual(&a).await;
        a.borrar_todos().await.expect("borra");
        assert_eq!(foto(), antes);
        let ahora = suyo
            .en_marcha
            .lock()
            .await
            .as_ref()
            .and_then(|e| e.proceso.id());
        assert_eq!(ahora, su_pid);
        igual(&suyo).await;
        suyo.borrar_todos().await.expect("limpio");
        std::fs::remove_dir_all(raiz).expect("limpio");
    }
}
