//! Los avisos breves y lo que ha salido mal. Un error se enseña unos segundos y se retira, pero no se da por
//! leído hasta que la persona lo cierra o abre la lista: lo que no cabe o nadie ha visto se queda en ella.

use rune::{Icon, Tx};

use crate::icons;
use crate::movido::Paso;
use crate::state::{Dialogo, Pantalla, State, Tono};

mod sujeto;

#[cfg(test)]
pub(crate) use sujeto::de_la_descarga;
pub use sujeto::{Accion, Sujeto};
pub(crate) use sujeto::{hacer, hacer_en_la_lista};

/// Avisos que esperan su turno; con más, los errores van a la lista.
const ESPERAN: usize = 4;
/// Desde cuántas cosas con el mismo motivo se cuentan juntas: un disco lleno que para veinte es un aviso, no veinte.
const MUCHAS: usize = 4;
/// Cuántas se nombran de esas.
const NOMBRADAS: usize = 3;
/// Errores distintos que se guardan.
const GUARDADOS: usize = 500;

/// Aviso breve sobre algo que se acaba de hacer.
#[derive(Clone, Debug, PartialEq)]
pub struct Aviso {
    /// Qué ha pasado.
    pub texto: String,
    /// Lo que hace falta añadir. De lo que ha salido mal, su nombre se pone solo delante.
    pub detalle: String,
    /// Si salió bien o mal, y entonces con qué.
    pub tono: Tono,
    /// Segundo del reloj de la app en que se retira; se fija al mostrarlo.
    pub hasta: Option<f64>,
    /// Lo que se puede hacer desde él.
    pub lleva: Option<Lleva>,
}

/// Adónde lleva un aviso.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lleva {
    /// Al cuadro que explica qué hacer con los puertos.
    Puertos,
    /// A la lista de los errores que no se han leído.
    Errores,
    /// Lo que cuenta se puede deshacer desde él.
    Deshacer,
    /// Quita de la Biblioteca lo que ya no estaba en su carpeta al tirar la tanda de ese número.
    Olvidar(u64),
    /// A hacer sitio en el disco.
    HacerSitio,
    /// A lo que está repetido en la Biblioteca.
    Repetidos,
    /// A Ajustes, que es donde se arregla.
    Ajustes,
    /// A su sitio en los Ajustes del Sistema: eso solo lo puede cambiar la persona.
    DelMac(crate::sistema::Rincon),
    /// Cierra Undaload y lo vuelve a abrir.
    VolverAAbrir,
    /// A elegir otra carpeta de descargas.
    OtraCarpeta,
    /// Vuelve a buscar la versión que no se pudo instalar.
    OtraVersion,
    /// A la regla que se deduce de lo que se acaba de hacer.
    Siempre,
    /// A bajar el enlace que se acaba de copiar.
    LoCopiado,
    /// A volver a hablar con quien se ha dejado de hablar.
    Hablar(std::net::IpAddr),
    /// Vuelve a poner la regla que se ha quitado.
    ReponerRegla,
    /// Deshace lo último que se ha hecho con un tema suyo.
    VolverDelTema,
    /// Deshace lo último que se ha hecho con una extensión suya.
    VolverDeLaExtension,
    /// A la extensión que se ha apagado por fallar.
    VerLaExtension,
    /// Vuelve a poner el servidor de herramientas que se ha quitado.
    ReponerServidor,
    /// Vuelve a intentar lo que no se pudo deshacer de ese paso de ese trabajo, y solo eso.
    SeguirDeshaciendo(u64, usize),
    /// Devuelve el usuario y la contraseña que se han quitado con ese número.
    ReponerCuenta(u32),
    /// A lo que se pidió para esta noche y ya se puede ver.
    VerLaDeEstaNoche,
    /// Vuelve a pedir lo que ha fallado, y solo eso.
    Reintentar,
    /// Vuelve a abrir la página del router, que no se llegó a ver.
    Router(std::net::IpAddr),
    /// A poner la clave del router, y sigue abriendo los puertos.
    ClaveDelRouter,
    /// Entra en el router a abrir los puertos, con su dedo.
    EntrarEnElRouter,
    /// A la página del router, a elegir cuál es este Mac.
    ElegirEnElRouter,
    /// Quita del router lo que acaba de abrir.
    DeshacerPuertos,
    /// Vuelve a pedirle al Llavero las claves que no dejó leer.
    Llavero,
    /// Vuelve a poner la fuente que se ha quitado.
    ReponerFuente,
    /// Vuelve a poner lo nuevo que se ha descartado.
    ReponerNovedades,
    /// A elegir qué abre Undaload con doble clic.
    AbrirCon,
    /// Deja de seguir por la conexión normal: se espera a que vuelva Tor.
    EsperarATor,
    /// Dice que sí a abrir por Tor las webs que corte el operador.
    AbrirCortadas,
    /// Al informe del último análisis.
    Informe,
    /// A las fuentes, donde están las webs que se acaban de buscar.
    Fuentes,
    /// A la conversación, donde sigue lo que cuenta.
    Charla,
    /// A la copia de otro Mac que se quedó a medio traer.
    Copia,
    /// A lo que se puede hacer con ese archivo, que no está donde se guardó.
    Movido(u32, Paso),
}

impl State {
    /// ¿Cuenta el aviso algo que está en la Papelera? Entonces lleva también a ella.
    pub(crate) fn lleva_a_la_papelera(&self, a: &Aviso) -> bool {
        let en_ella = self.pantalla == Pantalla::Biblioteca
            && self.biblioteca.sitio == crate::biblioteca::Sitio::Papelera;
        a.lleva == Some(Lleva::Deshacer)
            && !en_ella
            && crate::biblioteca::acciones::esta_en_la_papelera(self, a)
    }

