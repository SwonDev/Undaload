//! Ordenar y agrupar lo que han dado las fuentes. Con pocos resultados se hace al momento; con miles tarda más
//! que un fotograma y se hace aparte, con la ventana libre.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use undaload_sources::category::{Category, Recurso};

use crate::agrupar::{self, Obra, Recomendada};
use crate::aqui::Criterio;
use crate::consultor::{self, Combinado, Condiciones, Filtros, Pedido, combinar, mejores_primero};
use crate::criba::{self, Facetas};
use crate::entera::{self, ObraEntera};
use crate::runtime::Evento;
use crate::state::{Busqueda, Orden, Resultado, State};

/// Cuánto pesa el significado frente a título, idioma y gente compartiendo.
const PESO_AFINIDAD: f64 = 0.35;

/// Con más, se ordenan aparte. En un M5 Pro, 2.000 son 3 ms y 10.000, 23: un fotograma son 8.
pub(crate) const MUCHOS: usize = 2_000;

/// Una búsqueda y la lista que sale de ella.
#[derive(Debug, Default)]
pub struct Lista {
    pub(crate) busqueda: Option<Busqueda>,
    pub(crate) orden: Orden,
    /// Hay una ficha abierta: la lista ya no se mueve.
    pub(crate) con_ficha: bool,
    /// Qué clase de material se quiere ver.
    pub(crate) recurso: Option<Recurso>,
    /// Qué se puede filtrar.
    pub(crate) facetas: Facetas,
    /// Hay de los que constan en español y de los que no.
    pub(crate) mezcla_idiomas: bool,
    pub(crate) resultados: Vec<Resultado>,
    pub(crate) grupos: Vec<Obra>,
    /// Con qué se comparan sus programas, y la única que se recomienda.
    pub(crate) aqui: Arc<Criterio>,
    pub(crate) recomendada: Option<Recomendada>,
    pub(crate) condiciones: Condiciones,
    /// La memoria del Mac, para saber qué modelos caben.
    pub(crate) equipo: Option<undaload_sources::explorar::cabe::Equipo>,
    /// Lo mismo, por obra.
    pub(crate) entera: Option<ObraEntera>,
    /// Los programas de los que ya se sabe que no publican nada para Mac: en «Mejores» van al final.
    pub(crate) sin_mac: HashSet<String>,
}

/// Pone detrás esos programas, sin mover nada más. Lo que da una plataforma sigue detrás de todo.
pub(crate) fn detras(lista: &mut [Resultado], sin_mac: &HashSet<String>) {
    if !sin_mac.is_empty() {
        lista.sort_by_cached_key(|r| (r.hit.source.es_plataforma(), sin_mac.contains(&r.clave())));
    }
}

/// La ordena sin parar la ventana y la devuelve por el buzón.
pub(crate) fn aparte(s: &State, mut lista: Lista) {
    let (buzon, criterio) = (s.entorno.buzon(), s.criterio);
    s.entorno.lanzar(async move {
        let ordenada = tokio::task::spawn_blocking(move || {
            lista.ordenar();
            lista
        });
        // Si algo fallara al ordenarla, se vuelve a pedir en vez de quedarse esperando.
        let lista = ordenada.await.unwrap_or_default();
        buzon.enviar(Evento::Ordenada(criterio, Box::new(lista)));
    });
}

