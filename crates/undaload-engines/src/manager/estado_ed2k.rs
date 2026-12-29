//! Cómo está eD2k ahora: con qué puertos escucha, qué ID tiene y si está en Kad. Hay un solo sitio que lo dice, y avisa
//! solo cuando cambia, venga de donde venga el cambio.
//!
//! Lo que mejora se dice al momento. Lo que empeora, si dura: al cambiar de servidor la ID falta unos segundos siempre.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use tokio::sync::watch;

use super::EngineManager;
use crate::amule::{Id, Kad};
use crate::amuled::PuertosAmule;

/// Lo que tiene que durar algo peor para contarlo. Se mira cada minuto: con uno justo se iría a la vuelta siguiente.
const MARGEN: Duration = Duration::from_secs(55);

/// Los puertos en los que escucha eD2k, que son los que hay que abrir en el router.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PuertosEd2k {
    /// TCP: por donde llega la gente, y el que prueba el servidor para dar la ID alta.
    pub tcp: u16,
    /// UDP: Kad y las esperas.
    pub udp: u16,
    /// UDP de los servidores, siempre el TCP más tres.
    pub servidores: u16,
}

impl From<PuertosAmule> for PuertosEd2k {
    fn from(p: PuertosAmule) -> Self {
        Self {
            tcp: p.tcp,
            udp: p.udp,
            servidores: p.tcp_mas_3,
        }
    }
}

/// Por qué está como está, cuando se sabe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CausaEd2k {
    /// Esta red deja pasar la web y no el P2P: pedir los puertos no arregla nada.
    Filtrada,
    /// No ha entrado en ningún servidor ni en Kad, y no consta que la red filtre. Lo normal es que no haya red.
    SinRed,
    /// La persona ha abierto su aMule, y se le han dejado sus puertos.
    Cedidos,
    /// Escucha en otros puertos: los de antes estaban ocupados o no llegaban.
    PuertosNuevos,
}

/// Lo último que se sabe de eD2k.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EstadoEd2k {
    /// En los que escucha. Nada si está apagado.
    pub puertos: Option<PuertosEd2k>,
    /// La que le ha dado el servidor. Nada si no está en ninguno.
    pub id: Option<Id>,
    /// Abierto o tras un cortafuegos. Nada si no ha entrado en Kad.
    pub kad: Option<Kad>,
    /// Lo que explica el último cambio. Con ID alta no hay nada que explicar.
    pub causa: Option<CausaEd2k>,
}

/// Lo que hace falta recordar para no avisar de lo que se arregla solo.
#[derive(Debug, Default)]
struct Memoria {
    /// Los últimos puertos, también si ahora está apagado.
    ultimos: Option<PuertosEd2k>,
    /// Los próximos puertos cambian porque se le dejan al aMule de la persona.
    cede: bool,
    id_peor: Option<Instant>,
    kad_peor: Option<Instant>,
    fuera: Option<Instant>,
    apagado: Option<Instant>,
}

#[derive(Debug)]
pub(super) struct Canal {
    dice: watch::Sender<EstadoEd2k>,
    memoria: Mutex<Memoria>,
}

impl Default for Canal {
    fn default() -> Self {
        Self {
            dice: watch::Sender::new(EstadoEd2k::default()),
            memoria: Mutex::default(),
        }
    }
}

/// Lo que hay que dar por bueno: lo nuevo, si es igual o mejor o lleva un rato así; si no, lo de antes.
fn asentar<T: Copy>(
    antes: Option<T>,
    ahora: Option<T>,
    vale: impl Fn(Option<T>) -> u8,
    peor: &mut Option<Instant>,
    ya: Instant,
) -> Option<T> {
    if vale(ahora) >= vale(antes) {
        *peor = None;
        return ahora;
    }
    if ha_durado(peor, ya) {
        *peor = None;
        return ahora;
    }
    antes
}

fn ha_durado(desde: &mut Option<Instant>, ya: Instant) -> bool {
    ya.saturating_duration_since(*desde.get_or_insert(ya)) >= MARGEN
}

fn vale_la_id(id: Option<Id>) -> u8 {
    match id {
        Some(Id::Alta) => 2,
        Some(Id::Baja) => 1,
        None => 0,
    }
}

fn vale_kad(kad: Option<Kad>) -> u8 {
    match kad {
        Some(Kad::Abierto) => 2,
        Some(Kad::Cortafuegos) => 1,
        _ => 0,
    }
}

impl Canal {
    fn memoria(&self) -> MutexGuard<'_, Memoria> {
        self.memoria.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn poner(&self, nuevo: EstadoEd2k) {
        self.dice
            .send_if_modified(|e| std::mem::replace(e, nuevo) != nuevo);
    }

    /// Se le van a dejar los puertos al aMule de la persona: los próximos serán otros por eso.
    pub(super) fn cede(&self) {
        self.memoria().cede = true;
    }