    /// Los botones de un aviso.
    pub(crate) fn acciones_del_aviso(&self, a: &Aviso) -> Vec<Accion> {
        match &a.tono {
            Tono::Mal(de) => de.acciones(self, &a.texto, a.lleva),
            _ => a.lleva.map(Accion::Lleva).into_iter().collect(),
        }
    }

    /// Va a la Papelera desde el aviso.
    pub(crate) fn seguir_a_la_papelera(&mut self) {
        self.cerrar_aviso();
        crate::biblioteca::ir(self, crate::biblioteca::Sitio::Papelera);
    }
}

impl Lleva {
    /// Lo que pone en su botón, y su clave.
    pub(crate) fn boton(self) -> (&'static str, &'static str) {
        match self {
            Self::Puertos => (t!("Ver qué hacer"), "aviso-puertos"),
            Self::Errores => (t!("Verlos"), "aviso-errores"),
            Self::Deshacer => (t!("Deshacer"), "aviso-deshacer"),
            Self::LoCopiado => (t!("Descargarlo"), "aviso-copiado"),
            Self::Hablar(_) => (t!("Deshacer"), "aviso-hablar"),
            Self::VolverDelTema => (t!("Deshacer"), "aviso-tema"),
            Self::VolverDeLaExtension => (t!("Deshacer"), "aviso-extension"),
            Self::VerLaExtension => (t!("Ver por qué"), "aviso-extension-rota"),
            Self::Olvidar(_) => (t!("Quitar de la Biblioteca"), "aviso-olvidar"),
            Self::HacerSitio => (t!("Hacer sitio"), "aviso-sitio"),
            Self::Repetidos => (t!("Verlas"), "aviso-repetidos"),
            Self::Ajustes => (t!("Ir a Ajustes"), "aviso-ajustes"),
            Self::DelMac(_) => (t!("Abrir Ajustes del Sistema"), "aviso-del-mac"),
            Self::VolverAAbrir => (t!("Volver a abrir"), "aviso-volver-a-abrir"),
            Self::OtraCarpeta => (t!("Elegir otra carpeta"), "aviso-otra-carpeta"),
            Self::OtraVersion => (t!("Reintentar"), "aviso-otra-version"),
            Self::Siempre => (t!("Sí, verla"), "aviso-siempre"),
            Self::ReponerRegla => (t!("Reponer"), "aviso-reponer"),
            Self::ReponerServidor => (t!("Deshacer"), "aviso-reponer-servidor"),
            Self::SeguirDeshaciendo(..) => (t!("Reintentar"), "aviso-seguir-deshaciendo"),
            Self::ReponerCuenta(_) => (t!("Deshacer"), "aviso-reponer-cuenta"),
            Self::Reintentar => (t!("Reintentar"), "aviso-reintentar"),
            Self::Router(_) => (t!("Reintentar"), "aviso-router"),
            Self::ClaveDelRouter => (t!("Poner la clave"; "del router"), "aviso-clave-router"),
            Self::EntrarEnElRouter => (t!("Abrirlos"), "aviso-entrar-router"),
            Self::ElegirEnElRouter => (t!("Elegirlo"), "aviso-elegir-router"),
            Self::DeshacerPuertos => (t!("Deshacer"), "aviso-deshacer-puertos"),
            Self::Llavero => (t!("Reintentar"), "aviso-llavero"),
            Self::ReponerNovedades => (t!("Deshacer"), "aviso-reponer-novedades"),
            Self::ReponerFuente => (t!("Deshacer"), "aviso-reponer-fuente"),
            Self::VerLaDeEstaNoche => (t!("Ver"; "un vídeo"), "aviso-ver"),
            Self::AbrirCon => (t!("Elegir"), "aviso-abrir-con"),
            Self::Informe => (t!("Ver el informe"), "aviso-informe"),
            Self::Copia => (t!("Traer lo que falta"), "aviso-copia"),
            Self::Movido(_, paso) => paso.boton(),
            Self::Fuentes => (t!("Verlas"), "aviso-fuentes"),
            Self::Charla => (t!("Volver a la conversación"), "aviso-charla"),
            Self::EsperarATor => (t!("Esperar a Tor"), "aviso-esperar-a-tor"),
            Self::AbrirCortadas => (t!("Abrirlas por Tor"), "aviso-abrir-cortadas"),
        }
    }

    /// Su dibujo en el menú del aviso: el que lleva esa palabra en los demás.
    pub(crate) fn icono(self) -> &'static Icon {
        let palabra = self.boton().0;
        let es =
            |suyas: &[&'static str]| suyas.iter().any(|t| undaload_idioma::texto(t) == palabra);
        match () {
            () if es(&[t!("Deshacer"), t!("Reponer")]) => &icons::DESHACER,
            () if es(&[t!("Reintentar"), t!("Ver"), t!("Ver"; "un vídeo")]) => &icons::SEGUIR,
            () if es(&[t!("Descargarlo"), t!("Descargar otra vez")]) => &icons::DESCARGA,
            () if es(&[t!("Buscarlo en este Mac"), t!("Buscar otra")]) => &icons::LUPA,
            () if es(&[t!("Hacer sitio")]) => &icons::DISCO,
            () if es(&[t!("Elegir otra carpeta")]) => &icons::CARPETA,
            () if es(&[t!("Quitar de la Biblioteca")]) => &icons::QUITAR,
            () if es(&[t!("Ir a Ajustes"), t!("Abrir Ajustes del Sistema")]) => &icons::AJUSTES,
            () => &icons::ADELANTE,
        }
    }
}

