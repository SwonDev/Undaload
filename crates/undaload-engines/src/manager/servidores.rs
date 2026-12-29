//! Los servidores de casa: entrar en uno, saber qué tiene, verlo y contarle lo que se ha visto.
//!
//! Uno apagado no molesta: se sabe porque no contesta, lo suyo deja de estar a la vista y no se dice nada. Lo que se
//! haga mientras tanto se le cuenta cuando vuelva.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use super::EngineManager;
use crate::Result;
use crate::claves::Clave;
use crate::emision::Fuente;
use crate::servidores::{
    self, Aviso, Cliente, EnServidor, Fallo, Hallado, Marca, Pendiente, Repaso, Servidor,
};
use crate::store::Elemento;

/// Con cuáles se está hablando.
#[derive(Default)]
pub(super) struct Abiertos {
    suyos: Mutex<HashMap<String, Abierto>>,
    /// De cada vez se repasa uno, y una sola vez.
    turno: tokio::sync::Mutex<()>,
}

#[derive(Default)]
struct Abierto {
    testigo: Option<Clave>,
    cliente: Option<Arc<Cliente>>,
    /// Ha contestado la última vez que se le habló.
    contesta: bool,
}

impl Abiertos {
    fn coger(&self) -> MutexGuard<'_, HashMap<String, Abierto>> {
        self.suyos.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl EngineManager {
    /// Los servidores de casa que contesten en ese tiempo. Pregunta a toda la red: solo mientras la persona está
    /// añadiendo uno.
    pub async fn buscar_servidores(&self, plazo: Duration) -> Vec<Hallado> {
        servidores::buscar(plazo, self.salida_de_la_app().as_deref()).await
    }

    /// Entra en uno y lo recuerda. La contraseña se suelta aquí: lo que hay que guardar, y no en el disco, es el
    /// testigo que se devuelve. `fiado` es la huella del certificado que la persona ha dicho que es el suyo.
    ///
    /// # Errors
    /// Si no son su usuario y su contraseña, no contesta o su certificado no vale: entonces es un [`Fallo::Certificado`].
    pub async fn entrar_en_servidor(
        &self,
        direccion: &str,
        usuario: &str,
        contrasena: &str,
        fiado: Option<&str>,
    ) -> Result<(Servidor, Clave)> {
        let (servidor, testigo) = Cliente::entrar(
            direccion,
            usuario,
            contrasena,
            fiado,
            self.salida_de_la_app().as_deref(),
        )
        .await?;
        let store = &self.inner.store;
        let otro = store
            .servidores()?
            .into_iter()
            .find(|s| s.id == servidor.id && s.usuario != servidor.usuario);
        // Lo que había visto otro usuario no es de este.
        if let Some(otro) = otro {
            store.olvidar_servidor(&otro.id)?;
        }
        store.guardar_servidor(&servidor)?;
        self.dar_testigo(&servidor.id, testigo.clone());
        Ok((servidor, testigo))
    }

    /// Desde ahora vale el certificado de esa huella y ningún otro. Sin ninguna, decide macOS.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub fn fiarse_del_servidor(&self, servidor: &str, huella: Option<String>) -> Result<()> {
        let store = &self.inner.store;
        let suyo = store.servidores()?.into_iter().find(|s| s.id == servidor);
        let Some(suyo) = suyo else { return Ok(()) };
        store.guardar_servidor(&Servidor { huella, ..suyo })?;
        if let Some(a) = self.inner.servidores.coger().get_mut(servidor) {
            // El que hay lleva lo de antes.
            a.cliente = None;
        }
        Ok(())
    }

    /// El testigo de un servidor, sacado del Llavero.
    pub fn dar_testigo(&self, servidor: &str, testigo: Clave) {
        let nuevo = Abierto {
            testigo: Some(testigo),
            ..Abierto::default()
        };
        self.inner
            .servidores
            .coger()
            .insert(servidor.to_owned(), nuevo);
    }

