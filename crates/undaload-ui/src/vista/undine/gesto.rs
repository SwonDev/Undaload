//! Undine cuando ayuda a encontrar webs. Recién instalada sale una vez en la portada, saluda y ofrece buscar más; y en
//! Fuentes se la ve buscar. Lo que hace en cada punto está en [`super::guion`]; el trabajo, en [`crate::mas_webs`].

pub(crate) use super::guion::Gesto;
use super::guion::Guion;
use super::*;
use crate::mas_webs::Fase;
use rune::{Curve, Easing, Transition};

/// Lo que se ve de la figura: izquierda, arriba, ancho y alto, en sus medidas. Más ancho que ella, por las botellas.
const MARCO: [f32; 4] = [-1.66, -1.02, 3.36, 2.52];
/// Puntos de la rejilla a lo ancho, más o menos: el lado va a medios puntos.
const COLUMNAS: f32 = 150.0;
/// Lo que se deja ver la portada antes de que salga.
const ANTES: f64 = 0.8;
/// Lo que ocupa lo que ofrece, debajo del buscador.
const HUECO: f32 = 112.0;
/// Con menos alto que esto no cabe debajo sin apretar lo demás.
const CABE: f32 = 600.0;
/// Ya se ha contado qué es la app, y falta presentarse.
const PENDIENTE: &str = "encuentro-pendiente";

/// Una vista ha pedido enseñarla: qué hace y a qué ancho.
type Pedida = (Gesto, f32);

pub struct Encuentro {
    /// Lo fija la vista cada vez; si no la pide nadie, se va.
    pide: Cell<Option<Pedida>>,
    puntos: Pixels,
    tiempo: Live<f32>,
    viva: Option<Viva>,
    /// Está en la portada, por primera y única vez.
    en_curso: bool,
    /// Desde cuándo se ve la portada sin nada delante.
    desde: Option<f64>,
    /// Ya se le ha contestado y se está hundiendo: la ola espera a que no quede nada de ella.
    se_va: bool,
    /// Adónde se va después.
    luego: Option<Pantalla>,
    /// Viene de la portada: la primera vez que se la ve aquí, sale del agua.
    sale: bool,
    /// Vueltas que faltan para llevar la lista hasta los temas: hay que esperar a que estén.
    lleva: u8,
}

impl Default for Encuentro {
    fn default() -> Self {
        Self {
            pide: Cell::default(),
            puntos: Pixels::from_rgba(1, 1, vec![0, 0, 0, 255]),
            tiempo: Live::new(0.0),
            viva: None,
            en_curso: false,
            desde: None,
            se_va: false,
            luego: None,
            sale: false,
            lleva: 0,
        }
    }
}

/// Por dónde va el saludo. Cuando cambia hay que volver a montar la pantalla.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Saludo {
    #[default]
    Llega,
    Saluda,
    Dicho,
}

struct Viva {
    u: Undine,
    guion: Guion,
    gesto: Gesto,
    ancho: f32,
    trazo: Trazo,
    cuando: f64,
    saludo: Saludo,
}

impl Viva {
    fn nueva((gesto, ancho): Pedida, sale: bool) -> Self {
        let mut guion = Guion::nuevo(gesto);
        if sale {
            guion = guion.hundida();
        }
        let mut u = Undine {
            manda: Some(aire(&guion)),
            ..Undine::default()
        };
        u.vestir_ya();
        Self {
            u,
            saludo: Saludo::default(),
            guion,
            gesto,
            ancho,
            trazo: rejilla(ancho),
            cuando: f64::MIN,
        }
    }

    fn dibujar(&mut self, puntos: &Pixels) {
        let mut pose = self.u.va.map(|[donde, _]| donde);
        pose[PARPADO] = self.u.parpado;
        self.guion
            .dibujar(&mut self.trazo, &Pose::de(pose), &self.u.momento());
        self.trazo.deshacer_bordes();
        let (ancho, alto, mut suyos) = self.trazo.imagen();
        let queda = self.guion.queda();
        if queda < 1.0 {
            // La última fila no es dibujo.
            let suya = (ancho * (alto - 1) * 4) as usize;
            for punto in suyos[..suya].as_chunks_mut::<4>().0 {
                for v in &mut punto[..2] {
                    *v = (f32::from(*v) * queda) as u8;
                }
            }
        }
        puntos.set(ancho, alto, suyos);
    }