/// Hace lo que ofrece un aviso.
pub(crate) fn seguir_aviso(s: &mut State, lleva: Lleva, tx: &mut Tx) {
    match lleva {
        Lleva::Puertos => {
            s.cerrar_aviso();
            s.abrir(crate::state::Dialogo::Puertos { comprobado: false });
        }
        Lleva::Errores => s.ver_errores(),
        Lleva::Repetidos => {
            s.cerrar_aviso();
            crate::biblioteca::llegan::ver(s);
        }
        Lleva::Deshacer => crate::biblioteca::acciones::deshacer_lo_del_aviso(s),
        Lleva::LoCopiado => {
            s.cerrar_aviso();
            crate::ordenes::anadir_lo_copiado(s, tx);
        }
        Lleva::Hablar(ip) => {
            s.cerrar_aviso();
            s.entorno.motores().volver_a_hablar_con(ip);
        }
        Lleva::Olvidar(numero) => {
            s.cerrar_aviso();
            crate::biblioteca::acciones::olvidar_los_que_faltan(s, numero);
        }
        Lleva::HacerSitio => {
            s.cerrar_aviso();
            crate::sitio::hacer(s);
        }
        Lleva::EsperarATor => crate::si_tor_falla::esperar(s),
        Lleva::AbrirCortadas => {
            s.cerrar_aviso();
            crate::corte::elegir(s, true);
            s.avisar_con_su_ajuste(t!(
                "Hecho. Lo cambias en Ajustes, en «Si mi operador corta una web, abrirla por Tor»"
            ));
        }
        Lleva::Charla => {
            s.cerrar_aviso();
            s.ir_a(Pantalla::Asistente);
        }
        Lleva::Fuentes => {
            s.cerrar_aviso();
            s.ir_a(crate::state::Pantalla::Fuentes);
        }
        Lleva::Ajustes => {
            use crate::vista::ajustes;
            let suyo = s
                .aviso_a_la_vista()
                .and_then(|a| ajustes::del_que_habla(&a.texto));
            s.cerrar_aviso();
            match suyo {
                Some(ajuste) => ajustes::abrir_uno(s, ajuste),
                None => s.ir_a(Pantalla::Ajustes),
            }
        }
        Lleva::DelMac(rincon) => {
            s.cerrar_aviso();
            rincon.abrir(s);
        }
        Lleva::VolverAAbrir => {
            s.cerrar_aviso();
            crate::al_dia::volver_a_abrir(s);
        }
        Lleva::OtraCarpeta => {
            s.cerrar_aviso();
            crate::runtime::elegir_general(tx);
        }
        Lleva::OtraVersion => {
            s.cerrar_aviso();
            crate::al_dia::buscar(s);
            crate::al_dia::ensenar(s, tx);
        }
        Lleva::Siempre => {
            s.cerrar_aviso();
            crate::reglas::abrir_la_ofrecida(s);
        }
        Lleva::ReponerRegla => {
            s.cerrar_aviso();
            crate::reglas::reponer(s);
        }
        Lleva::VolverDelTema => {
            crate::mis_temas::volver(s);
            s.cerrar_aviso();
        }
        Lleva::VolverDeLaExtension => {
            s.cerrar_aviso();
            crate::mis_extensiones::volver(s);
        }
        Lleva::VerLaExtension => {
            s.cerrar_aviso();
            crate::mis_extensiones::ver_la_que_fallo(s);
        }
        Lleva::ReponerServidor => {
            s.cerrar_aviso();
            crate::agente::mcp::reponer(s);
        }
        Lleva::SeguirDeshaciendo(trabajo, paso) => {
            s.cerrar_aviso();
            crate::agente::encargarse::deshacer(s, trabajo, paso);
        }
        Lleva::ReponerCuenta(numero) => {
            // Antes de cerrarlo: con él se va lo que se puede devolver.
            crate::quitadas::reponer(s, numero);
            s.cerrar_aviso();
        }
        Lleva::VerLaDeEstaNoche => {
            s.cerrar_aviso();
            crate::noche::ver_la_lista(s, tx);
        }
        Lleva::Reintentar => {
            s.cerrar_aviso();
            crate::altas::reintentar_todas(s);
        }
        Lleva::Router(ip) => {
            s.cerrar_aviso();
            // Si ha cambiado de red, ya no es suyo: con el mismo botón se le dice qué hacer.
            if !crate::navegador::puente::abrir_router_a_solas(s, ip) {
                s.abrir(crate::state::Dialogo::Puertos { comprobado: false });
            }
        }
        Lleva::ClaveDelRouter => {
            s.cerrar_aviso();
            crate::router::solo::poner_la_clave(s);
        }
        Lleva::EntrarEnElRouter => {
            s.cerrar_aviso();
            crate::router::solo::con_clave(s);
        }
        Lleva::ElegirEnElRouter => {
            s.cerrar_aviso();
            crate::navegador::puente::ver_como_va(s);
        }
        Lleva::DeshacerPuertos => {
            s.cerrar_aviso();
            crate::router::solo::deshacer(s);
        }
        Lleva::Llavero => {
            s.cerrar_aviso();
            crate::runtime::releer_llavero(s);
        }
        Lleva::ReponerFuente => {
            s.cerrar_aviso();
            crate::webs::deshacer_la_ultima(s);
        }
        Lleva::ReponerNovedades => {
            s.cerrar_aviso();
            crate::novedades::reponer(s);
        }
        Lleva::AbrirCon => {
            s.cerrar_aviso();
            crate::llegar::por_defecto::abrir(s);
        }
        Lleva::Informe => {
            s.cerrar_aviso();
            crate::llegar::examen::abrir(s);
        }
        Lleva::Copia => {
            s.cerrar_aviso();
            crate::copia::seguir(s);
        }
        Lleva::Movido(numero, paso) => {
            s.cerrar_aviso();
            crate::movido::seguir(s, numero, paso, tx);
        }
    }
}

/// Lo mismo, con cualquiera de sus botones. Al pulsar uno ya se ha leído.
pub(crate) fn hacer_del_aviso(s: &mut State, accion: Accion, tx: &mut Tx) {
    if !matches!(accion, Accion::Lleva(_)) {
        s.cerrar_aviso();
    }
    hacer(s, accion, tx);
}

