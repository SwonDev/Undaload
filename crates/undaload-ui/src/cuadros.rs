//! Abrir un cuadro cuando ya hay otro. Lo que la persona ha escrito no se pierde porque pulse un atajo, suelte
//! un archivo o le llegue un enlace de otra app: el cuadro en el que está sigue delante, y lo que trae algo
//! suyo espera a que lo cierre.

use rune::TextEdit;

use crate::despedida::Paso;
use crate::enlace::Enlace;
use crate::nombrar::Nombrar;
use crate::programas::Instalacion;
use crate::state::{Dialogo, State, Tono};

fn hay(texto: &TextEdit) -> bool {
    !texto.text.trim().is_empty()
}

/// ¿Ha escrito la persona en alguno? Uno que viene puesto y no se ha tocado, no.
fn tocado<'a>(campos: impl IntoIterator<Item = &'a TextEdit>) -> bool {
    campos.into_iter().any(TextEdit::has_history)
}

/// ¿Lleva algo escrito por la persona? `nombrar`, el nombre que se le está poniendo a lo que se añade. Sin
/// comodín: un cuadro nuevo tiene que decir si se escribe en él.
fn con_algo_escrito(d: &Dialogo, nombrar: Option<&Nombrar>) -> bool {
    match d {
        Dialogo::Anadir { texto, .. } => hay(texto) || nombrar.is_some_and(Nombrar::cambiado),
        Dialogo::Indexador { base, clave, .. } => hay(base) || hay(clave),
        // Los demás pueden venir puestos de la otra vez.
        Dialogo::Proxy(c) => hay(&c.clave) || tocado([&c.servidor, &c.puerto, &c.usuario]),
        Dialogo::Web(c) => hay(&c.direccion) || hay(&c.palabra),
        Dialogo::Canal {
            url,
            contiene,
            excluye,
            suyo: Some(_),
            ..
        } => hay(url) || tocado([contiene, excluye]),
        Dialogo::Canal {
            url,
            contiene,
            excluye,
            ..
        } => hay(url) || hay(contiene) || hay(excluye),
        Dialogo::Seguir { texto, .. }
        | Dialogo::Rastreadores { texto, .. }
        | Dialogo::Comentario { texto, .. }
        | Dialogo::Apunte { texto, .. }
        | Dialogo::Velocidad { texto, .. }
        | Dialogo::OtroEnlace { texto, .. }
        | Dialogo::Ordenes { texto, .. } => hay(texto),
        Dialogo::ListaBloqueo { direccion, .. } | Dialogo::Ed2k { direccion, .. } => hay(direccion),
        Dialogo::ServidorMcp(f) => hay(&f.nombre) || hay(&f.donde) || hay(&f.clave),
        Dialogo::Clave(c) => c.con_algo_escrito(),
        Dialogo::Licencias { filtro, .. } => hay(filtro),
        Dialogo::Cuenta { clave, .. } | Dialogo::ClaveDeComprimido { clave, .. } => hay(clave),
        // El usuario puede venir puesto de otra vez.
        Dialogo::Acceso { usuario, clave, .. } => hay(clave) || tocado([usuario]),
        Dialogo::Comprimir(pedido) => hay(&pedido.clave) || tocado([&pedido.nombre]),
        Dialogo::Compartir(crate::state::Reparto::Elegido { privado, como, .. }) => {
            hay(&como.webs) || privado.as_deref().is_some_and(|r| tocado([r]))
        }
        Dialogo::Nombres { arbol, .. } => arbol.tocado(),
        Dialogo::Juntar { nombre, .. } => tocado([nombre]),
        Dialogo::Biblioteca(cuadro) => cuadro.con_algo_escrito(),
        Dialogo::Regla(b) => hay(&b.texto),
        Dialogo::Extension(c) => tocado([&c.texto]),
        Dialogo::Carpetas(cuadro) => cuadro.con_algo_escrito(),
        Dialogo::Casa(cuadro) => cuadro.con_algo_escrito(),
        // Se está entrando en la otra ventana: quitarlo la cerraría.
        Dialogo::CuentaWeb { ventana, .. } => ventana.is_some(),
        // Se está entrando en el navegador: quitarlo dejaría de esperarlo.
        Dialogo::Compras(crate::compras::Cuadro::Entrar { espera, .. }) => espera.is_some(),
        Dialogo::Compras(crate::compras::Cuadro::Guardar { .. }) => false,
        Dialogo::Estreno
        | Dialogo::DeWindows { .. }
        | Dialogo::LoDelCanal { .. }
        | Dialogo::Totales(_)
        | Dialogo::Hoy(_)
        | Dialogo::PanelDeExtension(_)
        | Dialogo::Noche(_)
        | Dialogo::QueEs(_)
        | Dialogo::Llegar(_)
        | Dialogo::Danado { .. }
        | Dialogo::Compartir(_)
        | Dialogo::Instalar { .. }
        | Dialogo::Cuarentena { .. }
        | Dialogo::Desinstalar { .. }
        | Dialogo::Despedida { .. }
        | Dialogo::Traer(_)
        | Dialogo::Puertos { .. }
        | Dialogo::Asistente { .. }
        | Dialogo::Percance
        | Dialogo::SinGarantias { .. }
        | Dialogo::LoGuardado
        | Dialogo::Ayuda
        | Dialogo::AcercaDe
        | Dialogo::NoCabe { .. }
        | Dialogo::Mudar { .. }
        | Dialogo::Mudado { .. }
        | Dialogo::Conexion
        | Dialogo::Salir
        | Dialogo::Navegador { .. }
        | Dialogo::GuardarCopia { .. }
        | Dialogo::TraerCopia(_)
        | Dialogo::CopiasDeAntes(_)
        | Dialogo::QuitarArchivo { .. }
        | Dialogo::Quitar { .. }
        | Dialogo::QuitarVarias { .. }
        | Dialogo::PorApagar
        | Dialogo::SinVpn(_)
        | Dialogo::Errores(_) => false,
    }
}