    /// Dice si el saludo ha pasado a otra cosa.
    fn saludar(&mut self) -> bool {
        let ahora = match (self.guion.saludando(), self.guion.saludado()) {
            (_, true) => Saludo::Dicho,
            (true, false) => Saludo::Saluda,
            (false, false) => Saludo::Llega,
        };
        std::mem::replace(&mut self.saludo, ahora) != ahora
    }
}

fn aire(guion: &Guion) -> Aire {
    let (pose, adorno) = guion.toca();
    Aire {
        pose,
        ojos: Ojos::Suyos,
        adorno,
        bota: 0.0,
        tiembla: 0.0,
    }
}

/// Lado de un punto a ese ancho. En medios puntos: en Retina, píxeles enteros.
fn lado(ancho: f32) -> f32 {
    (2.0 * ancho / COLUMNAS).round().max(3.0) / 2.0
}

fn alto(ancho: f32) -> f32 {
    (ancho * MARCO[3] / MARCO[2]).round()
}

fn rejilla(ancho: f32) -> Trazo {
    let lado = lado(ancho);
    Trazo::nuevo(
        (ancho / lado).ceil() as usize,
        (alto(ancho) / lado).ceil() as usize,
        lado * MARCO[2] / ancho,
        [MARCO[0], MARCO[1]],
    )
}

impl Encuentro {
    /// Empieza otra vista: la vuelve a pedir quien la pinte.
    pub(crate) fn otra_vista(&self) {
        self.pide.set(None);
    }

    fn saludo(&self) -> Saludo {
        let suyo = self.viva.as_ref().map(|v| v.saludo);
        suyo.filter(|_| self.en_curso).unwrap_or_default()
    }

    /// ¿Se está presentando? Entonces su nombre va donde «¿Qué buscas?».
    pub(crate) fn saludando(&self) -> bool {
        self.saludo() != Saludo::Llega
    }

    /// Está saliendo en la portada por primera vez.
    pub(crate) fn se_presenta(&self) -> bool {
        self.en_curso
    }

    /// Qué hace, si se la está viendo.
    pub(super) fn haciendo(&self) -> Option<Gesto> {
        self.viva.as_ref().map(|v| v.gesto)
    }

    /// Al llegar a Fuentes, que lo que ha pedido no quede fuera de la vista.
    fn que_se_vea(&mut self) {
        self.lleva = 3;
    }
}

/// Se acaba de abrir por primera vez: en cuanto se cierre la bienvenida, se presenta. A quien ya la usaba no le sale.
pub(crate) fn queda_pendiente(s: &mut State) {
    s.momentos.apuntar_ya(PENDIENTE);
}

/// La persona ha contestado, o sigue con lo suyo: ella se hunde y la portada vuelve a estar como siempre. Dice si estaba.
pub(crate) fn acabar(s: &mut State) -> bool {
    let quieto = s.oceano.quieto.get();
    let e = &mut s.encuentro;
    let estaba = std::mem::take(&mut e.en_curso);
    if estaba {
        e.se_va = !quieto && e.viva.is_some();
    }
    estaba
}

/// Lo mismo, y después a otra pantalla: si fueran a la vez, se la vería en las dos.
pub(crate) fn acabar_e_ir(s: &mut State, adonde: Pantalla) {
    let estaba = acabar(s);
    if s.encuentro.se_va {
        s.encuentro.luego = Some(adonde);
    } else if estaba {
        s.ir_a(adonde);
        s.encuentro.que_se_vea();
    }
}

/// Qué hace ahora. Nadie más lo decide.
fn toca(s: &State) -> Gesto {
    if s.encuentro.se_va {
        return Gesto::Vuelve;
    }
    let m = &s.mas_webs;
    if m.eligiendo {
        return Gesto::Elige;
    }
    let Some(t) = &m.trabajo else {
        return if s.encuentro.saludo() == Saludo::Dicho {
            Gesto::Ofrece
        } else {
            Gesto::Saluda
        };
    };
    let valen = u8::try_from(t.valen.len()).unwrap_or(u8::MAX);
    match t.fase {
        Fase::Buscando if valen == 0 => Gesto::Busca,
        Fase::Buscando => Gesto::Trae(valen),
        Fase::EnPausa => Gesto::Espera,
        _ if valen == 0 => Gesto::Nada,
        Fase::Parado => Gesto::Espera,
        Fase::Acabado | Fase::Puestas(_) => Gesto::Acaba,
    }
}