/// Algo que ha salido mal y no se ha leído.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PorLeer {
    /// Qué ha pasado.
    pub texto: String,
    /// Cómo se llama aquello de lo que habla, y lo que haya que añadir.
    pub detalle: String,
    /// De qué habla.
    pub de: Sujeto,
    /// La última vez, en segundos Unix.
    pub cuando: i64,
    /// Cuántas veces ha pasado.
    pub veces: usize,
    /// Lo que ofrecía el aviso.
    pub lleva: Option<Lleva>,
    /// Lo que se dijo antes de lo mismo.
    pub antes: Vec<String>,
    /// Estaba a la vista cuando se dijo o después: si deja de estar, es que se ha quitado.
    pub(crate) estaba: bool,
    /// Iba mal ella misma, y no solo lo que se quiso hacer con ella.
    pub(crate) iba_mal: bool,
    /// Ya se ha arreglado, o ya no hay nada que arreglar: no cuenta como por leer.
    pub(crate) resuelto: bool,
    /// Cómo está ahora.
    pub(crate) ahora: Option<String>,
    /// Lo que ha pasado al pulsar uno de sus botones.
    pub(crate) hecho: Option<String>,
    /// Sus botones.
    pub(crate) acciones: Vec<Accion>,
    /// Si es de muchas cosas a la vez, cada una con lo suyo.
    pub(crate) todas: Vec<PorLeer>,
}

impl PorLeer {
    fn es(&self, a: &Aviso) -> bool {
        (&self.texto, &self.detalle) == (&a.texto, &a.detalle)
    }

    pub(crate) fn nuevo(a: &Aviso, de: Sujeto, cuando: i64) -> Self {
        Self {
            texto: a.texto.clone(),
            detalle: a.detalle.clone(),
            de,
            cuando,
            veces: 1,
            lleva: a.lleva,
            antes: Vec::new(),
            estaba: false,
            iba_mal: false,
            resuelto: false,
            ahora: None,
            hecho: None,
            acciones: Vec::new(),
            todas: Vec::new(),
        }
    }

    /// Los de un mismo motivo, en uno: de cuáles es, y lo que se puede hacer con todas.
    fn juntar(suyos: Vec<Self>) -> Self {
        let nombres = nombradas(suyos.iter().map(|p| p.detalle.as_str()), suyos.len());
        let mut junto = suyos[0].clone();
        junto.detalle = nombres;
        junto.de = Sujeto::LaApp;
        junto.veces = 1;
        junto.antes.clear();
        junto.todas = suyos;
        junto
    }

    /// Mira cómo está ahora.
    fn mirar(&mut self, s: &State) {
        if !self.todas.is_empty() {
            return self.mirar_todas(s);
        }
        // Lo que se estaba añadiendo ya es una descarga.
        if let Sujeto::Alta(clave) = &self.de
            && let Some(id) = s
                .bajados
                .get(clave)
                .filter(|_| !s.altas.contains_key(clave))
        {
            self.de = Sujeto::Descarga(id.clone());
            self.iba_mal = true;
            self.estaba = false;
        }
        self.estaba |= self.de.esta(s);
        self.iba_mal |= self.de.va_mal(s);
        let como = sujeto::como_esta(s, self);
        self.resuelto = como.as_ref().is_some_and(|(_, ya)| *ya);
        self.ahora = como.map(|(dicho, _)| dicho);
        self.acciones = self.de.acciones(s, &self.texto, self.lleva);
    }
}

impl PorLeer {
    fn mirar_todas(&mut self, s: &State) {
        self.todas.iter_mut().for_each(|p| p.mirar(s));
        let ya = self.todas.iter().filter(|p| p.resuelto).count();
        self.resuelto = ya == self.todas.len();
        self.ahora = (ya > 0).then(|| {
            tf!(
                "Arregladas: {} de {}",
                crate::formato::cantidad(ya as u64),
                crate::formato::cantidad(self.todas.len() as u64)
            )
        });
        self.acciones = Accion::de_todas(&self.todas);
    }
}

/// El que cuenta cuántos no han cabido. El de muchas con el mismo motivo también lleva a la lista, y se va solo.
fn es_el_resumen(a: &Aviso) -> bool {
    a.lleva == Some(Lleva::Errores) && a.hasta == Some(f64::INFINITY)
}

/// «Metropolis, Nosferatu, Häxan y 17 más».
fn nombradas<'a>(nombres: impl Iterator<Item = &'a str>, cuantas: usize) -> String {
    let dichas: Vec<&str> = nombres
        .take(NOMBRADAS)
        .map(|n| n.lines().next().unwrap_or(""))
        .collect();
    let dichas = dichas.join(", ");
    match cuantas.saturating_sub(NOMBRADAS) {
        0 => dichas,
        n => tf!("{dichas} y {} más", crate::formato::cantidad(n as u64)),
    }
}

/// Junta los que son de lo mismo si son muchos, cada uno donde estaba el primero.
fn por_motivo(lista: Vec<PorLeer>) -> Vec<PorLeer> {
    let mut juntos: Vec<Vec<PorLeer>> = Vec::new();
    for p in lista {
        let suyo = |g: &&mut Vec<PorLeer>| {
            let de_algo = g[0].de != Sujeto::LaApp;
            de_algo && g[0].texto == p.texto && g[0].lleva == p.lleva
        };
        let de_algo = p.de != Sujeto::LaApp;
        match juntos.iter_mut().find(suyo).filter(|_| de_algo) {
            Some(g) => g.push(p),
            None => juntos.push(vec![p]),
        }
    }
    let uno = |g: Vec<PorLeer>| match g.len() {
        n if n >= MUCHAS => vec![PorLeer::juntar(g)],
        _ => g,
    };
    juntos.into_iter().flat_map(uno).collect()
}