    /// Deja de usar uno: le devuelve el testigo, si contesta, y olvida lo suyo.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub async fn quitar_servidor(&self, servidor: &str) -> Result<()> {
        let cliente = self.cliente_de(servidor).await;
        self.inner.servidores.coger().remove(servidor);
        self.inner.store.olvidar_servidor(servidor)?;
        if let Ok(cliente) = cliente {
            // Si no lo recoge, caduca solo o lo quita la persona en su página.
            let _ = cliente.salir().await;
        }
        Ok(())
    }

    /// ¿Contestó la última vez?
    #[must_use]
    pub fn contesta_el_servidor(&self, servidor: &str) -> bool {
        let suyos = self.inner.servidores.coger();
        suyos.get(servidor).is_some_and(|a| a.contesta)
    }

    async fn cliente_de(&self, servidor: &str) -> std::result::Result<Arc<Cliente>, Fallo> {
        let testigo = {
            let suyos = self.inner.servidores.coger();
            let a = suyos.get(servidor).ok_or(Fallo::SinPermiso)?;
            if let Some(cliente) = &a.cliente {
                return Ok(cliente.clone());
            }
            a.testigo.clone().ok_or(Fallo::SinPermiso)?
        };
        let datos = self
            .inner
            .store
            .servidores()
            .map_err(|e| Fallo::Otro(crate::fallos::frase(e.as_ref())))?
            .into_iter()
            .find(|s| s.id == servidor)
            .ok_or(Fallo::SinPermiso)?;
        let cliente = Arc::new(
            Cliente::conectar(&datos, testigo.clone(), self.salida_de_la_app().as_deref()).await?,
        );
        if let Some(a) = self.inner.servidores.coger().get_mut(servidor)
            && a.testigo.as_ref() == Some(&testigo)
        {
            a.cliente = Some(cliente.clone());
        }
        Ok(cliente)
    }

    /// Cómo ha ido lo último: de ahí sale si lo suyo está a la vista.
    pub(crate) fn anotar_servidor<T>(&self, servidor: &str, fin: &std::result::Result<T, Fallo>) {
        if let Some(a) = self.inner.servidores.coger().get_mut(servidor) {
            // Un tropiezo con una cosa suelta no dice nada de lo demás: sigue como estaba.
            if fin.as_ref().is_err_and(Fallo::es_de_todo) {
                a.contesta = false;
                // La próxima vez se busca otra vez dónde está: puede haber cambiado de dirección, o el Mac de red.
                a.cliente = None;
            }
        }
    }

    /// Pregunta a un servidor qué tiene, le cuenta lo que faltaba y dice qué ha cambiado.
    ///
    /// # Errors
    /// Si no contesta o pide volver a entrar. Entonces lo suyo deja de estar a la vista.
    pub async fn repasar_servidor(&self, servidor: &str) -> std::result::Result<Repaso, Fallo> {
        let _turno = self.inner.servidores.turno.lock().await;
        let antes = self.contesta_el_servidor(servidor);
        let fin = self.repasar_uno(servidor).await;
        self.anotar_servidor(servidor, &fin);
        // Está a la vista cuando se sabe qué tiene, y no antes.
        if fin.is_ok()
            && let Some(a) = self.inner.servidores.coger().get_mut(servidor)
        {
            a.contesta = true;
        }
        fin.map(|r| Repaso {
            cambia: r.cambia || !antes,
            ..r
        })
    }

    async fn repasar_uno(&self, servidor: &str) -> std::result::Result<Repaso, Fallo> {
        let de_la_base = |e: Box<dyn std::error::Error + Send + Sync>| {
            Fallo::Otro(crate::fallos::frase(e.as_ref()))
        };
        let store = &self.inner.store;
        let cliente = self.cliente_de(servidor).await?;
        let mut hay = cliente.catalogo(servidor).await?;
        let mut mias = HashSet::new();
        for p in store.por_contar(servidor).map_err(de_la_base)? {
            let suya = hay.piezas.iter().find(|x| x.item == p.item);
            // En otro aparato se ha visto después: manda eso. Y lo que ya no está no se puede contar.
            if suya.is_some_and(|x| x.marca.cuando <= p.cuando) {
                match cliente.contar(&p).await {
                    Ok(()) => {}
                    Err(e) if e.es_de_todo() => return Err(e),
                    // No lo quiere: insistir cada vez no lo va a arreglar.
                    Err(e) => undaload_sistema::diario::anotar("servidores", e),
                }
                for x in hay.piezas.iter_mut().filter(|x| x.item == p.item) {
                    x.marca = con_el_aviso(x.marca, x.duracion, &p);
                }
                mias.insert(p.item.clone());
            }
            store.contado(servidor, &p).map_err(de_la_base)?;
        }
        let antes: HashMap<PathBuf, Marca> = store
            .piezas_de(servidor)
            .map_err(de_la_base)?
            .into_iter()
            .map(|p| (p.ruta, p.marca))
            .collect();
        let vistas = hay
            .piezas
            .iter()
            .filter(|p| !mias.contains(&p.item))
            .filter_map(|p| {
                let habia = antes.get(&p.ruta).copied();
                let nueva = !habia.unwrap_or_default().dice_lo_mismo(p.marca);
                nueva.then(|| (p.clone(), habia))
            })
            .collect();
        let cambia = store
            .poner_piezas(servidor, &hay.piezas, hay.entero)
            .map_err(de_la_base)?;
        Ok(Repaso {
            cambia,
            cuantas: hay.piezas.len(),
            vistas,
        })
    }

    /// Lo de los servidores que contestan, como si estuviera en el Mac.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn elementos_de_los_servidores(&self) -> Result<Vec<Elemento>> {
        let mut todos = Vec::new();
        for s in self.inner.store.servidores()? {
            if self.contesta_el_servidor(&s.id) {
                todos.extend(self.inner.store.elementos_de_servidor(&s.id)?);
            }
        }
        Ok(todos)
    }

    /// Los vídeos y los subtítulos que hay junto a uno de un servidor.
    ///
    /// # Errors
    /// Si no se puede leer la base.
    pub fn al_lado_en_el_servidor(&self, ruta: &Path) -> Result<Vec<(PathBuf, u64)>> {
        let piezas = self.inner.store.piezas_junto_a(ruta)?;
        Ok(servidores::al_lado(&piezas))
    }

    /// Deja apuntado, sin hablar con él, lo que habrá que contarle a un servidor: para cuando la app se cierra. Lo que
    /// solo vale mientras se ve no se guarda.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub fn dejar_para_el_servidor(&self, ruta: &Path, aviso: Aviso) -> Result<Option<Pendiente>> {
        let store = &self.inner.store;
        let (Some(servidor), Some(p)) = (servidores::de_que_servidor(ruta), store.pieza(ruta)?)
        else {
            return Ok(None);
        };
        let pendiente = Pendiente {
            item: p.item.clone(),
            fuente: p.fuente.clone(),
            aviso,
            cuando: crate::store::ahora_unix(),
        };
        store.dejar_por_contar(servidor, &pendiente)?;
        if pendiente.se_puede_guardar() {
            store.marcar_pieza(
                &p.item,
                servidor,
                con_el_aviso(p.marca, p.duracion, &pendiente),
            )?;
        }
        Ok(Some(pendiente))
    }

    /// Le cuenta a un servidor qué se está haciendo con algo suyo. Si ahora no contesta y es de lo que se guarda, se
    /// le contará después. Dice si se ha dejado de poder hablar con él.
    ///
    /// # Errors
    /// Si no se puede escribir en la base.
    pub async fn contar_al_servidor(&self, ruta: &Path, aviso: Aviso) -> Result<bool> {
        // Antes de intentarlo: si la app se cierra a la mitad, no se pierde.
        let pendiente = self.dejar_para_el_servidor(ruta, aviso)?;
        let (Some(servidor), Some(pendiente)) = (servidores::de_que_servidor(ruta), pendiente)
        else {
            return Ok(false);
        };
        // Al que no contesta no se le llama a cada segundo: para eso está el repaso.
        if !self.contesta_el_servidor(servidor) {
            return Ok(false);
        }
        let fin = match self.cliente_de(servidor).await {
            Ok(cliente) => cliente.contar(&pendiente).await,
            Err(e) => Err(e),
        };
        self.anotar_servidor(servidor, &fin);
        match fin {
            Ok(()) if pendiente.se_puede_guardar() => {
                self.inner.store.contado(servidor, &pendiente)?;
            }
            Ok(()) => self.inner.store.sitio_contado(servidor, &pendiente)?,
            Err(e) => undaload_sistema::diario::anotar("servidores", e),
        }
        Ok(!self.contesta_el_servidor(servidor))
    }

    /// La carátula de algo de un servidor.
    ///
    /// # Errors
    /// Si no la tiene o no contesta.
    pub async fn imagen_de_servidor(&self, ruta: &Path) -> Result<Vec<u8>> {
        let (cliente, obra) = self.obra_de_servidor(ruta).await?;
        Ok(cliente.imagen(&obra).await?)
    }

    /// Lo que un servidor sabe de la película o la serie de la que es algo suyo.
    ///
    /// # Errors
    /// Si no la tiene o no contesta.
    pub async fn ficha_de_servidor(&self, ruta: &Path) -> Result<crate::biblioteca::nfo::Nfo> {
        let (cliente, obra) = self.obra_de_servidor(ruta).await?;
        Ok(cliente.ficha(&obra).await?)
    }

    async fn obra_de_servidor(&self, ruta: &Path) -> Result<(Arc<Cliente>, String)> {
        let p = self.inner.store.pieza(ruta)?;
        let obra = p.and_then(|p| p.obra).ok_or("no se sabe de qué es")?;
        let servidor = servidores::de_que_servidor(ruta).ok_or("no es de un servidor")?;
        Ok((self.cliente_de(servidor).await?, obra))
    }

    pub(super) async fn fuente_de_servidor(&self, ruta: &Path) -> Result<Fuente> {
        let store = &self.inner.store;
        let servidor = servidores::de_que_servidor(ruta).ok_or("no es de un servidor")?;
        let nombre = ruta
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        const NO_ESTA: &str = "Eso ya no está en el servidor";
        if let Some(p) = store.pieza(ruta)? {
            let camino = servidores::camino_del_video(&p).ok_or(NO_ESTA)?;
            let suyo = EnServidor {
                cliente: self.cliente_de(servidor).await?,
                camino,
            };
            // Se abre ahora: si no contesta, es mejor decirlo antes de arrancar el reproductor.
            let fin = suyo.abrir().await.map(drop);
            self.anotar_servidor(servidor, &fin);
            fin?;
            return Ok(Fuente::servidor(suyo, nombre));
        }
        let junto = store.piezas_junto_a(ruta)?;
        let camino = junto.iter().find_map(|p| {
            let s = p.subtitulos.iter().find(|s| s.ruta == ruta)?;
            servidores::camino_de_subtitulos(p, s)
        });
        let camino = camino.ok_or(NO_ESTA)?;
        let datos = self.cliente_de(servidor).await?.subtitulos(&camino).await?;
        Ok(Fuente::memoria(datos.into(), nombre))
    }
}

/// Cómo queda algo después de contárselo: por el principio o por el final, los servidores deciden por su cuenta si
/// está visto, y así no parece que lo haya cambiado otro aparato.
fn con_el_aviso(antes: Marca, duracion: Option<f64>, p: &Pendiente) -> Marca {
    let segundo = match p.aviso {
        Aviso::Visto(visto) => {
            return Marca {
                visto,
                segundo: 0.0,
                cuando: if visto { p.cuando } else { antes.cuando },
            };
        }
        Aviso::Empieza(s) | Aviso::Va(s, _) | Aviso::Acaba(s) => s,
    };
    let parte = duracion.filter(|d| *d > 0.0).map_or(0.5, |d| segundo / d);
    Marca {
        visto: antes.visto || parte > 0.9,
        segundo: if (0.05..=0.9).contains(&parte) {
            segundo
        } else {
            0.0
        },
        cuando: p.cuando,
    }
}
