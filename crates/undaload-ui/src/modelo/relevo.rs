//! Quien ya tenía el modelo de antes pasa al que se recomienda ahora sin quedarse sin asistente: sigue contestando el suyo hasta que el
//! nuevo está entero, arranca y contesta bien. El de antes se guarda un día, por si el nuevo falla, y entonces se quita, solo si lo bajó la
//! app.
//!
//! Si algo falla, todo sigue como estaba y se intenta otro día sin decir nada.

use std::time::{SystemTime, UNIX_EPOCH};

use super::*;

/// Lo que tiene que llevar Undine sin usarse para probar el nuevo: mientras, no contesta.
const SIN_USAR: Duration = Duration::from_secs(5 * 60);
/// Cuándo se vuelve a intentar después de un fallo.
const OTRO_DIA: Duration = Duration::from_secs(20 * 3600);
/// Lo que se guarda el de antes, por si el nuevo deja de ir.
const POR_SI_ACASO: Duration = Duration::from_secs(24 * 3600);
/// Cada cuánto se mira si la red ha pasado a contar los datos.
const CADA_CUANTO: Duration = Duration::from_secs(30);
/// Disco que tiene que sobrar, además de lo de siempre: esto no lo ha pedido la persona, y durante un rato están los dos.
const SOBRA: u64 = 30 << 30;
/// Lo que tarda la memoria en volver al apagar un modelo, en segundos.
const EN_VOLVER: u32 = 20;

fn ahora() -> u64 {
    let desde = SystemTime::now().duration_since(UNIX_EPOCH);
    desde.map_or(0, |d| d.as_secs())
}

impl Propio {
    /// La calidad de antes, que es la que contesta, y la que la releva. Nada si la ha elegido la persona o si la nueva ya ha
    /// contestado aquí.
    pub(super) fn relevo(&self) -> Option<(Calidad, Calidad)> {
        if abrir(&self.eleccion).calidad.is_some() {
            return None;
        }
        let motor = eleccion::motor(self.equipo()).ok()?;
        let nueva = eleccion::recomendado(self.equipo(), motor).calidad;
        let hecho = {
            let (r, sigla) = (abrir(&self.recuerdo), &nueva.datos().sigla);
            r.pequeno || r.probada.as_ref() == Some(sigla) || r.velocidades.contains_key(sigla)
        };
        if hecho || nueva == Calidad::PEQUENA {
            return None;
        }
        let va = |c: &Calidad| {
            let suyo = Ajuste::con(self.equipo(), motor, *c);
            c.datos().reserva && eleccion::motivo(self.equipo(), &suyo).is_none()
        };
        let en_disco = self.lugares.en_disco();
        let vieja = en_disco.iter().rev().map(|(c, _)| *c).find(va)?;
        // Una con más bits no se cambia por otra con menos: nadie ha medido que gane.
        (vieja < nueva).then_some((vieja, nueva))
    }

    /// ¿Merece la pena mirarlo ahora? No toca el disco.
    pub(crate) fn puede_relevarse(&self) -> bool {
        !self.relevando.load(Ordering::Acquire) && abrir(&self.recuerdo).otro_dia <= ahora()
    }

    /// Trae el modelo que releva al de antes, lo prueba y se queda con él. Se deja si la persona elige otra cosa o si `puede` deja de
    /// ser verdad; lo bajado se aprovecha la próxima vez.
    pub(crate) async fn relevar(
        &self,
        modelo: &str,
        puede: impl Fn() -> bool + Sync,
        avisar: impl Fn(Noticia) + Sync,
    ) {
        if self.relevando.swap(true, Ordering::AcqRel) {
            return;
        }
        let _relevando = Ocupado::nuevo(&self.relevando);
        self.quitar_el_de_antes();
        let Some((vieja, nueva)) = self.relevo() else {
            return;
        };
        let no_va = abrir(&self.recuerdo).no_va.as_ref() == Some(&nueva.datos().sigla);
        if no_va || self.ajeno(modelo).await.is_some() || !puede() {
            return;
        }
        let suya = *abrir(&self.eleccion);
        let pide = Eleccion {
            calidad: Some(nueva),
            ..suya
        };
        let Ok(ajuste) = instalador::deseado(self.equipo(), pide) else {
            return;
        };
        if ajuste.calidad != nueva {
            return;
        }
        if self.lugares.con_ajuste(ajuste).is_none() {
            let traido = tokio::select! {
                traido = self.traer(pide, ajuste, &avisar) => traido,
                () = deja_de_poder(&puede) => false,
                () = self.cambia.notified() => false,
            };
            if !traido {
                return;
            }
        }
        self.probar_el_nuevo(vieja, ajuste, &avisar).await;
    }