/// Escape la aparta, sin que haga falta contestar.
pub(crate) fn tecla(s: &mut State, ev: &rune::KeyEvent) -> bool {
    matches!(ev.key, rune::Key::Escape) && acabar(s)
}

/// Se acaba de instalar, y aún no ha salido.
fn falta_presentarse(s: &State) -> bool {
    !s.preferencias.encuentro_visto && s.preferencias.undine && s.momentos.ya(PENDIENTE)
}

/// ¿Le toca salir en la portada? Una vez en la vida, con la bienvenida cerrada, sin nada delante y sin escribir.
fn le_toca(s: &State) -> bool {
    falta_presentarse(s)
        && crate::celebra::cabe(s)
        // Un día grande va antes: ella ya está en ese sitio.
        && !s.celebra.se_ve()
        && s.celebra.ella.is_none()
}

/// Sale, o se va. Dice si hay que volver a montar la pantalla.
fn en_su_momento(s: &mut State, ahora: f64, visible: bool, tx: &mut Tx) -> bool {
    if s.encuentro.en_curso {
        // Escribir, abrir algo o irse a otra parte es seguir con lo de uno.
        return !crate::celebra::cabe(s) && acabar(s);
    }
    if !visible || !le_toca(s) {
        s.encuentro.desde = None;
        return false;
    }
    let desde = *s.encuentro.desde.get_or_insert(ahora);
    let falta = ANTES - (ahora - desde);
    if falta > 0.0 {
        tx.wake_after(std::time::Duration::from_secs_f64(falta));
        return false;
    }
    // Se apunta al empezar: si se cierra a medias, tampoco se repite.
    crate::mas_webs::encuentro_visto(s);
    s.encuentro.en_curso = true;
    true
}

/// Avanza hasta `ahora`. Dice si hay que volver a montar la pantalla.
pub(crate) fn avanzar(s: &mut State, ahora: f64, visible: bool, tx: &mut Tx) -> bool {
    let mut cambia = en_su_momento(s, ahora, visible, tx);
    if !s.encuentro.se_va
        && let Some(adonde) = s.encuentro.luego.take()
    {
        // Si mientras tanto se ha ido a otra parte, ahí se queda.
        if s.pantalla == Pantalla::Buscar {
            s.ir_a(adonde);
            s.encuentro.que_se_vea();
            s.encuentro.sale = true;
        }
        cambia = true;
    }
    if s.encuentro.lleva > 0 {
        s.encuentro.lleva -= 1;
        tx.wake_after(std::time::Duration::ZERO);
        if s.encuentro.lleva == 0 && s.pantalla == Pantalla::Fuentes {
            tx.scroll_into_view_in("lista-fuentes", "mas-webs");
        }
    }
    let quieto = s.oceano.quieto.get();
    let e = &mut s.encuentro;
    let Some(pedida) = e.pide.get() else {
        e.viva = None;
        if std::mem::take(&mut e.se_va) {
            e.luego = None;
        }
        return cambia;
    };
    if !visible {
        return cambia;
    }
    let (gesto, ancho) = pedida;
    let nueva = e.viva.is_none();
    let sale = std::mem::take(&mut e.sale);
    let v = e.viva.get_or_insert_with(|| Viva::nueva(pedida, sale));
    let otra_medida = v.ancho != ancho;
    if otra_medida {
        (v.ancho, v.trazo) = (ancho, rejilla(ancho));
    }
    let dt =
        v.u.antes
            .replace(ahora)
            .map_or(0.0, |antes| (ahora - antes).clamp(0.0, 0.05)) as f32;
    let otro = std::mem::replace(&mut v.gesto, gesto) != gesto;
    if quieto {
        if nueva || otra_medida || otro {
            v.guion.de_golpe(gesto);
            v.u.manda = Some(aire(&v.guion));
            v.u.vestir_ya();
            v.dibujar(&e.puntos);
        }
        let otra = v.saludar();
        return std::mem::take(&mut e.se_va) || otra || cambia;
    }
    let sigue = v.guion.avanzar(dt, gesto);
    v.u.manda = Some(aire(&v.guion));
    v.u.tiempo.set((v.u.tiempo.get() + dt) % VUELTA);
    v.u.vestir(dt);
    v.u.mover(dt);
    v.u.parpadear(dt);
    if nueva || otra_medida || ahora - v.cuando >= DIBUJO {
        v.cuando = ahora;
        v.dibujar(&e.puntos);
        e.tiempo.set(v.u.tiempo.get());
    }
    let ida = v.guion.ida();
    let otra = v.saludar();
    if sigue || ida {
        tx.wake_after(std::time::Duration::ZERO);
    }
    if ida && std::mem::take(&mut e.se_va) {
        if e.luego.is_none() {
            s.ola.renacer();
        }
        return true;
    }
    otra || cambia
}