    /// aMule ha arrancado y escucha en estos.
    pub(super) fn arranca(&self, puertos: PuertosEd2k) {
        let mut m = self.memoria();
        m.apagado = None;
        let cede = std::mem::take(&mut m.cede);
        let cambian = m.ultimos.replace(puertos).is_some_and(|p| p != puertos);
        let antes = *self.dice.borrow();
        let causa = match (cambian, cede) {
            (true, true) => Some(CausaEd2k::Cedidos),
            (true, false) => Some(CausaEd2k::PuertosNuevos),
            (false, _) => antes.causa,
        };
        self.poner(EstadoEd2k {
            puertos: Some(puertos),
            causa,
            ..antes
        });
    }

    /// Lo que dice aMule de su conexión.
    pub(super) fn mira(&self, id: Option<Id>, kad: Option<Kad>, filtrada: bool, ya: Instant) {
        let mut m = self.memoria();
        m.apagado = None;
        let antes = *self.dice.borrow();
        let kad = kad.filter(|k| matches!(k, Kad::Abierto | Kad::Cortafuegos));
        // La de antes puede seguir dándose por buena un rato: eso no borra lo que se sabe.
        let llega = id == Some(Id::Alta);
        // Con la red filtrada se ha salido a propósito: no hay nada que esperar.
        let (id, kad) = if filtrada {
            (m.id_peor, m.kad_peor) = (None, None);
            (id, kad)
        } else {
            (
                asentar(antes.id, id, vale_la_id, &mut m.id_peor, ya),
                asentar(antes.kad, kad, vale_kad, &mut m.kad_peor, ya),
            )
        };
        let fuera = id.is_none() && kad.is_none();
        if !fuera {
            m.fuera = None;
        }
        let causa = if filtrada {
            Some(CausaEd2k::Filtrada)
        } else if llega {
            None
        } else if fuera
            && (antes.id.is_some() || antes.kad.is_some() || ha_durado(&mut m.fuera, ya))
        {
            Some(CausaEd2k::SinRed)
        } else {
            let de_red = |c: &CausaEd2k| matches!(c, CausaEd2k::Filtrada | CausaEd2k::SinRed);
            antes.causa.filter(|c| fuera || !de_red(c))
        };
        self.poner(EstadoEd2k {
            id,
            kad,
            causa,
            ..antes
        });
    }

    /// aMule no contesta. Si es que se está reiniciando, dura menos que el margen.
    pub(super) fn no_contesta(&self, ya: Instant) {
        let mut m = self.memoria();
        if !ha_durado(&mut m.apagado, ya) {
            return;
        }
        (m.id_peor, m.kad_peor, m.fuera) = (None, None, None);
        self.poner(EstadoEd2k::default());
    }
}