impl Lista {
    /// Aparta lo que no toca, une lo repetido, ordena y agrupa.
    pub(crate) fn ordenar(&mut self) {
        let Some(busqueda) = &self.busqueda else {
            self.resultados.clear();
            self.facetas = Facetas::default();
            self.reagrupar();
            return;
        };
        let mut filtros = busqueda.filtros.clone();
        filtros.relajados |= busqueda.sin_filtrar;
        let pedido = Pedido::de(busqueda, &filtros);
        let Combinado {
            lista: mut ideal,
            mut condiciones,
            mut dudosos,
            adultos,
            mut apartados,
            mut libro,
        } = combinar(
            &busqueda.fuera_de_la_vista.sin_ello(&busqueda.brutos),
            &busqueda.fuera_de_la_vista.sin_ello(&busqueda.de_otra),
            &pedido,
            self.orden,
        );
        let en_espanol = |r: &Resultado| r.hit.idioma.incluye_espanol();
        self.mezcla_idiomas =
            busqueda.brutos.iter().any(en_espanol) && !busqueda.brutos.iter().all(en_espanol);
        let alguno_cumple = ideal.iter().any(|r| busqueda.filtros.cumple(r));
        if busqueda.sin_filtrar && condiciones == Condiciones::Relajadas {
            condiciones = if alguno_cumple {
                Condiciones::Cumplen { ocultos: 0 }
            } else {
                Condiciones::NadieCumple
            };
        }
        if self.orden == Orden::Mejores && !busqueda.afinidad.is_empty() {
            let suma: f32 = busqueda.afinidad.values().sum();
            let media = suma / busqueda.afinidad.len() as f32;
            for r in &mut ideal {
                if let Some(parecido) = busqueda.afinidad.get(&r.clave()) {
                    r.score += f64::from(parecido - media) * PESO_AFINIDAD;
                }
            }
            let claves = consultor::claves(&busqueda.texto, &busqueda.nombres, busqueda.categoria);
            mejores_primero(&mut ideal, &pedido, &claves);
        }
        if self.orden == Orden::Mejores {
            detras(&mut ideal, &self.sin_mac);
        }
        let mut de_adultos = adultos.len();
        if busqueda.sin_adultos {
            let suyo = busqueda.campos.as_deref();
            let nombrado: Vec<&str> = [busqueda.texto.as_str(), busqueda.dicho.as_str()]
                .into_iter()
                .chain(busqueda.nombres.iter().map(String::as_str))
                .chain(suyo.and_then(|p| p.autor.as_deref()))
                .collect();
            let fuera = crate::adultos::quitar_lo_no_pedido(&mut ideal, &nombrado);
            for r in &fuera {
                let cuenta = libro.de(r.hit.source);
                cuenta.ensenadas = cuenta.ensenadas.saturating_sub(1);
                cuenta.adultos += 1;
            }
            de_adultos += fuera.len();
            for otras in [&mut dudosos, &mut apartados] {
                crate::adultos::quitar_lo_no_pedido(otras, &nombrado);
            }
        }
        let mut para_la_obra = ideal.clone();
        if busqueda.con_adultos {
            consultor::mezclar_adultos(&mut ideal, adultos, &pedido, self.orden, &mut libro);
        }
        para_la_obra.extend(dudosos.iter().cloned());
        para_la_obra.extend(apartados);
        let cuantos = dudosos.len();
        let mut dudosas = HashSet::new();
        // Si no queda otra cosa, se dice y se enseñan: una lista vacía no ayuda a nadie.
        let solo_dudosos = ideal.is_empty()
            && cuantos > 0
            && busqueda.pendientes() == 0
            && !busqueda.ed2k_pendiente();
        if busqueda.con_dudosos || solo_dudosos {
            // Lo que se pide vale también para ellas, si alguna lo cumple.
            let cumple = |r: &Resultado| busqueda.filtros.cumple(r);
            if !filtros.relajados && dudosos.iter().any(cumple) {
                let habia = dudosos.len();
                dudosos.retain(cumple);
                let ocultos = habia - dudosos.len();
                if solo_dudosos && ocultos > 0 {
                    condiciones = Condiciones::Cumplen { ocultos };
                }
            }
            let claves = consultor::claves(&busqueda.texto, &busqueda.nombres, busqueda.categoria);
            consultor::ordenar(&mut dudosos, &pedido, &claves, self.orden);
            dudosas.extend(dudosos.iter().map(Resultado::clave));
            ideal.append(&mut dudosos);
        }
        if let Some(b) = &mut self.busqueda {
            b.repartidas = libro;
            b.dudosos = cuantos;
            b.de_adultos = de_adultos;
            b.dudosas = dudosas;
            b.solo_dudosos = solo_dudosos;
        }
        let todas: Vec<String> = ideal.iter().map(Resultado::clave).collect();
        self.facetas = self.filtrar_a_la_vista(&mut ideal);
        self.resultados = ideal;
        self.comparar();
        self.condiciones = condiciones;
        self.quietar(todas);
        self.montar_la_obra(para_la_obra);
    }