/// Ella, a `ancho` puntos.
fn figura(s: &State, l: &Lienzo, ancho: f32) -> El {
    let e = &s.encuentro;
    e.pide.set(Some((toca(s), ancho)));
    let lado = lado(ancho);
    let unidad = lado * MARCO[2] / ancho;
    let ajustes = Ajustes::new()
        .live_f32(&e.tiempo)
        .f32(lado)
        .f32(-MARCO[0] / unidad)
        .f32(1.16 / 2.92 * unidad);
    let pieza = el()
        .key("undine-que-busca")
        .size(ancho, alto(ancho))
        .inert()
        .a11y_hidden();
    pintada(l, pieza, &e.puntos, ajustes)
}

/// Entra y se va con un fundido corto; con «Reducir movimiento», está o no está. A ella, si se ha hundido, no le queda nada
/// que fundir.
fn fundida(s: &State, pieza: El) -> El {
    if s.oceano.quieto.get() {
        return pieza.transition(Transition::none());
    }
    pieza.transition(Transition::opacity()).transition_motion(
        Curve::tween(0.20, Easing::EASE_OUT),
        Curve::tween(0.12, Easing::EASE_OUT),
    )
}

/// La ola, si dentro de un momento le va a dejar su sitio: se funde con ella en vez de cortarse. En cualquier otra portada,
/// tal cual.
pub(crate) fn cede(s: &State, ola: El) -> El {
    if s.oceano.quieto.get() || !falta_presentarse(s) {
        return ola;
    }
    ola.transition(Transition::opacity())
        .transition_motion(rune::Anim::INSTANT, Curve::tween(0.24, Easing::EASE_OUT))
}

/// En la portada, en el sitio de la ola: `ancho` y `alto` son los que tenía la ola, y no cambian. Ella sobresale por arriba,
/// si hay sitio.
pub(crate) fn en_la_portada(s: &State, l: &Lienzo, [ancho, alto_suyo]: [f32; 2]) -> Option<El> {
    let e = &s.encuentro;
    if !e.en_curso && !e.se_va {
        // Camino de otra pantalla la ola ya no llega a nacer.
        return e.luego.map(|_| el().size(ancho, alto_suyo));
    }
    let crece = if l.alto < CABE { 1.0 } else { 1.6 };
    let mide = (alto_suyo * crece * MARCO[2] / MARCO[3]).round();
    let figura = el()
        .absolute(((ancho - mide) * 0.5).round(), alto_suyo - alto(mide))
        .size(mide, alto(mide))
        .child(figura(s, l, mide));
    let sitio = el().key("encuentro").size(ancho, alto_suyo).child(figura);
    let sitio = fundida(s, sitio);
    Some(if e.se_va {
        sitio.transition(Transition::none())
    } else {
        sitio
    })
}

/// Lo que ofrece, debajo del buscador: ahí no hay nada recién instalada. En su globo, que detrás van las olas.
pub(crate) fn lo_que_ofrece(s: &State, l: &Lienzo) -> Option<El> {
    let dicho = s.encuentro.saludo() == Saludo::Dicho;
    // Con sitio se guarda desde el principio: al salir las letras no se mueve nada.
    if !s.encuentro.en_curso || (l.alto < CABE && !dicho) {
        return None;
    }
    let globo = dicho.then(|| {
        let dentro = super::super::mas_webs::debajo(s, &l.en_vidrio());
        let caja = el().px(18.0).py(12.0).child(dentro);
        fundida(
            s,
            super::super::piezas::cristal(l, caja).key("globo-del-encuentro"),
        )
    });
    Some(
        rune::col()
            .key("encuentro-ofrece")
            .max_w((l.ancho - 32.0).min(460.0))
            .min_h(if l.alto < CABE { 0.0 } else { HUECO })
            .items_center()
            .children(globo),
    )
}