impl EngineManager {
    /// Cómo está eD2k: lo último que se sabe y un aviso cada vez que cambie. Se puede escuchar desde varios sitios a la
    /// vez. Si cambia dos veces antes de mirarlo, se ve lo último.
    #[must_use]
    pub fn estado_ed2k(&self) -> watch::Receiver<EstadoEd2k> {
        self.inner.estado_ed2k.dice.subscribe()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UNOS: PuertosEd2k = PuertosEd2k {
        tcp: 36_940,
        udp: 36_950,
        servidores: 36_943,
    };
    const OTROS: PuertosEd2k = PuertosEd2k {
        tcp: 41_000,
        udp: 41_010,
        servidores: 41_003,
    };
    const ALTA: Option<Id> = Some(Id::Alta);
    const BAJA: Option<Id> = Some(Id::Baja);
    const ABIERTO: Option<Kad> = Some(Kad::Abierto);

    struct Banco {
        canal: Canal,
        oye: watch::Receiver<EstadoEd2k>,
        ya: Instant,
    }

    impl Banco {
        fn nuevo() -> Self {
            let canal = Canal::default();
            let oye = canal.dice.subscribe();
            Self {
                canal,
                oye,
                ya: Instant::now(),
            }
        }

        /// Lo que se avisa, si se avisa.
        fn avisa(&mut self) -> Option<EstadoEd2k> {
            let hay = self.oye.has_changed().expect("sigue abierto");
            hay.then(|| *self.oye.borrow_and_update())
        }

        fn a_los(&mut self, segundos: u64, id: Option<Id>, kad: Option<Kad>) -> Option<EstadoEd2k> {
            let ya = self.ya + Duration::from_secs(segundos);
            self.canal.mira(id, kad, false, ya);
            self.avisa()
        }

        fn en_marcha() -> Self {
            let mut b = Self::nuevo();
            b.canal.arranca(UNOS);
            b.a_los(0, ALTA, ABIERTO).expect("ha entrado");
            b
        }
    }

    #[test]
    fn se_avisa_de_lo_que_cambia_y_de_nada_mas() {
        let mut b = Banco::nuevo();
        assert_eq!(b.avisa(), None);
        b.canal.arranca(UNOS);
        let e = b.avisa().expect("ya escucha");
        assert_eq!((e.puertos, e.causa), (Some(UNOS), None), "los primeros");
        let e = b.a_los(5, ALTA, ABIERTO).expect("entra");
        assert_eq!((e.id, e.kad, e.causa), (ALTA, ABIERTO, None));
        assert_eq!(b.a_los(65, ALTA, ABIERTO), None);
        b.canal.arranca(UNOS);
        assert_eq!(b.avisa(), None, "se reinicia con los mismos");
    }

    #[test]
    fn la_id_que_falta_un_momento_no_se_ha_perdido() {
        let mut b = Banco::en_marcha();
        assert_eq!(b.a_los(60, None, ABIERTO), None, "cambia de servidor");
        assert_eq!(b.a_los(80, ALTA, ABIERTO), None, "ya está otra vez");
        assert_eq!(b.a_los(120, BAJA, ABIERTO), None, "el margen es otro");
        let e = b.a_los(180, BAJA, ABIERTO).expect("dura");
        assert_eq!((e.id, e.causa), (BAJA, None), "no se sabe por qué");
        let e = b.a_los(181, ALTA, ABIERTO).expect("al momento");
        assert_eq!(e.id, ALTA);
    }

    #[test]
    fn sin_red_se_dice_y_al_volver_se_olvida() {
        let mut b = Banco::en_marcha();
        assert_eq!(b.a_los(60, None, Some(Kad::Conectando)), None);
        let e = b.a_los(120, None, Some(Kad::Desconectado)).expect("dura");
        assert_eq!((e.id, e.kad), (None, None));
        assert_eq!(e.causa, Some(CausaEd2k::SinRed));
        assert_eq!(b.a_los(180, None, None), None, "una vez");
        let e = b.a_los(240, BAJA, None).expect("vuelve");
        assert_eq!((e.id, e.causa), (BAJA, None));
    }

    /// Recién abierto aún no ha entrado en ningún sitio, y no es que falte la red.
    #[test]
    fn al_arrancar_no_se_dice_que_falta_la_red() {
        let mut b = Banco::nuevo();
        b.canal.arranca(UNOS);
        b.avisa();
        assert_eq!(b.a_los(0, None, None), None);
        let e = b
            .a_los(60, None, None)
            .expect("ya tendría que haber entrado");
        assert_eq!(e.causa, Some(CausaEd2k::SinRed));
    }

    #[test]
    fn los_puertos_nuevos_dicen_por_que() {
        let mut b = Banco::en_marcha();
        b.canal.arranca(OTROS);
        let e = b.avisa().expect("otros");
        assert_eq!(
            (e.puertos, e.causa),
            (Some(OTROS), Some(CausaEd2k::PuertosNuevos))
        );
        b.canal.cede();
        b.canal.arranca(UNOS);
        let e = b.avisa().expect("cedidos");
        assert_eq!((e.puertos, e.causa), (Some(UNOS), Some(CausaEd2k::Cedidos)));
        b.a_los(0, BAJA, ABIERTO);
        let e = b.a_los(60, BAJA, ABIERTO).expect("con ellos no llega");
        assert_eq!((e.id, e.causa), (BAJA, Some(CausaEd2k::Cedidos)));
        let e = b.a_los(61, ALTA, ABIERTO).expect("ya llega");
        assert_eq!(e.causa, None);
    }

    #[test]
    fn una_red_que_filtra_no_espera() {
        let mut b = Banco::en_marcha();
        b.canal.mira(None, None, true, b.ya);
        let e = b.avisa().expect("al momento");
        assert_eq!((e.id, e.causa), (None, Some(CausaEd2k::Filtrada)));
        let e = b.a_los(1, None, None);
        assert_eq!(
            e, None,
            "sin entrar aún, sigue siendo lo último que se sabe"
        );
        let e = b.a_los(2, ALTA, ABIERTO).expect("deja de filtrar");
        assert_eq!((e.id, e.causa), (ALTA, None));
    }

    #[test]
    fn apagado_no_tiene_puertos_y_reiniciarse_no_es_apagarse() {
        let mut b = Banco::en_marcha();
        b.canal.no_contesta(b.ya);
        assert_eq!(b.avisa(), None, "puede estar reiniciándose");
        b.canal.no_contesta(b.ya + MARGEN);
        assert_eq!(b.avisa(), Some(EstadoEd2k::default()));
        b.canal.arranca(OTROS);
        let e = b.avisa().expect("vuelve");
        assert_eq!(
            e.causa,
            Some(CausaEd2k::PuertosNuevos),
            "se acuerda de los de antes"
        );
    }
}
