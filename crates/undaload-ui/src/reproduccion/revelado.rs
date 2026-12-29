//! Cómo se ve la imagen de una obra: su forma, su luz y su color. Se recuerda con ella; de serie, como viene.

use undaload_reproductor::{Mejora, Orden, Rayas, Revelado};

use super::cine::Panel;
use super::{Fase, Viendo};
use crate::state::State;

textos! { /// Formas a las que se puede estirar o recortar. Sin número, la suya.
pub const FORMAS: [(&str, Option<f32>); 6] = [
    (t!("La suya"), None),
    ("4:3", Some(4.0 / 3.0)),
    ("16:9", Some(16.0 / 9.0)),
    (t!("1,85"), Some(1.85)),
    (t!("2,39"), Some(2.39)),
    ("1:1", Some(1.0)),
]; }

textos! { /// Lo que se hace con las rayas, con su nombre.
pub const RAYAS: [(Rayas, &str); 3] = [
    (Rayas::Solas, t!("Si las trae")),
    (Rayas::Quitar, t!("Siempre")),
    (Rayas::Dejar, t!("Nunca")),
]; }

textos! { /// Cómo se agranda lo pequeño, con su nombre.
pub const MEJORAS: [(Mejora, &str); 3] = [
    (Mejora::Ninguna, t!("No")),
    (Mejora::Pelicula, t!("Película")),
    (Mejora::Dibujos, t!("Dibujos")),
]; }

/// Un valor de la imagen que se sube y se baja.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Punto {
    Brillo,
    Contraste,
    Saturacion,
    Gamma,
    Tono,
}

impl Punto {
    /// Todos, en el orden en que se enseñan.
    pub const TODOS: [Self; 5] = [
        Self::Brillo,
        Self::Contraste,
        Self::Gamma,
        Self::Saturacion,
        Self::Tono,
    ];

    /// Cómo se llama.
    pub fn nombre(self) -> &'static str {
        match self {
            Self::Brillo => t!("Luz"),
            Self::Contraste => t!("Contraste"),
            Self::Gamma => t!("Sombras"),
            Self::Saturacion => t!("Color"),
            Self::Tono => t!("Tono"),
        }
    }

    /// Lo que vale.
    pub fn de(self, r: &Revelado) -> i8 {
        match self {
            Self::Brillo => r.brillo,
            Self::Contraste => r.contraste,
            Self::Saturacion => r.saturacion,
            Self::Gamma => r.gamma,
            Self::Tono => r.tono,
        }
    }

    fn en(self, r: &mut Revelado) -> &mut i8 {
        match self {
            Self::Brillo => &mut r.brillo,
            Self::Contraste => &mut r.contraste,
            Self::Saturacion => &mut r.saturacion,
            Self::Gamma => &mut r.gamma,
            Self::Tono => &mut r.tono,
        }
    }
}

/// Cómo se ve lo de ahora.
pub fn actual(s: &State) -> Revelado {
    super::como::de_la_obra(s).imagen.unwrap_or_default()
}

/// Cambia algo de la imagen y lo aplica ya. Con `fijo` se recuerda.
pub fn cambiar(s: &mut State, fijo: bool, cambio: impl FnOnce(&mut Revelado)) {
    let antes = actual(s);
    let mut ahora = antes.clone();
    cambio(&mut ahora);
    let Some(v) = s.viendo.as_ref().filter(|v| v.enviable()) else {
        return;
    };
    let obra = v.obra.clone();
    if ahora != antes {
        v.ordenar(Orden::Revelar(ahora.clone()));
        // Mientras se arrastra solo se ve: se guarda al soltarlo.
        let suya = (ahora != Revelado::default()).then_some(ahora.clone());
        s.como_se_ve.entry(obra).or_default().imagen = suya;
    }
    if fijo {
        super::como::guardar(s);
    }
}

/// Sube o baja un valor. Cerca del cero se queda en él: es lo que casi siempre se busca.
pub fn poner(s: &mut State, p: Punto, valor: f32, fijo: bool) {
    let valor = if valor.abs() < 2.5 {
        0
    } else {
        valor.round().clamp(-100.0, 100.0) as i8
    };
    cambiar(s, fijo, |r| *p.en(r) = valor);
}

/// Un cuarto de vuelta más.
pub fn girar(s: &mut State) {
    cambiar(s, true, |r| r.giro = (r.giro + 1) % 4);
    let giro = u32::from(actual(s).giro) * 90;
    decir(s, tf!("Girada {giro}°"));
}

/// Llena la ventana, o vuelve a verse entera.
pub fn alternar_llenar(s: &mut State) {
    cambiar(s, true, |r| r.llenar = !r.llenar);
    let llena = actual(s).llenar;
    decir(
        s,
        if llena {
            t!("Llena la pantalla")
        } else {
            t!("Se ve entera")
        }
        .to_owned(),
    );
}