/// Lo mismo que se añade debajo, arriba: así el buscador se queda donde estaba.
pub(crate) fn contrapeso(s: &State, l: &Lienzo) -> Option<El> {
    (s.encuentro.en_curso && l.alto >= CABE).then(|| el().h(HUECO))
}

/// En Fuentes, encima de lo que se elige y de cómo va. Sin Undine, solo eso.
pub(crate) fn al_lado_de(s: &State, l: &Lienzo, debajo: El) -> El {
    if !s.preferencias.undine {
        return debajo;
    }
    let ancho = if l.compacto { 200.0 } else { 240.0 };
    rune::col()
        .w_full()
        .items_center()
        .gap(8.0)
        .child(figura(s, l, ancho))
        .child(debajo)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::escenas::ESCENAS;
    use rune::{App, Env, Runtime};

    /// La portada de quien acaba de cerrar la bienvenida, o de quien ya la usaba.
    fn portada(recien: bool, quieto: bool) -> Runtime<State> {
        let preparar = ESCENAS.iter().find(|(n, _)| *n == "inicio");
        let mut rt = crate::con_ganchos(App::new(crate::app_spec_aislada()))
            .headless_runtime((1280.0, 800.0), Env::new(true, 1.0));
        rt.set_system_reduced_motion(quieto);
        (preparar.expect("está").1)(&mut rt.state);
        if recien {
            queda_pendiente(&mut rt.state);
        }
        rt
    }

    fn hasta(
        rt: &mut Runtime<State>,
        segundos: f32,
        basta: impl Fn(&Runtime<State>) -> bool,
    ) -> bool {
        (0..(segundos * 60.0) as usize).any(|_| {
            rt.frame(1.0 / 60.0);
            basta(rt)
        })
    }

    fn se_ve(rt: &Runtime<State>, clave: &str) -> bool {
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some(clave))
    }

    fn buscador(rt: &Runtime<State>) -> [f32; 4] {
        let elementos = rt.elements();
        let suyo = elementos
            .iter()
            .find(|e| e.key.as_deref() == Some("caja-portada"));
        suyo.expect("está").rect
    }

    #[test]
    fn recien_instalada_se_presenta_una_vez_y_no_mueve_el_buscador() {
        for quieto in [false, true] {
            let mut rt = portada(true, quieto);
            rt.frame(1.0 / 60.0);
            let antes = buscador(&rt);
            assert!(hasta(&mut rt, 5.0, |rt| rt.state.encuentro.saludando()));
            assert!(
                hasta(&mut rt, 6.0, |rt| se_ve(rt, "mas-webs-si")),
                "no ofrece"
            );
            let ahora = buscador(&rt);
            assert!(
                (0..4).all(|i| (antes[i] - ahora[i]).abs() < 1.5),
                "{antes:?} {ahora:?}"
            );
            assert!(
                rt.state.preferencias.encuentro_visto,
                "se apunta al empezar"
            );
            // Con cuántas viene lo dice la copia, no la frase.
            let dice = format!("Vengo con {} fuentes.", crate::mas_webs::cuantas(&rt.state));
            let elementos = rt.elements();
            assert!(
                elementos.iter().any(|e| e.text.as_deref() == Some(&*dice)),
                "{dice}"
            );
            rt.click("mas-webs-no");
            assert!(hasta(&mut rt, 1.0, |rt| !se_ve(rt, "mas-webs-si")));
            assert!(
                !hasta(&mut rt, 3.0, |rt| rt.state.encuentro.en_curso),
                "vuelve sola"
            );
        }
    }

    /// Lo que hay en la pantalla: qué es, dónde está, qué dice y cuánto se ve.
    fn lo_que_hay(rt: &Runtime<State>) -> Vec<String> {
        let elementos = rt.elements();
        let quietos = elementos.iter().filter(|e| !e.exiting);
        quietos
            .map(|e| format!("{} {:?} {:?} {:.2}", e.path, e.rect, e.text, e.opacity))
            .collect()
    }

    #[test]
    fn al_irse_la_portada_queda_identica() {
        for quieto in [false, true] {
            // La de quien ya la usaba, y la de quien acaba de despedirse de ella.
            let mut siempre = portada(false, quieto);
            let mut rt = portada(true, quieto);
            assert!(hasta(&mut rt, 8.0, |rt| se_ve(rt, "mas-webs-no")));
            rt.click("mas-webs-no");
            for rt in [&mut siempre, &mut rt] {
                hasta(rt, 4.0, |_| false);
            }
            assert_eq!(lo_que_hay(&rt), lo_que_hay(&siempre), "quieto: {quieto}");
            assert!(rt.state.encuentro.viva.is_none(), "sigue gastando");
            // Lo tiene el campo de dentro, y su clave no dice de quién es: la ruta, sí.
            let cursor = |rt: &Runtime<State>| {
                let elementos = rt.elements();
                elementos.iter().find(|e| e.focused).map(|e| e.path.clone())
            };
            let suyo = cursor(&siempre).expect("alguien lo tiene");
            assert!(suyo.contains("/consulta"), "{suyo}");
            assert_eq!(cursor(&rt), Some(suyo), "el botón se lo queda");
        }
    }

    /// Se hunde y, cuando ya no está, nace la ola: en ningún fotograma se ven las dos.
    #[test]
    fn la_ola_espera_a_que_se_hunda() {
        let mut rt = portada(true, false);
        assert!(hasta(&mut rt, 8.0, |rt| se_ve(rt, "mas-webs-no")));
        rt.click("mas-webs-no");
        let ola = |rt: &Runtime<State>| {
            let elementos = rt.elements();
            elementos
                .iter()
                .any(|e| e.key.as_deref().is_some_and(|k| k.starts_with("ola-viva")))
        };
        let mut tarda = 0;
        while !ola(&rt) {
            rt.frame(1.0 / 60.0);
            tarda += 1;
            assert!(tarda < 36, "se alarga");
            assert!(!(ola(&rt) && se_ve(&rt, "undine-que-busca")), "a la vez");
        }
        assert!(tarda > 12, "se va de golpe: {tarda}");
        assert!(!hasta(&mut rt, 1.0, |rt| se_ve(rt, "undine-que-busca")));
    }

    /// Donde el dibujo está listo se la ve nacer, y donde no, sale entera: nunca falta.
    #[test]
    fn despues_nace_la_ola_y_acaba_entera() {
        for lista in [true, false] {
            let mut rt = portada(true, false);
            if lista {
                rt.set_shader_status(&crate::vista::ola::OLA, rune::ShaderStatus::Ready);
            }
            assert!(hasta(&mut rt, 8.0, |rt| se_ve(rt, "mas-webs-no")));
            assert!(!rt.state.ola.naciendo(), "aún no ha pasado nada");
            rt.click("mas-webs-no");
            assert!(hasta(&mut rt, 0.6, |rt| {
                !rt.state.encuentro.se_va && !se_ve(rt, "undine-que-busca")
            }));
            assert_eq!(rt.state.ola.naciendo(), lista);
            hasta(&mut rt, 1.5, |_| false);
            assert!(!rt.state.ola.naciendo(), "lista: {lista}");
        }
    }

    /// Cómo se va, con la ola viva, que en `undaload-headless` está quieta: los fotogramas seguidos, en RGBA, a lo que diga
    /// `UNDALOAD_TIRAS` (un archivo o una tubería). `UNDALOAD_ANCHO`, para el estrecho.
    #[test]
    #[ignore = "escribe los fotogramas donde diga UNDALOAD_TIRAS"]
    fn fotogramas_de_la_salida() {
        use rune::tooling::{HeadlessStepper, HeadlessStepperConfig};
        use std::io::Write as _;
        let salida = std::env::var("UNDALOAD_TIRAS").expect("UNDALOAD_TIRAS");
        let ancho =
            std::env::var("UNDALOAD_ANCHO").map_or(1280.0, |n| n.parse().expect("un número"));
        let ajustes = HeadlessStepperConfig::default()
            .size(ancho, if ancho < 600.0 { 780.0 } else { 800.0 })
            .scale(2.0)
            .fps(60.0)
            .scene("encuentro")
            .gpu_timestamps(false);
        let mut visor = HeadlessStepper::new(crate::app_aislada(), ajustes).expect("visor");
        visor.update(|s, _| s.tema = crate::theme::Tema::Oscuro);
        for spec in crate::vista::sombreadores() {
            visor
                .runtime_mut()
                .set_shader_status(spec, rune::ShaderStatus::Ready);
        }
        visor.step_frames(330).expect("hasta que ofrece");
        let mut salida = std::fs::File::create(salida).expect("se abre");
        for n in 0..160 {
            if n == 25 {
                visor.update(|s, _| crate::mas_webs::ahora_no(s));
            }
            let (f, _) = visor.step_and_read_rgba().expect("fotograma");
            salida.write_all(&f.bytes).expect("se escribe");
        }
    }

    /// Hacia Fuentes, lo mismo: primero se hunde, y allí vuelve a salir. Nunca hay dos.
    #[test]
    fn a_fuentes_va_por_debajo_del_agua() {
        let cuantas = |rt: &Runtime<State>| {
            let elementos = rt.elements();
            let suyas = elementos.iter().filter_map(|e| e.key.as_deref());
            suyas.filter(|k| *k == "undine-que-busca").count()
        };
        let mut rt = portada(true, false);
        assert!(hasta(&mut rt, 8.0, |rt| se_ve(rt, "mas-webs-si")));
        rt.click("mas-webs-si");
        for n in 0..60 {
            rt.frame(1.0 / 60.0);
            assert!(cuantas(&rt) < 2, "dos en el {n}");
        }
        assert_eq!(rt.state.pantalla, Pantalla::Fuentes);
        assert_eq!(cuantas(&rt), 1);
        // Si a medias se va a otra parte, ahí se queda.
        let mut rt = portada(true, false);
        assert!(hasta(&mut rt, 8.0, |rt| se_ve(rt, "mas-webs-si")));
        rt.click("mas-webs-si");
        hasta(&mut rt, 0.1, |_| false);
        rt.update(|s, _| s.ir_a(Pantalla::Descargas));
        hasta(&mut rt, 1.0, |_| false);
        assert_eq!(rt.state.pantalla, Pantalla::Descargas);
    }

    /// Con «Reducir movimiento» sale ya fuera del agua, y el dibujo no cambia mientras espera.
    #[test]
    fn sin_movimiento_no_se_mueve() {
        let mut rt = portada(true, true);
        assert!(hasta(&mut rt, 3.0, |rt| rt.state.encuentro.viva.is_some()));
        hasta(&mut rt, 0.1, |_| false);
        let ahora = |rt: &Runtime<State>| {
            let v = rt.state.encuentro.viva.as_ref().expect("está");
            (v.trazo.imagen(), rt.state.encuentro.tiempo.get())
        };
        let antes = ahora(&rt);
        hasta(&mut rt, 2.0, |_| false);
        assert!(antes == ahora(&rt));
    }

    #[test]
    fn a_quien_ya_la_usaba_no_le_sale() {
        let mut rt = portada(false, false);
        assert!(!hasta(&mut rt, 3.0, |rt| rt.state.encuentro.en_curso));
        let mut rt = portada(true, false);
        rt.state.preferencias.undine = false;
        assert!(
            !hasta(&mut rt, 3.0, |rt| rt.state.encuentro.en_curso),
            "sin Undine"
        );
    }

    #[test]
    fn si_dice_que_si_lleva_a_los_temas() {
        let mut rt = portada(true, false);
        assert!(hasta(&mut rt, 8.0, |rt| se_ve(rt, "mas-webs-si")));
        rt.click("mas-webs-si");
        assert!(hasta(&mut rt, 1.0, |rt| se_ve(rt, "mas-webs-buscar")));
        assert_eq!(rt.state.pantalla, Pantalla::Fuentes);
        assert!(se_ve(&rt, "undine-que-busca"));
    }

    #[test]
    fn escribir_o_escape_la_apartan_y_no_vuelve() {
        for escribe in [true, false] {
            let mut rt = portada(true, false);
            assert!(hasta(&mut rt, 3.0, |rt| rt.state.encuentro.en_curso));
            if escribe {
                rt.update(|s, _| s.consulta = rune::TextEdit::new("faro"));
            } else {
                rt.key(rune::KeyEvent {
                    key: rune::Key::Escape,
                    mods: rune::Mods::default(),
                });
            }
            assert!(hasta(&mut rt, 0.5, |rt| !rt.state.encuentro.en_curso));
            rt.update(|s, _| s.consulta = rune::TextEdit::new(""));
            assert!(!hasta(&mut rt, 3.0, |rt| rt.state.encuentro.en_curso));
        }
    }
}