/// Mira otra vez cómo está aquello que ha fallado: lo que se arregla solo deja de estar por leer.
pub(crate) fn repasar(s: &mut State) {
    if !s.por_leer.is_empty() {
        let mut lista = std::mem::take(&mut s.por_leer);
        lista.iter_mut().for_each(|p| p.mirar(s));
        s.por_leer = lista;
    }
    if let Some(Dialogo::Errores(lista)) = &mut s.dialogo {
        let mut lista = std::mem::take(lista);
        lista.iter_mut().for_each(|p| p.mirar(s));
        s.dialogo = Some(Dialogo::Errores(lista));
    }
}

/// «1 error», «3 errores».
pub fn cuantos(n: usize) -> String {
    if n == 1 {
        t!("1 error").to_owned()
    } else {
        tf!("{n} errores")
    }
}

/// Lo que dice un aviso cuando lo que falta es sitio en el disco, en cada idioma. Una palabra suelta no basta: «is full»
/// también lo dice una conversación.
const FALTA_SITIO: [&str; 18] = [
    "llenado el disco",
    "no hay sitio en el disco",
    "no hay sitio suficiente en el disco",
    "no queda sitio en el disco",
    "Haz sitio en el disco",
    "isk is full",
    "” is full;",
    "doesn't fit on the disk",
    "no room on the disk",
    "no room left on the disk",
    "enough room on the destination disk",
    "Make room on the disk",
    "磁盘已满",
    "磁盘空间不足",
    "”空间不足；",
    "磁盘放不下",
    "磁盘没有剩余空间",
    "腾出磁盘空间后",
];
/// Como dicen que se arregla en Ajustes. En chino, «设置» a secas también es «poner».
const EN_AJUSTES: [&str; 10] = [
    "en Ajustes",
    "in Settings",
    "to Settings, ",
    ": Settings says",
    "在设置",
    "在“设置”",
    "到“设置”",
    "往设置中的“资料",
    "：设置里",
    "设置的“",
];

/// Un error que ya dice dónde se arregla lleva allí.
pub(crate) fn a_donde(texto: &str) -> Option<Lleva> {
    use undaload_engines::salud::CausaFallo;
    // Llega ya en el idioma de la app, y en inglés con el apóstrofo de imprenta o con el recto.
    let texto = &texto.replace('’', "'");
    let dice = |suyas: &[&str]| suyas.iter().any(|t| texto.contains(t));
    if CausaFallo::clasificar_texto(texto, None) == CausaFallo::DiscoLleno || dice(&FALTA_SITIO) {
        return Some(Lleva::HacerSitio);
    }
    if let Some(rincon) = crate::sistema::Rincon::del_que_habla(texto) {
        return Some(Lleva::DelMac(rincon));
    }
    let aqui = dice(&EN_AJUSTES) && !dice(&["Ajustes del Sistema", "System Settings", "系统设置"]);
    aqui.then_some(Lleva::Ajustes)
}

impl State {
    /// Deja un aviso breve.
    pub fn avisar(&mut self, tono: Tono, texto: impl Into<String>) {
        self.avisar_de(tono, texto, "");
    }

    /// Como [`Self::avisar`], con el nombre de aquello de lo que habla en otra línea.
    pub fn avisar_de(&mut self, tono: Tono, texto: impl Into<String>, detalle: &str) {
        let texto = texto.into();
        let lleva = tono.malo().then(|| a_donde(&texto)).flatten();
        self.poner_aviso(Aviso {
            texto,
            detalle: crate::formato::titulo(detalle),
            tono,
            hasta: None,
            lleva,
        });
    }

    /// Dice que algo ha salido mal y ofrece lo que lo arregla.
    pub(crate) fn avisar_con_salida(&mut self, de: Sujeto, texto: impl Into<String>, lleva: Lleva) {
        self.poner_aviso(Aviso {
            texto: texto.into(),
            detalle: String::new(),
            tono: Tono::Mal(de),
            hasta: None,
            lleva: Some(lleva),
        });
    }

    /// Cuenta algo que no es un fallo y, si habla de un ajuste, ofrece ir a él.
    pub(crate) fn avisar_con_su_ajuste(&mut self, texto: &str) {
        let suyo = crate::vista::ajustes::del_que_habla(texto);
        self.poner_aviso(Aviso {
            texto: texto.to_owned(),
            detalle: String::new(),
            tono: Tono::Bien,
            hasta: None,
            lleva: suyo.map(|_| Lleva::Ajustes),
        });
    }

    /// Cuenta algo que se ha hecho y ofrece deshacerlo.
    pub fn avisar_con_vuelta(&mut self, texto: impl Into<String>, detalle: String) {
        self.poner_aviso(Aviso {
            texto: texto.into(),
            detalle,
            tono: Tono::Bien,
            hasta: None,
            lleva: Some(Lleva::Deshacer),
        });
    }