/// ¿Trae algo que se perdería si no se enseñara, como un enlace, un archivo o una pregunta de algo en marcha?
/// Lo demás se vuelve a pedir igual que se pidió.
fn trae_algo(d: &Dialogo) -> bool {
    con_algo_escrito(d, None)
        || matches!(
            d,
            Dialogo::Compartir(_)
                | Dialogo::Carpetas(_)
                | Dialogo::Casa(_)
                | Dialogo::Extension(_)
                | Dialogo::Instalar { .. }
                | Dialogo::DeWindows { .. }
                | Dialogo::SinGarantias { .. }
                | Dialogo::TraerCopia(_)
                | Dialogo::Mudado { .. }
                | Dialogo::NoCabe { .. }
                | Dialogo::Noche(_)
                | Dialogo::Percance
                | Dialogo::Salir
                | Dialogo::Errores(_)
                | Dialogo::Biblioteca(
                    crate::biblioteca::acciones::Cuadro::Traer { .. }
                        | crate::biblioteca::acciones::Cuadro::Soltado { .. }
                )
        )
}

impl State {
    /// ¿Hay delante un cuadro con algo escrito?
    pub fn escribiendo(&self) -> bool {
        self.dialogo
            .as_ref()
            .is_some_and(|d| con_algo_escrito(d, self.nombrar.as_ref()))
    }

    /// ¿Se perdería algo al cerrar el cuadro de delante con un clic fuera, sin querer? Lo que se escribe para filtrar una
    /// lista, no.
    pub(crate) fn se_perderia_lo_escrito(&self) -> bool {
        let filtra = matches!(self.dialogo, Some(Dialogo::Licencias { .. }));
        self.escribiendo() && !filtra
    }

    /// Abre un cuadro con el foco donde toca. Si hay otro con algo escrito, ese no se quita.
    pub fn abrir(&mut self, nuevo: Dialogo) {
        if matches!(nuevo, Dialogo::Anadir { .. } | Dialogo::Compartir(_)) {
            crate::runtime::adelantar_motores(self);
        }
        if !self.escribiendo() {
            self.poner(nuevo);
            return;
        }
        let Some(actual) = &self.dialogo else { return };
        self.foco = actual.foco();
        let mismo = std::mem::discriminant(actual) == std::mem::discriminant(&nuevo);
        if let (Dialogo::Anadir { .. }, Dialogo::Anadir { texto, .. }) = (actual, &nuevo)
            && !self.nombrar.as_ref().is_some_and(Nombrar::cambiado)
        {
            let texto = texto.text.clone();
            self.sumar_enlaces(&texto);
        } else if trae_algo(&nuevo) {
            self.avisar(Tono::Bien, t!("Se abrirá en cuanto cierres este cuadro"));
            self.cuadros_detras.push_back(nuevo);
        } else if !mismo {
            self.avisar(
                Tono::Bien,
                t!("Aquí hay algo escrito: termínalo o ciérralo antes"),
            );
        }
    }

