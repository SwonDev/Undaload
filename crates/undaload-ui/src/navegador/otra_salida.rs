//! Lo que puede hacer la persona cuando una web no la deja entrar por Tor, y empezar de cero. Todo a mano: nada cambia de
//! camino solo, y por su conexión va una página cada vez.

use undaload_navega::dicho::{Aviso as AvisoALaApp, Por};
use undaload_navega::direccion;
use undaload_navega::motor::{Pagina, Sesion};

use super::estado::{Nav, Pestana, Tono, Ventana};

/// La web ha contestado que no a quien llega por Tor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rechazo {
    pub codigo: u16,
    /// La página que ha mandado con el no todavía no ha empezado a verse.
    pub(super) por_llegar: bool,
}

/// Una página que va por la conexión de la persona aunque lo demás vaya por Tor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PorMiConexion {
    #[default]
    No,
    /// Se ha pedido, y la app aún no la ha dejado.
    Pedida(u64),
    Va(u64),
}

impl Pestana {
    /// ¿Va por la conexión de la persona porque lo ha pedido ella?
    pub fn por_mi_conexion(&self) -> bool {
        matches!(self.suya, PorMiConexion::Va(_))
    }

    /// Lo que se abra en ella vuelve a ir por Tor.
    pub(super) fn vuelve_a_tor(&mut self) {
        if self.suya != PorMiConexion::No {
            self.suya = PorMiConexion::No;
            self.pagina = None;
        }
    }

    fn otra_vez(&mut self) {
        let url = self.url().to_owned();
        (self.fallo, self.rechaza) = (None, None);
        self.quiso.clone_from(&url);
        self.por_ir = (!url.is_empty()).then_some(url);
    }
}

impl Nav {
    /// ¿Se pueden cambiar las salidas de lo que se ve? Con Tor sin poder, o en una que ya no va por él, no.
    pub fn puede_cambiar_de_salida(&self, p: &Pestana) -> bool {
        self.por == Por::Tor && !self.relevado() && !p.por_mi_conexion() && !p.en_blanco()
    }

    fn la_de_delante(&mut self, clave: Option<&str>) -> Option<&mut Pestana> {
        self.de_mut(clave).and_then(Ventana::actual_mut)
    }

    /// «Otra salida»: la web verá llegar a la persona desde otro sitio. Se vuelve a pedir en cuanto la app la ha cambiado.
    pub fn pedir_otra_salida(&mut self, clave: Option<&str>) {
        let sitio = self
            .la_de_delante(clave)
            .and_then(|p| direccion::sitio(p.url()));
        if let Some(sitio) = sitio {
            self.decir(&AvisoALaApp::PideOtraSalida(sitio));
        }
    }

    pub(super) fn otra_salida(&mut self, sitio: &str) {
        for v in &mut self.ventanas {
            let mut alguna = false;
            for p in &mut v.pestanas {
                let suyo = direccion::sitio(p.url());
                let es_de_el = suyo.is_some_and(|s| direccion::mismo_sitio(&s, sitio));
                if es_de_el && !p.por_mi_conexion() {
                    p.otra_vez();
                    alguna = true;
                }
            }
            if alguna {
                v.avisar(Tono::Bien, tf!("{sitio} te ve ahora desde otro sitio"));
            }
        }
        self.abrir_lo_pendiente();
    }

    /// «Abrir por mi conexión»: solo esa página, con una sesión nueva y vacía. Si se va a otra web, esa otra va por Tor.
    pub fn pedir_mi_conexion(&mut self, clave: Option<&str>) {
        let numero = self.numero();
        let Some(p) = self.la_de_delante(clave) else {
            return;
        };
        p.suya = PorMiConexion::Pedida(numero);
        self.decir(&AvisoALaApp::PideMiConexion(numero));
    }

    pub(super) fn por_mi_conexion(&mut self, numero: u64) {
        for p in self.ventanas.iter_mut().flat_map(|v| &mut v.pestanas) {
            if p.suya == PorMiConexion::Pedida(numero) {
                p.suya = PorMiConexion::Va(numero);
                p.pagina = None;
                p.otra_vez();
            }
        }
        self.abrir_lo_pendiente();
    }

    /// La misma página, otra vez por Tor.
    pub fn otra_vez_por_tor(&mut self, clave: Option<&str>) {
        if let Some(p) = self.la_de_delante(clave) {
            p.vuelve_a_tor();
            p.otra_vez();
        }
        self.abrir_lo_pendiente();
    }

    /// «Identidad nueva». La hace la app, que es quien tiene los caminos.
    pub fn pedir_identidad_nueva(&self) {
        self.decir(&AvisoALaApp::PideIdentidadNueva);
    }

    /// No queda abierta ninguna página de antes, ni nada de lo que guardaran.
    pub(super) fn identidad_nueva(&mut self) {
        if self.por != Por::Tor {
            return;
        }
        let suyas = self.ventanas.iter().filter(|v| v.guia.is_none());
        let suyas: Vec<(String, Vec<u64>)> = suyas
            .map(|v| (v.clave.clone(), v.pestanas.iter().map(|p| p.id).collect()))
            .collect();
        for (clave, ids) in &suyas {
            for id in ids {
                self.quitar_pestana(Some(clave), *id);
            }
        }
        if let Some(motor) = &self.motor {
            motor.identidad_nueva();
        }
        for (clave, _) in suyas {
            self.otra_pestana(Some(&clave), None);
            if let Some(v) = self.de_mut(Some(&clave)) {
                v.cerradas.clear();
                v.avisar(
                    Tono::Bien,
                    t!("Identidad nueva: las webs no saben que eres quien estaba antes"),
                );
            }
        }
    }

    /// Con qué sesión va una página que ha abierto otra.
    pub(super) fn suya_de(pagina: &Pagina) -> PorMiConexion {
        match pagina.sesion() {
            Some(Sesion::PorMiConexion(n)) => PorMiConexion::Va(n),
            _ => PorMiConexion::No,
        }
    }
}