    /// El aviso que se ve. Lo que se está quitando ahora va antes que lo que salió bien, y detrás de lo que ha ido mal.
    /// Prestado, es uno que se lee y se cierra; propio, uno de algo que aún está pasando.
    pub(crate) fn aviso_a_la_vista(&self) -> Option<std::borrow::Cow<'_, Aviso>> {
        use std::borrow::Cow;
        let mal = |a: &&Aviso| a.tono.malo();
        let malo = self.aviso.as_ref().filter(mal).map(Cow::Borrowed);
        let puesto = || self.aviso.as_ref().map(Cow::Borrowed);
        malo.or_else(|| self.yendose.aviso().map(Cow::Owned))
            .or_else(puesto)
    }

    /// Deja un aviso. Uno de algo que ha ido mal no se pierde porque llegue otro detrás: ese espera, y si ya
    /// esperan demasiados va a la lista.
    pub fn poner_aviso(&mut self, mut aviso: Aviso) {
        if let Tono::Mal(de) = &aviso.tono {
            if de.callado(self).is_some() {
                aviso.texto = undaload_engines::salud::sin_nombrar_el_servidor(&aviso.texto);
            }
            let nombre = de.nombre(self);
            let ya = |donde: &str| donde.contains(&nombre);
            if !nombre.is_empty() && !ya(&aviso.texto) && !ya(&aviso.detalle) {
                aviso.detalle = if aviso.detalle.is_empty() {
                    nombre
                } else {
                    format!("{nombre}\n{}", aviso.detalle)
                };
            }
        }
        crate::biblioteca::acciones::ofrecer_deshacer(self, &aviso);
        let igual = |a: &Aviso| (&a.texto, &a.detalle) == (&aviso.texto, &aviso.detalle);
        let malo = aviso.tono.malo();
        if malo {
            self.apuntar_error(&aviso);
            if let Some(junto) = self.junto(&aviso) {
                // El de la propia app no entra en la cuenta, y se enseña aparte aunque diga lo mismo.
                let de_la_app = |a: &Aviso| {
                    a.tono == Tono::Mal(Sujeto::LaApp) && a.lleva != Some(Lleva::Errores)
                };
                let del_mismo =
                    |a: &Aviso| a.tono.malo() && a.texto == junto.texto && !de_la_app(a);
                self.avisos_detras.retain(|a| !del_mismo(a));
                if self
                    .aviso
                    .as_ref()
                    .is_none_or(|a| !a.tono.malo() || del_mismo(a))
                {
                    self.aviso = Some(junto);
                } else {
                    self.avisos_detras.push_front(junto);
                }
                return;
            }
        }
        let ocupado = self
            .aviso
            .as_ref()
            .is_some_and(|a| a.tono.malo() && !es_el_resumen(a) && !igual(a));
        if !ocupado {
            self.aviso = Some(aviso);
            return;
        }
        if self.avisos_detras.iter().any(igual) {
            return;
        }
        if self.avisos_detras.len() >= ESPERAN {
            // Lo que ha salido bien no le quita el sitio a un error.
            let bueno = self.avisos_detras.iter().position(|a| a.tono == Tono::Bien);
            match bueno {
                Some(i) => {
                    self.avisos_detras.remove(i);
                }
                None if malo => {
                    self.sin_salir += 1;
                    return;
                }
                None => return,
            }
        }
        self.avisos_detras.push_back(aviso);
    }

    /// Si ese motivo ya es de muchas cosas, un solo aviso de todas, que lleva a la lista.
    fn junto(&self, aviso: &Aviso) -> Option<Aviso> {
        let suyos = self.por_leer.iter().rev().filter(|p| {
            p.texto == aviso.texto && p.lleva == aviso.lleva && p.de != Sujeto::LaApp && !p.resuelto
        });
        let suyos: Vec<&str> = suyos.map(|p| p.detalle.as_str()).collect();
        (suyos.len() >= MUCHAS && aviso.tono != Tono::Mal(Sujeto::LaApp)).then(|| Aviso {
            texto: aviso.texto.clone(),
            detalle: nombradas(suyos.iter().copied(), suyos.len()),
            tono: Tono::Mal(Sujeto::LaApp),
            hasta: None,
            lleva: Some(Lleva::Errores),
        })
    }

    fn apuntar_error(&mut self, aviso: &Aviso) {
        let Tono::Mal(de) = &aviso.tono else { return };
        let mut nuevo = PorLeer::nuevo(aviso, de.clone(), crate::consultor::ahora());
        // De una misma cosa, una fila: con lo último que ha pasado y lo de antes.
        let mismo = |p: &PorLeer| (p.es(aviso) && !p.de.es_otro(de)) || p.de.es_el_mismo(de);
        if let Some(p) = self
            .por_leer
            .iter()
            .position(mismo)
            .and_then(|i| self.por_leer.remove(i))
        {
            nuevo.veces += p.veces;
            nuevo.antes = p.antes;
            nuevo.antes.retain(|t| *t != nuevo.texto);
            if p.texto != nuevo.texto {
                nuevo.antes.push(p.texto);
            }
        }
        nuevo.mirar(self);
        if self.por_leer.len() == GUARDADOS {
            self.por_leer.pop_front();
        }
        self.por_leer.push_back(nuevo);
    }

    /// Retira el aviso que se ve y enseña el que esperaba, si hay. Detrás del último sale cuántos no han
    /// cabido.
    pub fn pasar_aviso(&mut self) {
        if self.aviso.as_ref().is_some_and(es_el_resumen) {
            self.sin_salir = 0;
        }
        // El que esperaba puede hablar de algo que ya se ha arreglado.
        let ya = |a: &Aviso| self.por_leer.iter().any(|p| p.es(a) && p.resuelto);
        self.avisos_detras.retain(|a| !ya(a));
        self.aviso = self.avisos_detras.pop_front();
        self.aviso_sujeto = false;
        if self.aviso.is_none() && self.sin_salir > 0 {
            let n = self.sin_salir;
            self.aviso = Some(Aviso {
                texto: if n == 1 {
                    t!("Hay otro error que no has visto").to_owned()
                } else {
                    tf!("Hay otros {n} errores que no has visto")
                },
                detalle: String::new(),
                tono: Tono::Mal(Sujeto::LaApp),
                // Se queda hasta que se abra o se cierre.
                hasta: Some(f64::INFINITY),
                lleva: Some(Lleva::Errores),
            });
        }
    }

    /// La persona cierra el aviso que se ve: si era un error, ya lo ha leído.
    pub fn cerrar_aviso(&mut self) {
        if let Some(a) = &self.aviso {
            // El de muchas las cuenta a todas, menos al de la propia app, que va aparte.
            let de_todas = a.lleva == Some(Lleva::Errores);
            let contado = |p: &PorLeer| p.texto == a.texto && p.de != Sujeto::LaApp;
            self.por_leer
                .retain(|p| !p.es(a) && !(de_todas && contado(p)));
        }
        self.pasar_aviso();
    }

    /// ¿Queda alguno por leer, sin contar lo que ya se ha arreglado?
    pub fn hay_errores(&self) -> bool {
        self.por_leer.iter().any(|p| !p.resuelto)
    }

    /// Cuántos hay por leer, sin contar los que se están enseñando, los que esperan su turno ni los de algo que ya se
    /// ha arreglado.
    pub fn errores_por_leer(&self) -> usize {
        let a_la_vista = |p: &&PorLeer| {
            self.aviso
                .iter()
                .chain(&self.avisos_detras)
                .any(|a| p.es(a))
        };
        self.por_leer
            .iter()
            .filter(|p| !p.resuelto && !a_la_vista(p))
            .count()
    }

    /// Abre la lista de los errores por leer. Lo que se enseña ya no está por leer.
    pub fn ver_errores(&mut self) {
        let lista: Vec<PorLeer> = self.por_leer.drain(..).rev().collect();
        self.sin_salir = 0;
        self.avisos_detras.retain(|a| !a.tono.malo());
        if self.aviso.as_ref().is_some_and(|a| a.tono.malo()) {
            self.pasar_aviso();
        }
        self.abrir(Dialogo::Errores(por_motivo(lista)));
        repasar(self);
    }
}