    /// Los enlaces de `texto` que aún no están en el cuadro de añadir se ponen debajo de lo escrito.
    fn sumar_enlaces(&mut self, texto: &str) {
        let Some(Dialogo::Anadir { texto: escrito, .. }) = &mut self.dialogo else {
            return;
        };
        let ya = Enlace::varios(&escrito.text);
        let nuevos: Vec<String> = Enlace::varios(texto)
            .iter()
            .filter(|e| !ya.contains(e))
            .map(|e| e.texto().to_owned())
            .collect();
        if nuevos.is_empty() {
            return;
        }
        let junto = format!("{}\n{}", escrito.text.trim_end(), nuevos.join("\n"));
        if Enlace::varios(&junto).len() < ya.len() + nuevos.len() {
            // No caben todos: los nuevos, en otro cuadro.
            self.cuadros_detras.push_back(Dialogo::Anadir {
                texto: TextEdit::new(nuevos.join("\n")),
                carpeta: None,
            });
            self.avisar(Tono::Bien, t!("Se abrirá en cuanto cierres este cuadro"));
            return;
        }
        *escrito = TextEdit::new(junto);
        crate::paginas::al_escribir(self);
    }

    /// Ya no hay ninguno delante: sale el que esperaba. Dice si ha salido alguno.
    pub(crate) fn sacar_el_que_espera(&mut self) -> bool {
        if self.dialogo.is_some() {
            return false;
        }
        let Some(siguiente) = self.cuadros_detras.pop_front() else {
            // Una copia tarda en leerse, y su cuadro va antes.
            if self.copia_leyendose {
                return false;
            }
            let Some(rutas) = self.soltados_detras.pop_front() else {
                return false;
            };
            crate::runtime::recibir_archivos(self, &rutas);
            return true;
        };
        self.poner(siguiente);
        true
    }

    /// Los que hay: el de delante y los que esperan.
    pub(crate) fn cuadros(&self) -> impl Iterator<Item = &Dialogo> {
        self.dialogo.iter().chain(&self.cuadros_detras)
    }

    /// Los mismos, para ponerlos al día.
    pub(crate) fn cuadros_mut(&mut self) -> impl Iterator<Item = &mut Dialogo> {
        self.dialogo.iter_mut().chain(&mut self.cuadros_detras)
    }

    /// Por dónde va lo que se pregunta de esa instalación. Nada si ya no se pregunta.
    pub(crate) fn se_pregunta_si_instalar(&self, descarga: &str) -> Option<&Instalacion> {
        self.cuadros().find_map(|d| match d {
            Dialogo::Instalar { id, paso, .. } if id == descarga => Some(paso),
            _ => None,
        })
    }

    /// Lo que se preguntaba de esa instalación ya no hace falta, esté delante o esperando.
    pub(crate) fn quitar_la_de_instalar(&mut self, descarga: &str) {
        let suyo = |d: &Dialogo| matches!(d, Dialogo::Instalar { id, .. } if id == descarga);
        self.cuadros_detras.retain(|d| !suyo(d));
        if self.dialogo.as_ref().is_some_and(suyo) {
            self.dialogo = None;
        }
    }
}