/// Que la imagen de ese vídeo la saque el procesador. Vale desde la próxima vez que se abra, y ya si se está viendo.
pub fn sin_chip(s: &mut State, id: &str, ruta: &std::path::Path) {
    let obra = crate::continuar::identificar(ruta).obra(id);
    if s.viendo
        .as_ref()
        .is_some_and(|v| v.obra == obra && v.enviable())
    {
        return cambiar(s, true, |r| r.sin_chip = true);
    }
    let como = s.como_se_ve.entry(obra.clone()).or_default();
    como.imagen.get_or_insert_default().sin_chip = true;
    super::como::guardar_la_de(s, &obra);
}

/// Todo como viene.
pub fn como_viene(s: &mut State) {
    cambiar(s, true, |r| *r = Revelado::default());
}

fn decir(s: &mut State, que: String) {
    if let Some(v) = &mut s.viendo {
        v.decir(que);
    }
}

/// Abre el panel, o lo cierra.
pub fn alternar_panel(s: &mut State) {
    if s.cine.panel == Some(Panel::Imagen) {
        s.cine.panel = None;
    } else if s
        .viendo
        .as_ref()
        .is_some_and(|v| v.fase == Fase::Abierto && v.enviable() && !v.en_la_tele())
    {
        s.cine.recoger();
        s.cine.panel = Some(Panel::Imagen);
    }
}

/// Quita las franjas negras que van dentro de la propia imagen. Se miran en lo que se ve ahora.
pub fn quitar_franjas(s: &mut State) {
    if actual(s).recorte.is_some() {
        cambiar(s, true, |r| r.recorte = None);
        decir(s, t!("Con sus franjas").to_owned());
        return;
    }
    let forma = s.viendo.as_ref().and_then(|v| {
        let cuadro = v.reproductor.as_ref()?.cuadro()?;
        let proporcion = v.proporcion?;
        let ancho = 480_u32;
        let alto = (f64::from(ancho) / proporcion).round() as u32;
        let imagen = cuadro.reducir(Some(proporcion), ancho, alto.clamp(16, 2_000))?;
        sin_franjas(&imagen.rgb, imagen.ancho as usize, imagen.alto as usize)
    });
    match forma {
        Some(Hallado::Forma(forma)) => {
            cambiar(s, true, |r| r.recorte = Some(forma));
            decir(s, t!("Sin las franjas negras").to_owned());
        }
        Some(Hallado::Ninguna) => decir(s, t!("No tiene franjas negras").to_owned()),
        Some(Hallado::Oscura) | None => decir(
            s,
            t!("Está muy oscuro para verlas: prueba en una escena con luz").to_owned(),
        ),
    }
}

/// Lo que se ve de las franjas en una imagen.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Hallado {
    /// Lo que queda sin ellas, ancho entre alto.
    Forma(f32),
    Ninguna,
    /// No se distinguen de la propia imagen.
    Oscura,
}

/// Una fila o una columna es de una franja si no hay en ella nada que se vea.
fn sin_franjas(rgb: &[u8], ancho: usize, alto: usize) -> Option<Hallado> {
    const NEGRO: u8 = 24;
    /// Menos que esto no es una franja: es un borde sucio.
    const MINIMA: f32 = 0.02;
    if rgb.len() < ancho * alto * 3 || ancho < 16 || alto < 16 {
        return None;
    }
    let negro = |x: usize, y: usize| {
        let i = (y * ancho + x) * 3;
        rgb[i..i + 3].iter().all(|c| *c <= NEGRO)
    };
    // Un punto suelto es ruido de la compresión.
    let fila = |y: usize| (0..ancho).filter(|x| !negro(*x, y)).count() <= ancho / 100;
    let columna = |x: usize| (0..alto).filter(|y| !negro(x, *y)).count() <= alto / 100;
    let arriba = (0..alto).take_while(|y| fila(*y)).count();
    if arriba > alto * 2 / 5 {
        return Some(Hallado::Oscura);
    }
    let abajo = (0..alto).rev().take_while(|y| fila(*y)).count();
    let izquierda = (0..ancho).take_while(|x| columna(*x)).count();
    let derecha = (0..ancho).rev().take_while(|x| columna(*x)).count();
    // El recorte va centrado: lo que manda es la más estrecha de cada pareja.
    let (de_alto, de_ancho) = (arriba.min(abajo), izquierda.min(derecha));
    let parte = |n: usize, de: usize| n as f32 / de as f32;
    if parte(de_alto, alto) < MINIMA && parte(de_ancho, ancho) < MINIMA {
        return Some(Hallado::Ninguna);
    }
    let queda = [ancho - de_ancho * 2, alto - de_alto * 2];
    if queda.iter().any(|q| *q < 16) || queda[1] < alto / 3 || queda[0] < ancho / 3 {
        return Some(Hallado::Oscura);
    }
    Some(Hallado::Forma(queda[0] as f32 / queda[1] as f32))
}