    /// Baja lo que falte. Dice cuánto ocupa una vez, al empezar.
    async fn traer(
        &self,
        pide: Eleccion,
        ajuste: Ajuste,
        avisar: &(impl Fn(Noticia) + Sync),
    ) -> bool {
        let faltan = self.lugares.por_bajar(&self.lugares.faltan(ajuste));
        if faltan > 0 && instalador::impedimento(&self.lugares, faltan + SOBRA).is_some() {
            self.otro_dia();
            return false;
        }
        let sigla = &ajuste.calidad.datos().sigla;
        let contar = |avance: Avance| {
            let empieza = matches!(avance, Avance::Bajando { hechos, .. } if hechos > 0);
            if !empieza || abrir(&self.recuerdo).avisado.as_ref() == Some(sigla) {
                return;
            }
            self.recordar(|r| r.avisado = Some(sigla.clone()));
            avisar(Noticia::Mejora(faltan));
        };
        let (lugares, equipo) = (&self.lugares, self.equipo());
        match instalador::instalar(lugares, equipo, pide, &self.red, contar).await {
            Ok(_) => true,
            Err(fallo) => {
                undaload_sistema::diario::anotar("asistente", fallo.mensaje());
                self.otro_dia();
                false
            }
        }
    }

    /// Con nadie usándolo y con sitio, carga el nuevo y le pide algo. Si contesta bien y a buen ritmo, se queda.
    async fn probar_el_nuevo(
        &self,
        vieja: Calidad,
        ajuste: Ajuste,
        avisar: &(impl Fn(Noticia) + Sync),
    ) {
        let en_disco = self.que_puede_escribir(false);
        if self.usado_hace(SIN_USAR) || en_disco == EnDisco::Nada || self.otro_cargado().await {
            return;
        }
        let mut servidor = self.servidor.lock().await;
        if self.contestando() || self.cerrado.load(Ordering::Acquire) {
            return;
        }
        // Los dos a la vez no caben. Si esto no sale, el de antes se carga con la siguiente pregunta, como siempre.
        *servidor = None;
        if !self.hay_sitio(&ajuste).await {
            return;
        }
        let Some(suyo) = self.arrancar_el_nuevo(ajuste).await else {
            return;
        };
        let va = suyo.ajuste();
        if let Err(motivo) = self.mac.probar(suyo.base(), suyo.clave()).await {
            undaload_sistema::diario::anotar("asistente", format!("el nuevo: {motivo}"));
            self.no_va(&ajuste);
            return;
        }
        let velocidad = suyo.velocidad();
        if velocidad.is_some_and(|v| v < eleccion::minima(self.equipo(), &va)) {
            self.no_va(&ajuste);
            return;
        }
        // Lo ha cambiado la persona mientras se probaba: manda ella.
        if abrir(&self.eleccion).calidad.is_some() {
            return;
        }
        let sigla = ajuste.calidad.datos().sigla.clone();
        self.recordar(|r| {
            r.velocidades
                .extend(velocidad.map(|v| (sigla.clone(), v.round())));
            r.probada = Some(sigla);
            r.antes = Some(vieja.datos().sigla.clone());
            r.desde = ahora();
            r.sin_probar = false;
            r.rebajado = None;
        });
        if va != ajuste {
            self.quedarse_con(&va);
        }
        *servidor = Some(suyo);
        *abrir(&self.usado) = Some(Instant::now());
        drop(servidor);
        self.irse_si_estorba();
        self.quitar_lo_empezado();
        avisar(Noticia::Relevado);
    }