impl Dialogo {
    /// Dónde va el cursor, para resolverlo sin ratón.
    fn foco(&self) -> Option<&'static str> {
        match self {
            Self::Anadir { .. } => Some("enlace"),
            Self::Biblioteca(cuadro) => Some(cuadro.foco()),
            Self::Regla(_) => Some("guardar-regla"),
            Self::Extension(_) => Some("cancelar"),
            Self::Noche(_) => Some("noche-aceptar"),
            Self::Carpetas(cuadro) => Some(cuadro.foco()),
            Self::Casa(cuadro) => Some(cuadro.foco()),
            Self::Indexador { .. } => Some("indexador-base"),
            Self::Proxy(_) => Some("proxy-servidor"),
            Self::Web(_) => Some("web-direccion"),
            Self::Ordenes { .. } => Some("orden"),
            Self::Canal { .. } => Some("canal-url"),
            Self::Seguir { .. } => Some("seguir-nombre"),
            Self::ServidorMcp(_) => Some("mcp-nombre"),
            Self::Clave(c) if !c.router && c.id.is_none() => Some("clave-donde"),
            Self::Clave(_) => Some("clave-usuario"),
            Self::ListaBloqueo { .. } => Some("bloqueo-direccion"),
            Self::Cuenta { .. } => Some("clave-cuenta"),
            Self::ClaveDeComprimido { .. } => Some("clave-comprimido"),
            Self::Acceso { usuario, .. } if usuario.text.is_empty() => Some("acceso-usuario"),
            Self::Acceso { .. } => Some("acceso-clave"),
            Self::Comprimir(_) => Some("nombre-comprimido"),
            Self::QueEs(_) => Some("que-es-seguir"),
            Self::Danado { .. } => Some("cancelar"),
            Self::CuentaWeb { .. } | Self::Compras(_) => Some("cancelar"),
            Self::Instalar { .. } => None,
            Self::Despedida { paso, .. } => match paso {
                Paso::Mirando | Paso::Lista(_) => Some("cancelar"),
                Paso::DelRouter(_) | Paso::Quitando => None,
                Paso::Hecha(_) => Some("cerrar-del-todo"),
            },
            Self::Puertos { .. } => Some("comprobar-puertos"),
            Self::Ed2k { .. } => Some("servidor-nuevo"),
            Self::Apunte { .. } => Some("apunte"),
            Self::NoCabe { .. }
            | Self::Traer(_)
            // Lo que se deshace mal no se acepta con un Intro suelto.
            | Self::Quitar { .. }
            | Self::QuitarVarias { .. }
            | Self::QuitarArchivo { .. }
            | Self::Desinstalar { .. }
            | Self::Nombres { .. }
            | Self::GuardarCopia { .. }
            | Self::TraerCopia(_)
            | Self::CopiasDeAntes(_)
            | Self::LoGuardado => Some("cancelar"),
            Self::Ayuda
            | Self::AcercaDe
            | Self::Conexion
            | Self::LoDelCanal { .. }
            | Self::Totales(_)
            | Self::PanelDeExtension(_)
            | Self::Hoy(_)
            | Self::Navegador { .. }
            // Lo que se pregunta de un juego no se acepta con un Intro suelto.
            | Self::DeWindows { .. }
            | Self::Llegar(_)
            | Self::Mudado { .. } => Some("cerrar-dialogo"),
            Self::Mudar { .. } => Some("dejar-donde-estan"),
            Self::Salir => Some("seguir-en-la-barra"),
            Self::PorApagar => Some("no-apagar"),
            // Que se vea su dirección no se acepta con un Intro suelto.
            Self::SinVpn(_) => Some("seguir-con-vpn"),
            Self::Compartir(_) => Some("compartir-ya"),
            Self::Rastreadores { .. } => Some("rastreadores"),
            Self::Comentario { .. } => Some("comentario"),
            Self::Velocidad { .. } => Some("velocidad-a-mano"),
            Self::Juntar { .. } => Some("nombre-de-la-carpeta"),
            Self::OtroEnlace { .. } => Some("otro-enlace"),
            Self::Cuarentena { .. } => Some("cerrar-cuarentena"),
            Self::Percance => Some("percance-leido"),
            Self::Estreno => Some("estreno-cerrar"),
            Self::Asistente { .. } => Some("cerrar"),
            Self::Licencias { .. } => Some("filtro-licencias"),
            Self::SinGarantias { repetir: false, .. } => Some("dejarlo"),
            Self::SinGarantias { .. } => Some("analizar-otra-vez"),
            Self::Errores(_) => Some("cerrar-errores"),
        }
    }
}

impl State {
    /// Pone el cuadro delante, haya lo que haya. Desde fuera se usa [`Self::abrir`].
    pub(crate) fn poner(&mut self, dialogo: Dialogo) {
        self.foco = dialogo.foco();
        let anadir = matches!(dialogo, Dialogo::Anadir { .. });
        self.dialogo = Some(dialogo);
        if anadir {
            // Con una dirección ya puesta se mira sin que haya que pedirlo.
            self.pagina = None;
            self.nombrar = None;
            self.largo_enlace = 0;
            self.enlace_entero = false;
            crate::paginas::al_escribir(self);
        }
    }
}