impl Viendo {
    /// La imagen ya se ha abierto: se ve como se dejó la última vez.
    pub(super) fn revelar_lo_de_siempre(&mut self, como: &super::Como) {
        if let Some(r) = como.imagen.clone().filter(|_| !self.revelada) {
            self.ordenar(Orden::Revelar(r));
        }
        self.revelada = true;
    }
}

/// Pone o quita las voces claras o lo de noche. Vale para todo lo que se vea.
pub fn alternar_voces(s: &mut State, cual: Voz) {
    let mut voces = s.preferencias.cine.voces;
    let (puesta, nombre) = match cual {
        Voz::Claras => {
            voces.claras = !voces.claras;
            (voces.claras, t!("Voces más claras"))
        }
        Voz::Noche => {
            voces.noche = !voces.noche;
            (voces.noche, t!("Volumen parejo, para la noche"))
        }
    };
    crate::runtime::preferir(s, |p| p.cine.voces = voces);
    if let Some(v) = &mut s.viendo {
        v.ordenar(Orden::Voces(voces));
        v.decir(if puesta {
            nombre.to_owned()
        } else {
            tf!("Quitado: {}", crate::formato::minuscula(nombre))
        });
    }
}

/// Lo que se le puede hacer al sonido.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Voz {
    Claras,
    Noche,
}

/// El sonido sale como está en el archivo, o deja de hacerlo.
pub fn alternar_sin_tocar(s: &mut State) {
    let si = !s.preferencias.cine.sin_tocar;
    crate::runtime::preferir(s, |p| p.cine.sin_tocar = si);
    if let Some(v) = &mut s.viendo {
        v.ordenar(Orden::SinTocar(si));
        v.decir(if si {
            t!("Sonido sin tocar: el volumen lo pone tu amplificador")
        } else {
            t!("El sonido lo abre el Mac")
        });
    }
    super::encadenar::al_relevo(s, Orden::SinTocar(si));
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use undaload_reproductor::Tipo;

    use super::*;

    fn imagen(ancho: usize, alto: usize, luz: impl Fn(usize, usize) -> u8) -> Vec<u8> {
        (0..alto)
            .flat_map(|y| (0..ancho).map(move |x| (x, y)))
            .flat_map(|(x, y)| [luz(x, y); 3])
            .collect()
    }

    #[test]
    fn las_franjas_se_miden_y_la_noche_no_se_confunde_con_ellas() {
        // Una película en 2,4 dentro de un 16:9.
        let cine = imagen(
            480,
            270,
            |_, y| if (35..235).contains(&y) { 120 } else { 6 },
        );
        assert_eq!(sin_franjas(&cine, 480, 270), Some(Hallado::Forma(2.4)));
        // Una serie antigua con franjas a los lados.
        let tele = imagen(480, 270, |x, _| if (60..420).contains(&x) { 90 } else { 0 });
        assert_eq!(
            sin_franjas(&tele, 480, 270),
            Some(Hallado::Forma(360.0 / 270.0))
        );
        let entera = imagen(480, 270, |x, _| (x % 200) as u8 + 40);
        assert_eq!(sin_franjas(&entera, 480, 270), Some(Hallado::Ninguna));
        let negra = imagen(480, 270, |_, _| 3);
        assert_eq!(sin_franjas(&negra, 480, 270), Some(Hallado::Oscura));
    }

    #[test]
    fn se_recuerda_con_la_obra_y_volver_a_lo_suyo_no_deja_nada() {
        let mut s = State::default();
        let mut v = Viendo::nuevo(7, "aa", 0, Path::new("Sintel.mkv"));
        v.mostrar(20.0, 90.0, 0.5);
        v.pistas = vec![crate::escenas::pista(1, Tipo::Imagen, "", "", true)];
        let ordenes = v.de_prueba();
        let obra = v.obra.clone();
        s.viendo = Some(v);
        poner(&mut s, Punto::Brillo, 14.2, true);
        poner(&mut s, Punto::Tono, 1.4, true);
        assert_eq!((actual(&s).brillo, actual(&s).tono), (14, 0));
        assert_eq!(ordenes.borrow().len(), 1, "lo que no cambia no se pide");
        for _ in 0..4 {
            girar(&mut s);
        }
        assert_eq!(actual(&s).giro, 0);
        como_viene(&mut s);
        assert_eq!(
            ordenes.borrow().last(),
            Some(&Orden::Revelar(Revelado::default()))
        );
        assert_eq!(s.como_se_ve[&obra].imagen, None);
    }
}