    /// Mira qué programas hay en la lista, para compararlos entre ellos.
    pub(crate) fn comparar(&mut self) {
        let Some(b) = &self.busqueda else {
            self.aqui = Arc::default();
            return;
        };
        let pedido = Pedido::de(b, &b.filtros);
        let claves = consultor::claves(&b.texto, &b.nombres, b.categoria);
        self.aqui = Arc::new(Criterio::de(&pedido, &claves, &self.resultados));
    }

    /// Ordena por obra lo mismo que la lista y, además, lo que dice ser de otra categoría o de otro idioma.
    fn montar_la_obra(&mut self, mut filas: Vec<Resultado>) {
        let Some(b) = &mut self.busqueda else { return };
        if b.criba.puesta() {
            let ahora = consultor::ahora();
            filas.retain(|r| b.criba.pasa(r, ahora));
        }
        let mut obra = entera::montar(b, filas, self.equipo);
        // Se fija cuando han contestado todas o se ha esperado bastante, y no antes de saber qué temporadas hay:
        // con lo primero que llega aún no se sabe qué va delante.
        if let Some(obra) = &mut obra
            && (b.pendientes() == 0 || b.esperada || b.sujeta)
            && !b.fichando
            // Con solo una parte no se sabe qué va delante de qué.
            && (!b.criba.puesta() || !b.puestos.is_empty())
        {
            entera::fijar(obra, &mut b.puestos);
        }
        if let Some(obra) = &mut obra {
            entera::dar_forma(obra, b);
        }
        self.entera = obra;
    }

    /// Aparta de la lista lo que no es de la clase elegida en «Recursos» y lo que no pasa la criba, apuntándolo en el
    /// libro de la búsqueda. Devuelve qué hay de cada cosa.
    fn filtrar_a_la_vista(&mut self, lista: &mut Vec<Resultado>) -> Facetas {
        let Some(busqueda) = &mut self.busqueda else {
            return Facetas::default();
        };
        let de_material = busqueda.categoria == Some(Category::Recursos);
        let recurso = self.recurso.filter(|_| de_material);
        let (dudosas, repartidas) = (&busqueda.dudosas, &mut busqueda.repartidas);
        let mut apuntar = |r: &Resultado| {
            // Las dudosas ya constan como «no es eso».
            if !dudosas.contains(&r.clave()) {
                let cuenta = repartidas.de(r.hit.source);
                cuenta.ensenadas = cuenta.ensenadas.saturating_sub(1);
                cuenta.filtradas += 1;
            }
        };
        if let Some(clase) = recurso {
            lista.retain(|r| {
                let suyo = Recurso::de(r.hit.category_code.as_deref()) == Some(clase);
                if !suyo {
                    apuntar(r);
                }
                suyo
            });
        }
        criba::cribar(lista, &busqueda.criba, consultor::ahora(), apuntar)
    }