#[cfg(test)]
mod pruebas;

#[cfg(test)]
mod tests {
    use super::*;

    fn fallar(s: &mut State, cuantos: usize) {
        for i in 0..cuantos {
            let de = Sujeto::Llamado(format!("Obra {i}"));
            // Cada uno por lo suyo: los del mismo motivo van juntos.
            s.avisar(Tono::Mal(de), format!("No se ha podido mover: {i}"));
        }
    }

    /// Los que se ven uno detrás de otro y, al final, el que lleva a la lista.
    fn vistos(s: &mut State) -> Vec<Aviso> {
        std::iter::from_fn(|| {
            let a = s.aviso.clone()?;
            s.pasar_aviso();
            Some(a)
        })
        .collect()
    }

    #[test]
    fn los_errores_que_no_caben_se_agrupan_y_se_pueden_abrir() {
        let mut s = State::default();
        fallar(&mut s, 12);
        s.avisar(Tono::Bien, "Listo");
        let salen = vistos(&mut s);
        assert_eq!(
            salen.len(),
            6,
            "el que se ve, los cuatro que esperan y el resumen"
        );
        let resumen = salen.last().expect("resumen");
        assert_eq!(resumen.lleva, Some(Lleva::Errores));
        assert!(resumen.texto.contains("otros 7"), "{}", resumen.texto);
        // Nadie los ha cerrado: se han ido solos y siguen por leer los doce.
        s.ver_errores();
        let Some(Dialogo::Errores(lista)) = &s.dialogo else {
            panic!("no se abre la lista");
        };
        let nombres: Vec<&str> = lista.iter().map(|p| p.detalle.as_str()).collect();
        assert_eq!(nombres.len(), 12);
        assert_eq!((nombres[0], nombres[11]), ("Obra 11", "Obra 0"));
        assert!(s.por_leer.is_empty());
    }

    /// Con el puntero encima no se va; al apartarlo queda un momento para volver.
    #[test]
    fn un_aviso_que_se_esta_mirando_no_se_va() {
        use crate::runtime::{contar_aviso, sujetar_aviso};
        let mut s = State::default();
        s.avisar_con_vuelta("3 archivos en la Papelera", String::new());
        contar_aviso(&mut s, 0.0, true, false);
        assert!(!sujetar_aviso(&mut s, 1.0), "aún le queda");
        for t in [4.5, 6.0, 7.5, 60.0] {
            sujetar_aviso(&mut s, t);
            assert!(!contar_aviso(&mut s, t, true, false), "a los {t}");
        }
        assert!(!contar_aviso(&mut s, 61.0, true, false));
        assert!(contar_aviso(&mut s, 62.5, true, false), "ya nadie lo mira");
        // El que se queda hasta que se cierre, sigue así.
        fallar(&mut s, 1);
        s.aviso.as_mut().expect("uno").hasta = Some(f64::INFINITY);
        assert!(!sujetar_aviso(&mut s, 100.0));
    }

    #[test]
    fn un_error_cerrado_a_mano_esta_leido_y_uno_que_se_va_solo_no() {
        let mut s = State::default();
        fallar(&mut s, 2);
        s.cerrar_aviso();
        crate::runtime::contar_aviso(&mut s, 0.0, true, false);
        crate::runtime::contar_aviso(&mut s, 1_000.0, true, false);
        assert!(s.aviso.is_none());
        let quedan: Vec<&str> = s.por_leer.iter().map(|p| p.detalle.as_str()).collect();
        assert_eq!(quedan, ["Obra 1"]);
    }

    #[test]
    fn el_resumen_deja_pasar_a_uno_nuevo_y_no_caduca() {
        let mut s = State::default();
        fallar(&mut s, 7);
        while s.aviso.as_ref().is_some_and(|a| a.lleva.is_none()) {
            s.pasar_aviso();
        }
        assert!(!crate::runtime::contar_aviso(&mut s, 1e9, true, false));
        s.avisar(Tono::Mal(Sujeto::LaApp), "Otra cosa");
        assert_eq!(
            s.aviso.as_ref().map(|a| a.texto.as_str()),
            Some("Otra cosa")
        );
        assert_eq!(s.por_leer.len(), 8);
        assert_eq!(s.errores_por_leer(), 7, "el que se está viendo no cuenta");
        s.pasar_aviso();
        let vuelve = s.aviso.as_ref().and_then(|a| a.lleva);
        assert_eq!(vuelve, Some(Lleva::Errores), "el resumen vuelve detrás");
    }

    #[test]
    fn lo_bueno_no_le_quita_el_sitio_a_un_error_y_lo_repetido_se_cuenta() {
        let mut s = State::default();
        fallar(&mut s, 1);
        for i in 0..4 {
            s.avisar(Tono::Bien, format!("Bien {i}"));
        }
        fallar(&mut s, 3);
        let malos = vistos(&mut s).iter().filter(|a| a.tono.malo()).count();
        assert_eq!(malos, 3, "ninguno se ha quedado sin salir");
        assert_eq!(s.por_leer.iter().map(|p| p.veces).max(), Some(2));
    }