    async fn hay_sitio(&self, ajuste: &Ajuste) -> bool {
        let e = eleccion::estimar(self.equipo(), ajuste);
        for _ in 0..EN_VOLVER {
            if arranque(self.mac.memoria(self.equipo().ram_gib), &e) == Arranque::Adelante {
                return true;
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        false
    }

    /// Lo arranca, con menos si hace falta. Si no hay manera, apunta si es que no va aquí o si hay que volver a bajarlo.
    async fn arrancar_el_nuevo(&self, entero: Ajuste) -> Option<Box<dyn EnMarcha>> {
        let (equipo, propia) = (self.equipo(), &self.lugares.propia);
        let mut ajuste = entero;
        loop {
            let lista = self.lugares.con_ajuste(ajuste)?;
            let fin = self.mac.arrancar(&lista, equipo, propia, EnDisco::DePaso);
            match fin.await {
                Ok(suyo) => return Some(suyo),
                Err(Fallo::Motor(_) | Fallo::SinMemoria) => {
                    if let Some(menor) = eleccion::escalon(equipo, &ajuste, &[]) {
                        ajuste = menor;
                        continue;
                    }
                    let danados = self.mac.danados(&self.lugares, entero).await;
                    if danados.is_empty() {
                        self.no_va(&entero);
                    } else {
                        // Los de la persona no se tocan: `quitar_danados` solo quita los de la app.
                        self.lugares.quitar_danados(danados);
                        self.otro_dia();
                    }
                    return None;
                }
                Err(otro) => {
                    undaload_sistema::diario::anotar("asistente", otro.mensaje());
                    self.otro_dia();
                    return None;
                }
            }
        }
    }

    /// Aquí no va: se queda el de antes, y del nuevo se quita lo que bajó la app.
    fn no_va(&self, ajuste: &Ajuste) {
        let nueva = ajuste.calidad;
        self.recordar(|r| r.no_va = Some(nueva.datos().sigla.clone()));
        self.quitar(|c| c == nueva);
    }

    /// Pasado su día, el de antes sobra. Solo se borra lo que bajó la app.
    fn quitar_el_de_antes(&self) {
        let nueva = {
            let r = abrir(&self.recuerdo);
            let ya = r.antes.is_some() && r.desde + POR_SI_ACASO.as_secs() <= ahora();
            r.probada.clone().filter(|_| ya)
        };
        let Some(nueva) = nueva.as_deref().and_then(Calidad::de) else {
            return;
        };
        self.quitar(|c| c.datos().reserva && c < nueva);
        self.recordar(|r| r.antes = None);
    }

    /// El que se acaba de estrenar no arranca: vuelve el de antes, si sigue ahí. Dice si ha podido ser.
    pub(super) fn volver_a_la_de_antes(&self) -> bool {
        let antes = abrir(&self.recuerdo).antes.clone();
        let Some(antes) = antes.as_deref().and_then(Calidad::de) else {
            return false;
        };
        if !self.lugares.en_disco().iter().any(|(c, _)| *c == antes) {
            return false;
        }
        self.recordar(|r| {
            let nueva = r.probada.take();
            if let Some(sigla) = &nueva {
                r.velocidades.remove(sigla);
            }
            (r.no_va, r.antes, r.rebajado) = (nueva, None, None);
        });
        true
    }

    /// Lo que se empezó a bajar y ya no se va a seguir. Lo del relevo que viene, no.
    pub(super) fn quitar_lo_empezado(&self) {
        let viene = self.relevo().map(|(_, nueva)| Eleccion {
            calidad: Some(nueva),
            contexto: None,
        });
        let hacen_falta = viene
            .and_then(|pide| instalador::deseado(self.equipo(), pide).ok())
            .map(|a| self.lugares.faltan(a))
            .unwrap_or_default();
        self.lugares.quitar_lo_empezado(&hacen_falta);
    }

    /// Borra del disco esas calidades, solo si las bajó la app.
    pub(super) fn quitar(&self, cuales: impl Fn(Calidad) -> bool) {
        for calidad in Calidad::todas().filter(|c| cuales(*c)) {
            if self.lugares.borrable(calidad).is_some()
                && let Err(e) = self.lugares.borrar(calidad)
            {
                undaload_sistema::diario::anotar("asistente", e);
            }
        }
    }

    fn otro_dia(&self) {
        self.recordar(|r| r.otro_dia = ahora() + OTRO_DIA.as_secs());
    }
}

async fn deja_de_poder(puede: &(impl Fn() -> bool + Sync)) {
    loop {
        tokio::time::sleep(CADA_CUANTO).await;
        if !puede() {
            return;
        }
    }
}