    /// Lo que ya se está mirando no salta: una vez fija, lo nuevo se añade debajo y se cuenta cuánto
    /// de ello merecería estar arriba. `todas` son también las que esconde un filtro, que tienen su sitio.
    fn quietar(&mut self, todas: Vec<String>) {
        const ARRIBA: usize = 10;
        // Cómo quedaría arriba sin nada fijo: con eso se cuentan las novedades.
        let de_cada: Vec<(String, String)> = match &self.busqueda {
            Some(b) if !b.fijas.is_empty() => self
                .agrupados(&HashMap::new())
                .iter()
                .take(ARRIBA)
                .map(|g| (g.clave.clone(), self.resultados[g.recomendada].clave()))
                .collect(),
            _ => Vec::new(),
        };
        let Some(busqueda) = &mut self.busqueda else {
            self.reagrupar();
            return;
        };
        let claves: Vec<String> = self.resultados.iter().map(Resultado::clave).collect();
        if busqueda.fijas.is_empty() {
            busqueda.mejores_nuevos = 0;
            busqueda.elegidas.clone_from(&busqueda.marcadas);
            busqueda.apartados.clear();
            // Se fija al asentarse, o antes si la persona ya ha abierto una ficha; con el puntero encima, ya lo está.
            if busqueda.asentada && !busqueda.afinando || self.con_ficha {
                busqueda.sin_filtrar = self.condiciones == Condiciones::NadieCumple;
                busqueda.fijas = todas;
                busqueda.por_fijar.clear();
            } else {
                busqueda.por_fijar = todas;
            }
            self.reagrupar();
            return;
        }
        // Se mueven los sitios y no las filas, que son miles y pesan.
        let mut donde: HashMap<&str, usize> = claves
            .iter()
            .enumerate()
            .map(|(i, clave)| (clave.as_str(), i))
            .collect();
        let mut sitios: Vec<usize> = busqueda
            .fijas
            .iter()
            .filter_map(|clave| donde.remove(clave.as_str()))
            .collect();
        for (i, clave) in claves.iter().enumerate() {
            if donde.remove(clave.as_str()).is_some() {
                busqueda.fijas.push(clave.clone());
                sitios.push(i);
            }
        }
        let mut filas: Vec<Option<Resultado>> = self.resultados.drain(..).map(Some).collect();
        self.resultados = sitios.into_iter().filter_map(|i| filas[i].take()).collect();
        // Una copia que llega tarde tampoco queda detrás de lo publicado ni de lo que se parece poco.
        let hay_dudosas = self
            .busqueda
            .as_ref()
            .is_some_and(|b| !b.dudosas.is_empty());
        if hay_dudosas || self.resultados.iter().any(|r| r.hit.source.es_plataforma()) {
            let dudosas = self.busqueda.as_ref().map(|b| &b.dudosas);
            self.resultados.sort_by_cached_key(|r| {
                if dudosas.is_some_and(|d| d.contains(&r.clave())) {
                    2
                } else {
                    u8::from(r.hit.source.es_plataforma())
                }
            });
        }
        self.reagrupar();
        let recomendadas: HashMap<&str, String> = self
            .grupos
            .iter()
            .take(ARRIBA)
            .map(|g| (g.clave.as_str(), self.resultados[g.recomendada].clave()))
            .collect();
        let nuevos = de_cada
            .iter()
            .filter(|(grupo, copia)| recomendadas.get(grupo.as_str()) != Some(copia))
            .count();
        if let Some(busqueda) = &mut self.busqueda {
            busqueda.mejores_nuevos = nuevos;
        }
    }

    /// Las obras de la lista tal como está, con las recomendadas que se le pasen.
    fn agrupados(&self, elegidas: &HashMap<String, String>) -> Vec<Obra> {
        let ninguna = HashSet::new();
        let Some(b) = &self.busqueda else {
            return agrupar::agrupar(
                &self.resultados,
                &Filtros::default(),
                &[],
                self.orden,
                elegidas,
                &self.aqui,
                &ninguna,
            );
        };
        let claves = consultor::claves(&b.texto, &b.nombres, b.categoria);
        let mut grupos = agrupar::agrupar(
            &self.resultados,
            &b.filtros,
            &claves,
            self.orden,
            elegidas,
            &self.aqui,
            &b.dudosas,
        );
        // Viendo solo unas fuentes, lo que también dan otras no abre el apartado de esas otras.
        grupos.retain(|g| g.fuente.is_none_or(|f| b.criba.deja_ver(f)));
        grupos
    }