    #[test]
    fn un_error_que_dice_donde_se_arregla_lleva_alli() {
        let lleva = |texto: &str| {
            let mut s = State::default();
            s.avisar(Tono::Mal(Sujeto::LaApp), texto);
            s.aviso.and_then(|a| a.lleva)
        };
        assert_eq!(lleva("Se ha llenado el disco"), Some(Lleva::HacerSitio));
        for apostrofo in ['’', '\''] {
            let dice = format!("It doesn{apostrofo}t fit on the disk");
            assert_eq!(lleva(&dice), Some(Lleva::HacerSitio), "{dice}");
        }
        assert_eq!(
            lleva("Falta el antivirus: ponlo en Ajustes"),
            Some(Lleva::Ajustes)
        );
        // Los de macOS no son los de la app.
        assert_eq!(lleva("Dale permiso en Ajustes del Sistema"), None);
        assert_eq!(lleva("No se ha podido mover"), None);
    }

    /// Todo lo que dice la app, en inglés y en chino, lleva a donde lleva en español.
    #[test]
    fn en_los_tres_idiomas_se_ofrece_lo_mismo() {
        /// Ninguna de estas sale en un aviso, o en chino lleva a hacer sitio y en español no llega a decirlo.
        const APARTE: [&str; 8] = [
            "No queda sitio",
            "Como en Ajustes",
            "Lo que haya que cambiar en Ajustes",
            "No cabía en el disco",
            "espacio insuficiente en disco para extraer",
            "hay descargas pausadas esperando espacio",
            "no se ha podido comprimir: puede que no quepa",
            "{motivo}. Tus datos siguen donde estaban",
        ];
        let junto = |s: &str| -> String {
            let lineas = s.lines().map(str::trim).filter(|l| l.starts_with('"'));
            lineas.map(|l| &l[1..l.len() - 1]).collect()
        };
        for po in [
            include_str!("../../undaload-idioma/textos/en.po"),
            include_str!("../../undaload-idioma/textos/zh-Hans.po"),
        ] {
            let (mut leidas, mut otras) = (0, Vec::new());
            for b in po.split("\n\n") {
                let Some((id, dicho)) = b
                    .split_once("msgid ")
                    .and_then(|(_, b)| b.split_once("\nmsgstr "))
                else {
                    continue;
                };
                let (id, dicho) = (junto(id), junto(dicho));
                leidas += 1;
                if a_donde(&id) != a_donde(&dicho) && !APARTE.iter().any(|a| id.starts_with(a)) {
                    otras.push((id, dicho));
                }
            }
            assert!(leidas > 5_000, "se leen mal: {leidas}");
            assert!(otras.is_empty(), "{otras:#?}");
        }
        assert_eq!(
            a_donde("This conversation is full: start another one"),
            None
        );
    }

    /// Lo que solo puede cambiar la persona en macOS lleva justo allí, se lea en el idioma que se lea.
    #[test]
    fn lo_que_manda_a_los_ajustes_del_mac_lleva_a_su_sitio() {
        use crate::sistema::Rincon;
        for idioma in undaload_idioma::Idioma::TODOS {
            undaload_idioma::con(idioma, || {
                for (texto, rincon) in [
                    (
                        t!(
                            "macOS no deja a Undaload apagar el Mac. Se cambia en Ajustes del Sistema, en Privacidad y seguridad, \
             Automatización"
                        ),
                        Rincon::Automatizacion,
                    ),
                    (
                        t!(
                            "Las voces del Mac no responden. Mira que haya alguna en Ajustes del Sistema › Accesibilidad"
                        ),
                        Rincon::Voces,
                    ),
                    (
                        t!(
                            "Este Mac no puede comprobar quién eres: ponle una contraseña en Ajustes del Sistema"
                        ),
                        Rincon::Contrasena,
                    ),
                    (
                        t!("El Firewall de macOS está bloqueando todas las \
             conexiones entrantes. Cámbialo en Ajustes del Sistema › Red › Firewall."),
                        Rincon::Cortafuegos,
                    ),
                    (
                        t!(
                            "Mira que el cortafuegos de macOS deje entrar conexiones a Undaload, y que la \
                        tele no esté en una wifi de invitados."
                        ),
                        Rincon::Cortafuegos,
                    ),
                    (
                        t!(
                            "El certificado del servidor no vale para la fecha que tiene este Mac. Si está mal, corrígela en Ajustes del Sistema › General › Fecha y hora"
                        ),
                        Rincon::Fecha,
                    ),
                    (
                        t!(
                            "macOS no deja leerla. Para mirarla, da a Undaload «Acceso total al disco» en Ajustes del Sistema"
                        ),
                        Rincon::TodoElDisco,
                    ),
                    (*crate::estreno::SIN_RED, Rincon::RedLocal),
                    (*crate::estreno::SIN_CARPETA, Rincon::Carpetas),
                ] {
                    let dicho = undaload_idioma::texto(texto);
                    assert_eq!(a_donde(dicho), Some(Lleva::DelMac(rincon)), "{dicho}");
                }
                let listo = undaload_idioma::texto(t!(
                    "Listo. Apple no conoce este programa: si macOS no lo abre, ve a Ajustes del Sistema › \
                 Privacidad y seguridad y pulsa «Abrir igualmente»"
                ));
                assert_eq!(Rincon::del_que_habla(listo), Some(Rincon::AbrirIgualmente));
            });
        }
        // Lo que se arregla en los Ajustes de Undaload sigue llevando a ellos.
        assert_eq!(
            a_donde("Cámbialo en Ajustes, en «Voces»"),
            Some(Lleva::Ajustes)
        );
    }
}