    /// Vuelve a derivar las obras de la lista.
    pub(crate) fn reagrupar(&mut self) {
        let sin_elegidas = HashMap::new();
        let elegidas = self
            .busqueda
            .as_ref()
            .map_or(&sin_elegidas, |b| &b.elegidas);
        let mut grupos = self.agrupados(elegidas);
        let por_fuentes = self.orden.derecho() == Orden::Fuente;
        if let Some(b) = self.busqueda.as_ref().filter(|_| por_fuentes) {
            agrupar::en_su_puesto(&mut grupos, &b.apartados);
        }
        self.grupos = grupos;
        self.recomendada = self.busqueda.as_ref().and_then(|b| {
            let claves = consultor::claves(&b.texto, &b.nombres, b.categoria);
            let r = agrupar::la_recomendada(
                &self.resultados,
                &self.grupos,
                &claves,
                self.orden,
                &self.aqui,
            )?;
            // Lo que se parece poco solo se enseña: no se aconseja.
            let primera = &self.resultados[self.grupos.first()?.recomendada];
            (!b.dudosas.contains(&primera.clave())).then_some(r)
        });
        // Con la lista ya fija, la recomendada de cada obra se queda como está.
        let nuevas: Vec<(String, String)> = match &self.busqueda {
            // Lo mejor de una parte no es lo mejor de la obra.
            Some(b) if !b.fijas.is_empty() && !b.criba.puesta() => self
                .grupos
                .iter()
                .map(|g| (agrupar::clave_fija(g), g.recomendada))
                .filter(|(clave, _)| !b.elegidas.contains_key(&**clave))
                .map(|(clave, i)| (clave.into_owned(), self.resultados[i].clave()))
                .collect(),
            _ => return,
        };
        if let Some(b) = &mut self.busqueda {
            b.elegidas.extend(nuevas);
            if por_fuentes {
                b.apartados = self
                    .grupos
                    .iter()
                    .filter(|g| g.fuente.is_some())
                    .map(agrupar::clave_de_obra)
                    .collect();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use rune::Tx;
    use undaload_sources::{Category, SourceKind};

    use super::*;
    use crate::runtime;

    fn pelicula(i: usize) -> Resultado {
        crate::escenas::resultado(
            &format!(
                "Cine mudo {:04} (1927) {}",
                i / 3,
                ["720p", "1080p", "2160p"][i % 3]
            ),
            SourceKind::OTRA_DE_MUESTRA,
            Category::Movies,
            i as u64 % 500,
            1_000_000 + (i * 7_919 % 10_007) as u64,
        )
    }

    fn buscando(cuantas: usize) -> State {
        State {
            busqueda: Some(Busqueda {
                id: 1,
                texto: "cine mudo".into(),
                brutos: (0..cuantas).map(pelicula).collect(),
                asentada: true,
                ..Busqueda::default()
            }),
            ..State::default()
        }
    }

    fn hasta_que_acabe(s: &mut State) {
        let tope = Instant::now() + Duration::from_secs(60);
        while s.ordenando || s.reordenar_pendiente {
            assert!(Instant::now() < tope, "no llega");
            runtime::poll(s, 0.0, &mut Tx::default());
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn claves(lista: &[Resultado]) -> Vec<String> {
        lista.iter().map(Resultado::clave).collect()
    }

    /// Con miles la ventana no espera, y sale lo mismo que ordenándolos al momento.
    #[test]
    fn con_miles_se_ordenan_aparte_y_sale_lo_mismo() {
        let mut s = buscando(MUCHOS + 500);
        let mut al_momento = Lista {
            busqueda: s.busqueda.clone(),
            ..Lista::default()
        };
        al_momento.ordenar();
        s.reordenar();
        assert!(
            s.ordenando && s.resultados.is_empty(),
            "no se ha parado a ordenarlos"
        );
        hasta_que_acabe(&mut s);
        assert_eq!(claves(&s.resultados), claves(&al_momento.resultados));
        assert_eq!(s.grupos, al_momento.grupos);
        let fijas =
            |b: &Option<Busqueda>| b.as_ref().map(|b| (b.fijas.clone(), b.elegidas.clone()));
        assert_eq!(fijas(&s.busqueda), fijas(&al_momento.busqueda));
        let obras = s
            .lineas
            .iter()
            .filter(|l| matches!(l, crate::agrupar::Linea::Obra(_)));
        assert_eq!(obras.count(), s.grupos.len());
    }

    #[test]
    fn lo_que_llega_o_se_cambia_mientras_se_ordenan_no_se_pierde() {
        let mut s = buscando(MUCHOS + 500);
        s.reordenar();
        let b = s.busqueda.as_mut().expect("busca");
        b.brutos.extend((MUCHOS + 500..MUCHOS + 600).map(pelicula));
        s.marcar_reordenar();
        s.asegurar_resultados();
        s.orden = Orden::Tamano;
        s.soltar_orden();
        hasta_que_acabe(&mut s);
        assert_eq!(s.resultados.len(), MUCHOS + 600);
        let primeras: Vec<u64> = s
            .grupos
            .iter()
            .take(5)
            .filter_map(|g| s.resultados[g.recomendada].hit.size)
            .collect();
        assert!(
            primeras.is_sorted_by(|a, b| a >= b),
            "vale el último orden: {primeras:?}"
        );
        // Y si se busca otra cosa, lo que se estaba ordenando no la pisa.
        s.reordenar();
        s.busqueda = buscando(3).busqueda.map(|b| Busqueda { id: 2, ..b });
        hasta_que_acabe(&mut s);
        assert_eq!(s.resultados.len(), 3);
    }
}
