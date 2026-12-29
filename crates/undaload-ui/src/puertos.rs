//! El diagnóstico de la conexión, contado para una persona: qué pasa y qué puede hacer.

use undaload_engines::amule::{Id, Kad};
use undaload_engines::manager::{
    Causa, CausaEd2k, EstadoEd2k, InformeIdAlta, Mudanza, RED_FILTRADA, Reserva,
};
use undaload_engines::puertos::{Diagnostico, Permiso, Problema, Protocolo};

use crate::state::{Delante, GuiaPuertos, Llegan, Partes, Puertos, ReglaPuerto};

impl Delante {
    fn de(problema: Option<&Problema>) -> Option<Self> {
        match problema? {
            Problema::DobleNat => Some(Self::OtroRouter),
            Problema::Cgnat => Some(Self::IpCompartida),
            Problema::SinRouter => Some(Self::SinRouter),
            Problema::PorOtroLado => Some(Self::PorOtroLado),
            Problema::SinPermiso => Some(Self::SinPermiso),
            _ => None,
        }
    }

    /// La causa y quién la arregla. Sin esto el modelo dice que no se puede y no por qué.
    fn para_modelo(self) -> &'static str {
        match self {
            Self::OtroRouter => {
                "Hay dos routers seguidos, el del operador y el suyo: hay que poner el del operador en modo puente o \
                 abrir los puertos también en él."
            }
            Self::IpCompartida => {
                "Su operador comparte una misma IP entre varios clientes (CG-NAT): tiene que pedirle una IP pública \
                 propia, o usar una VPN con redirección de puertos."
            }
            Self::SinRouter => {
                "No se encuentra el router: puede que este Mac no esté conectado a la red."
            }
            Self::PorOtroLado => {
                "Se sale por una VPN o un proxy, y al router de casa no se le pide nada: enseñaría la dirección que se \
                 tapa. El puerto lo abre la VPN: pregúntale qué número le da la suya y ponlo con ajuste, \
                 puerto_de_escucha. Muchas no dan ninguno: entonces no llegan, y se puede descargar igual."
            }
            Self::SinPermiso => {
                "macOS no deja a Undaload usar la red local, y sin eso no se puede hablar con el router. Las descargas siguen, \
                 más despacio. Se cambia en Ajustes del Sistema, en Privacidad y seguridad, Red local: díselo."
            }
        }
    }
}

impl Puertos {
    /// Lo que se le cuenta al modelo, todo en palabras de la app: el router no escribe en ellas.
    pub(crate) fn para_modelo(&self) -> String {
        if self.filtrada {
            format!("{RED_FILTRADA}.")
        } else if self.falta_permiso.is_some() {
            "No llegan conexiones: falta permitir «amuled» en el Firewall de macOS.".to_owned()
        } else if self.cortafuegos {
            "No llegan conexiones: el Firewall de macOS las bloquea todas. Se quita en Ajustes del Sistema, en Red, \
             Firewall: abre ese panel y díselo."
                .to_owned()
        } else if let Some(mudanza) = self.mudanza.as_ref().filter(|_| !self.bien) {
            let datos = self.guia.as_ref().map(|g| format!(" {}.", g.resumen()));
            format!(
                "No llegan conexiones desde fuera. {} {}{}",
                contar_mudanza(mudanza),
                que_hacer(&mudanza.causa),
                datos.unwrap_or_default()
            )
        } else if self.partes.ocupado.is_some() && !self.bien {
            "No llegan conexiones desde fuera: en el router, el puerto de este Mac ya está cogido por otra regla. \
             Abrirlo a mano no sirve; hay que usar otro, y eso lo hace la app al abrir los puertos."
                .to_owned()
        } else if let Some(guia) = &self.guia {
            format!(
                "No llegan conexiones desde fuera y hay que abrir puertos en el \
                 router. {}.",
                guia.resumen()
            )
        } else if self.bien {
            "Llegan conexiones desde fuera.".to_owned()
        } else {
            let porque = self.delante.map_or("", Delante::para_modelo);
            format!(
                "No llegan conexiones desde fuera y abrir puertos en el router no lo arregla. {porque}"
            )
        }
    }
}

/// Si llegan, y si no, por qué se cree: quien comprueba desde fuera es el servidor de eD2k.
pub fn como_han_quedado(p: &Puertos) -> (bool, String) {
    let guia = p.guia.as_ref().filter(|_| !p.bien);
    let Some(guia) = guia else {
        return (p.bien, p.texto.clone());
    };
    let dice = if guia
        .reglas
        .iter()
        .any(|r| r.para != undaload_idioma::texto(t!("Torrents")))
    {
        let mac = guia
            .mac
            .map_or_else(|| t!("este Mac").to_owned(), |ip| ip.to_string());
        tf!("Todavía no llegan. Revisa que las reglas vayan a {mac} y estén guardadas.")
    } else {
        t!("Con eD2k apagado no hay forma de comprobarlo desde aquí. Si las reglas están guardadas, los torrents ya las \
         usan.")
            .to_owned()
    };
    (false, dice)
}

/// Los torrents van por una VPN o un proxy: al router no se le ha pedido nada.
pub(crate) fn por_otro_lado() -> Puertos {
    let problema = Some(Problema::PorOtroLado);
    explicar(
        &Diagnostico {
            problema,
            ..Diagnostico::default()
        },
        &[],
    )
}

/// «42011 TCP y UDP», si todos llevan el mismo número.
fn con_su_numero(pedidos: &[(u16, Protocolo)]) -> Option<String> {
    let (numero, _) = pedidos.first()?;
    let nombres: Vec<_> = pedidos.iter().map(|(_, p)| p.nombre()).collect();
    pedidos
        .iter()
        .all(|(n, _)| n == numero)
        .then(|| format!("{numero} {}", nombres.join(t!(" y "))))
}

fn ya_te_encuentran() -> &'static str {
    t!(" Ya te pueden encontrar desde fuera.")
}

/// Explica el resultado de pedir `pedidos` al router.
pub fn explicar(d: &Diagnostico, pedidos: &[(u16, Protocolo)]) -> Puertos {
    let lista = pedidos
        .iter()
        .map(|(n, p)| format!("{n} {}", p.nombre()))
        .collect::<Vec<_>>()
        .join(t!(" y "));
    // Con CG-NAT, doble router o sin router, abrirlos a mano en este no arregla nada.
    let guia = matches!(
        d.problema,
        Some(
            Problema::RouterNoAdmite | Problema::Rechazado(_) | Problema::Ocupado { consta: false }
        )
    )
    .then(|| GuiaPuertos {
        router: d.ip_router,
        mac: d.ip_local,
        reglas: pedidos
            .iter()
            .map(|(puerto, protocolo)| ReglaPuerto {
                puerto: *puerto,
                protocolo: *protocolo,
                para: t!("Torrents"),
            })
            .collect(),
        reserva: None,
    });
    if pedidos.is_empty() && d.problema != Some(Problema::PorOtroLado) {
        return Puertos {
            bien: false,
            texto: t!("Los torrents todavía no han arrancado; prueba en unos segundos.").to_owned(),
            guia: None,
            falta_permiso: None,
            id_alta: None,
            mudanza: None,
            filtrada: false,
            cortafuegos: d.problema == Some(Problema::CortafuegosMac),
            delante: Delante::de(d.problema.as_ref()),
            partes: Partes::default(),
        };
    }
    let texto = match &d.problema {
        // Abiertos en el router, pero algo más allá impide que lleguen.
        Some(Problema::Cgnat) => t!(
            "Tu operador reparte una misma dirección entre varios clientes (lo llama CG-NAT), así que nadie puede llegar a tu Mac desde fuera. Pídele una IP pública para ti: suele ser gratis. También vale una VPN que abra puertos. Mientras, las descargas funcionan igual, algo más lentas."
        )
        .to_owned(),
        Some(Problema::DobleNat) => tf!(
            "Hay dos routers seguidos: el del operador y el tuyo. Pon el del operador en modo puente \
             (que solo deje pasar) o abre también en él {lista}."
        ),
        Some(Problema::SinRouter) => {
            t!("No se encuentra el router. ¿Está este Mac conectado a la red?").to_owned()
        }
        Some(Problema::PorOtroLado) => t!(
            "Con una VPN o un proxy elegidos, no se abre nada en tu router: enseñaría la dirección que quieres tapar. Si \
             tu VPN te da un puerto, ponlo en «Puerto de escucha»."
        )
        .to_owned(),
        Some(Problema::SinPermiso) => (*crate::estreno::SIN_RED).to_owned(),
        Some(Problema::RouterNoAdmite) => {
            t!("Tu router no deja que las apps abran puertos. Ábrelos a \
             mano: son unos minutos y solo hay que hacerlo una vez.")
            .to_owned()
        }
        Some(Problema::Ocupado { consta: true }) => tf!(
            "En tu router, otro aparato de la casa ya usa {lista}, y no se le quita. Este Mac puede usar otro puerto."
        ),
        Some(Problema::Ocupado { consta: false }) => tf!(
            "Tu router no abre {lista} porque ya hay una regla para eso, y no dice de quién. Si no la pusiste tú para \
             este Mac, usa otro puerto."
        ),
        Some(Problema::Rechazado(motivo)) => {
            undaload_sistema::diario::anotar("router", motivo);
            t!("El router no aceptó abrir los puertos. Puedes abrirlos a mano: son unos minutos y solo \
             hay que hacerlo una vez.")
                .to_owned()
        }
        Some(Problema::CortafuegosMac) => t!("El Firewall de macOS está bloqueando todas las \
             conexiones entrantes. Cámbialo en Ajustes del Sistema › Red › Firewall.")
        .to_owned(),
        None => {
            let como = d
                .metodo
                .map_or_else(String::new, |m| tf!(" con {}", m.nombre()));
            if d.ip_externa.is_some() {
                let suyos = con_su_numero(pedidos).unwrap_or(lista);
                tf!("Los torrents ya están abiertos en el router{como}: {suyos}.")
                    + ya_te_encuentran()
            } else {
                // Sin saber la dirección pública no se puede descartar un CG-NAT.
                tf!(
                    "El router dice que abrió {lista}{como}, pero no con qué dirección sale a Internet, \
                     así que no puedo asegurar que lleguen desde fuera."
                )
            }
        }
    };
    let abiertos = d.problema.is_none() && !d.abiertos.is_empty();
    let bien = abiertos && d.ip_externa.is_some();
    let partes = Partes {
        torrents: match (bien, abiertos || d.problema == Some(Problema::PorOtroLado)) {
            (true, _) => Llegan::Si,
            (false, true) => Llegan::NoConsta,
            (false, false) => Llegan::No,
        },
        ed2k: None,
        ocupado: matches!(d.problema, Some(Problema::Ocupado { .. })).then(|| pedidos[0].0),
    };
    Puertos {
        bien,
        texto,
        guia,
        falta_permiso: None,
        id_alta: None,
        mudanza: None,
        filtrada: false,
        cortafuegos: d.problema == Some(Problema::CortafuegosMac),
        delante: Delante::de(d.problema.as_ref()),
        partes,
    }
}

/// Lo que se nota, en una línea. Por qué, en [`contar_mudanza`].
pub fn titular(causa: &Causa) -> &'static str {
    match causa {
        Causa::OtraRed { en_casa: true } => t!("En esta red de la casa puedes ir más lento"),
        Causa::OtraRed { en_casa: false } => t!("En esta red puedes ir más lento"),
        Causa::OtraConexion { .. } => t!("Por esta conexión puedes ir más lento"),
        Causa::OtraDireccion { .. } => {
            t!("Tu Mac ha cambiado de dirección, y puedes ir más lento")
        }
    }
}

/// Por qué han dejado de llegar unos puertos que ya estaban abiertos.
pub fn contar_mudanza(m: &Mudanza) -> String {
    let ahora = m.ahora;
    let Some(antes) = m.antes else {
        return tf!(
            "Los puertos estaban abiertos y han dejado de llegar: seguramente este Mac ha cambiado de \
             dirección. Ahora tiene la {ahora}."
        );
    };
    match &m.causa {
        Causa::OtraRed { en_casa: true } => tf!(
            "Este Mac se ha conectado por otra red de la casa, que suele ser la de un repetidor, y ahí \
             los puertos no llegan: el router los manda a la {antes} y ahora tiene la {ahora}."
        ),
        Causa::OtraRed { en_casa: false } => {
            t!("Este Mac está en otra red, y los puertos que abriste no \
             llegan hasta aquí. Si estás en casa, suele ser la de un repetidor.")
            .to_owned()
        }
        Causa::OtraConexion {
            antes: por,
            ahora: sale,
        } => tf!(
            "Este Mac sale ahora por «{sale}» y tiene la {ahora}. Los puertos siguen apuntando a la \
             {antes}, la que tenía por «{por}»."
        ),
        Causa::OtraDireccion { .. } => tf!(
            "Los puertos siguen apuntando a la {antes}, la dirección que tenía este Mac, y ahora tiene la \
             {ahora}."
        ),
    }
}

/// Lo que puede hacer la persona.
pub fn que_hacer(causa: &Causa) -> String {
    match causa {
        Causa::OtraRed { .. } => t!(
            "Vuelve a la red principal de tu casa y deja encendida en ella «Acceder \
             automáticamente a esta red»; en la otra, apágala."
        )
        .to_owned(),
        Causa::OtraConexion { antes, .. } => tf!(
            "Vuelve a «{antes}», o cambia esas reglas del router a la dirección de ahora y resérvasela."
        ),
        Causa::OtraDireccion {
            intruso: Some(otro),
        } => tf!(
            "Hay otro aparato en casa que también reparte direcciones: el de la {otro}. Apaga su «servidor \
             DHCP» y deja solo el del router."
        ),
        Causa::OtraDireccion { intruso: None } => {
            t!("En el router, reserva para este Mac la dirección a la \
             que apuntan las reglas: suele estar en «DHCP» o «Red local».")
            .to_owned()
        }
    }
}

/// Añade lo que se sabe de la dirección de este Mac.
pub fn con_direccion(p: &mut Puertos, mudanza: Option<Mudanza>, reserva: Option<Reserva>) {
    if p.bien || p.cortafuegos {
        return;
    }
    match &mudanza {
        // Lo que se dijera de este router da igual: hay que volver al otro.
        Some(m) if !matches!(m.causa, Causa::OtraDireccion { .. }) => {
            p.guia = None;
            p.texto = format!("{} {}", contar_mudanza(m), que_hacer(&m.causa));
        }
        _ => {
            // Si abrir puertos a mano no sirve de nada, a qué dirección vayan tampoco.
            let Some(guia) = &mut p.guia else { return };
            guia.reserva = reserva;
            if let Some(m) = &mudanza {
                p.texto.push(' ');
                p.texto.push_str(&contar_mudanza(m));
            }
        }
    }
    p.mudanza = mudanza;
}

/// El router no abre los puertos solo, pero los que abrió la persona llegaban y nada ha cambiado: no es un fallo.
pub fn ya_llegaban(p: &mut Puertos) {
    if p.guia.is_none() || p.mudanza.is_some() {
        return;
    }
    p.bien = true;
    (p.partes.torrents, p.partes.ocupado) = (Llegan::Si, None);
    p.texto = t!(
        "Los que abriste a mano en el router llegaban la última vez, y este Mac sigue con la misma dirección."
    )
    .to_owned();
}

/// Lo que hay que añadir de eD2k cuando no consta que se llegue, detrás de cómo están los torrents. Que otros no llegan ya
/// lo dice el cuadro.
fn lo_que_falta_de_ed2k(p: &Puertos, es_de_otra: bool) -> &'static str {
    if es_de_otra {
        return t!(" El puerto de eD2k ya está cogido por otra regla del router.");
    }
    if p.delante == Some(Delante::PorOtroLado) {
        return t!(" En eD2k otros todavía no pueden llegar a ti.");
    }
    if p.cortafuegos || p.delante.is_some() {
        // Lo que se acaba de decir vale para los dos.
        return "";
    }
    match (p.partes.ed2k, p.partes.torrents) {
        (Some(Llegan::No), Llegan::No) => t!(" Falta también el puerto de eD2k."),
        (Some(Llegan::No), _) => t!(" Falta el puerto de eD2k."),
        _ => t!(" El puerto de eD2k está sin comprobar."),
    }
}

/// eD2k ha cambiado por su cuenta: el pie y su cuadro lo dicen ya, sin esperar a la próxima comprobación.
pub fn cambia_ed2k(p: &mut Puertos, e: EstadoEd2k) {
    // Aquí ya se explica qué le pasa, y salir de ahí lo cuenta entero la comprobación.
    if p.filtrada || p.falta_permiso.is_some() {
        return;
    }
    let ahora = match (e.puertos, e.id) {
        (None, _) => {
            (p.partes.ed2k, p.id_alta) = (None, None);
            return;
        }
        (_, Some(Id::Alta)) => Llegan::Si,
        (_, Some(Id::Baja)) => Llegan::No,
        (_, None) if e.causa == Some(CausaEd2k::SinRed) => Llegan::NoConsta,
        // Está entrando: aún no se sabe nada nuevo.
        (_, None) => return,
    };
    if p.partes.ed2k == Some(ahora) {
        return;
    }
    // Fuera lo que se dijera de él, que ya no vale.
    let hasta = match p.partes.ed2k {
        None => Some(p.texto.len()),
        Some(Llegan::Si) => p
            .texto
            .find(t!(" eD2k tiene ID alta: otros pueden llegar a ti."))
            .or(Some(0)),
        Some(_) => [false, true].into_iter().find_map(|es_de_otra| {
            let dicho = lo_que_falta_de_ed2k(p, es_de_otra);
            p.texto.strip_suffix(dicho).map(str::len)
        }),
    };
    p.texto.truncate(hasta.unwrap_or(p.texto.len()));
    if ahora == Llegan::Si {
        if p.partes.torrents == Llegan::Si {
            // Lo que faltaba era suyo.
            (p.bien, p.guia, p.partes.ocupado) = (true, None, None);
        }
        con_ed2k(p, InformeIdAlta::con_id_alta(e.kad));
    } else {
        (p.partes.ed2k, p.bien) = (Some(ahora), false);
        p.id_alta = (ahora == Llegan::No).then_some(false);
        p.texto.push_str(lo_que_falta_de_ed2k(p, false));
    }
    p.texto = p.texto.trim_start().to_owned();
}

/// Añade lo que se sabe de eD2k. Que un servidor dé ID alta demuestra que se llega desde fuera, lo
/// abriera quien lo abriera.
pub fn con_ed2k(p: &mut Puertos, informe: InformeIdAlta) {
    if informe.filtrada {
        // Lo que se dijera de los puertos no arregla nada de esto.
        p.bien = false;
        p.guia = None;
        p.filtrada = true;
        p.texto = format!("{RED_FILTRADA}.");
        return;
    }
    p.id_alta = (informe.alta || informe.baja).then_some(informe.alta);
    let sin_permiso = informe.permiso != Permiso::Concedido;
    p.partes.ed2k = Some(match p.id_alta {
        Some(true) => Llegan::Si,
        Some(false) => Llegan::No,
        None if sin_permiso => Llegan::No,
        None => Llegan::NoConsta,
    });
    if informe.alta {
        if p.guia.is_some() {
            // El router no los abre solo, pero quien puso a mano los de eD2k pudo poner también estos.
            (p.partes.torrents, p.partes.ocupado) = (Llegan::NoConsta, None);
            // Sigue la guía de los torrents: la ID alta no dice nada de sus puertos.
            t!("eD2k tiene ID alta (otros pueden llegar a ti): sus puertos están abiertos en el router. Los de los torrents no se \
             pueden comprobar desde aquí; si también los has abierto, ya se usan.")
                .clone_into(&mut p.texto);
            p.bien = true;
        } else {
            p.texto
                .push_str(t!(" eD2k tiene ID alta: otros pueden llegar a ti."));
        }
        p.texto.push_str(match informe.kad {
            Some(Kad::Cortafuegos) => {
                t!(" A Kad, la otra red de eD2k, todavía no llega nadie: tarda unos minutos en comprobarlo, y necesita también los puertos UDP.")
            }
            Some(Kad::Conectando) => t!(" La red Kad se está conectando."),
            Some(Kad::Desconectado) => t!(" La red Kad no está conectada; lo vuelve a intentar solo."),
            Some(Kad::Abierto) | None => "",
        });
        return;
    }
    if sin_permiso {
        // Primero esto: hasta entonces no se sabe si el router está bien, y quizá lo esté.
        p.bien = false;
        p.falta_permiso = Some(informe.permiso);
        p.texto = if informe.permiso == Permiso::Denegado {
            t!("El Firewall de macOS no deja entrar conexiones a «amuled», el eD2k de Undaload. \
             Permítelo en Ajustes del Sistema › Red › Firewall › Opciones; Undaload lo nota y sigue \
             solo.")
        } else {
            t!("macOS espera tu permiso para que te encuentren en eD2k: pulsa Permitir en el aviso de \
             macOS sobre «amuled», que puede estar detrás de otra ventana. Undaload lo nota y sigue solo.")
        }
        .to_owned();
        if p.guia.is_some() {
            p.texto.push_str(t!(
                " Los puertos de los torrents van aparte: tu router pide abrirlos a mano."
            ));
        }
        return;
    }
    let abiertos = std::mem::replace(&mut p.bien, false);
    // Con eD2k sin abrir, «ya te pueden encontrar» parecería lo contrario de lo que sigue.
    if let Some(sin) = p.texto.strip_suffix(ya_te_encuentran()).map(str::len) {
        p.texto.truncate(sin);
    }
    let falta = lo_que_falta_de_ed2k(p, informe.ocupado.is_some());
    p.texto.push_str(falta);
    if let Some(puerto) = informe.otro_amule {
        p.texto.push_str(&tf!(
            " Tu aMule está abierto y ocupa el puerto {puerto}. Ciérralo y vuelve a comprobar: \
             Undaload probará otros puertos, que quizá ya estén abiertos en el router."
        ));
    }
    p.partes.ocupado = p.partes.ocupado.or(informe.ocupado);
    // Los torrents pueden haberse abierto solos y los de eD2k no: entonces la guía es solo de estos.
    if let Some(suya) = &informe.guia
        && p.guia.is_none()
        && abiertos
    {
        p.guia = Some(GuiaPuertos {
            router: suya.ip_router,
            mac: suya.ip_local,
            reglas: Vec::new(),
            reserva: None,
        });
    }
    if let (Some(guia), Some(suya)) = (&mut p.guia, informe.guia) {
        guia.reglas.extend(
            suya.puertos
                .into_iter()
                .map(|(puerto, protocolo)| ReglaPuerto {
                    puerto,
                    protocolo,
                    para: match protocolo {
                        Protocolo::Tcp => "eD2k",
                        Protocolo::Udp => t!("eD2k y Kad"),
                    },
                }),
        );
    }
    con_direccion(p, informe.mudanza, informe.reserva);
}

#[cfg(test)]
mod tests {
    use super::*;

    const PEDIDOS: [(u16, Protocolo); 2] = [(42_000, Protocolo::Tcp), (42_000, Protocolo::Udp)];

    fn con(problema: Option<Problema>) -> Diagnostico {
        Diagnostico {
            ip_local: Some([192, 168, 1, 20].into()),
            ip_router: Some([192, 168, 1, 1].into()),
            ip_externa: problema.is_none().then(|| [203, 0, 113, 9].into()),
            metodo: None,
            abiertos: if problema.is_none() {
                PEDIDOS.to_vec()
            } else {
                Vec::new()
            },
            problema,
        }
    }

    #[test]
    fn cada_problema_dice_que_hacer() {
        let guia = |p| explicar(&con(Some(p)), &PEDIDOS).guia;
        let manual = guia(Problema::RouterNoAdmite).unwrap();
        assert_eq!(manual.router, Some([192, 168, 1, 1].into()));
        for dato in ["192.168.1.20", "42000 TCP", "42000 UDP"] {
            assert!(manual.resumen().contains(dato), "{}", manual.resumen());
        }
        // Con CG-NAT abrir puertos a mano no sirve: no se manda a la persona a perder el tiempo.
        assert!(guia(Problema::Cgnat).is_none());
        assert!(explicar(&con(None), &PEDIDOS).bien);
        assert!(!explicar(&con(Some(Problema::DobleNat)), &PEDIDOS).bien);
    }

    #[test]
    fn sin_permiso_de_macos_no_se_culpa_al_router_y_queda_la_guia_de_torrents() {
        for permiso in [Permiso::Pendiente, Permiso::Denegado] {
            let mut p = explicar(&con(Some(Problema::RouterNoAdmite)), &PEDIDOS);
            let sin_permiso = InformeIdAlta {
                baja: true,
                permiso,
                ..informe(false, Kad::Cortafuegos)
            };
            con_ed2k(&mut p, sin_permiso);
            assert!(p.falta_permiso == Some(permiso) && !p.bien);
            assert!(p.texto.contains("amuled"));
            // La guía sigue, pero solo con lo de los torrents: lo de eD2k aún no se sabe.
            let guia = p.guia.expect("guía");
            assert!(guia.reglas.iter().all(|r| r.para == "Torrents"));
        }
    }

    fn informe(alta: bool, kad: Kad) -> InformeIdAlta {
        InformeIdAlta {
            alta,
            baja: !alta,
            kad: Some(kad),
            otro_amule: None,
            pasos: Vec::new(),
            guia: (!alta).then(|| undaload_engines::manager::Guia {
                ip_router: Some([192, 168, 1, 1].into()),
                ip_local: Some([192, 168, 1, 20].into()),
                puertos: vec![(24_662, Protocolo::Tcp), (24_672, Protocolo::Udp)],
            }),
            permiso: Permiso::Concedido,
            mudanza: None,
            los_abre: false,
            reserva: None,
            filtrada: false,
            ocupado: None,
        }
    }

    #[test]
    fn sin_conexion_no_se_sabe_si_la_id_es_baja() {
        let mut p = explicar(&Diagnostico::default(), &[(1, Protocolo::Tcp)]);
        let mut informe = informe(false, Kad::Desconectado);
        con_ed2k(&mut p, informe.clone());
        assert_eq!(p.id_alta, Some(false));
        informe.baja = false;
        con_ed2k(&mut p, informe);
        assert_eq!(p.id_alta, None);
    }

    #[test]
    fn a_mano_tambien_estan_los_de_ed2k_y_la_id_alta_lo_da_por_bueno() {
        let cerrado = || explicar(&con(Some(Problema::RouterNoAdmite)), &PEDIDOS);
        let mut p = cerrado();
        con_ed2k(&mut p, informe(false, Kad::Cortafuegos));
        assert!(!p.bien);
        let guia = p.guia.clone().unwrap();
        assert_eq!(guia.reglas.len(), 4);
        assert!(guia.resumen().contains("24662 TCP"));
        // El router sigue sin dejarse, pero el servidor ha podido entrar.
        let mut p = cerrado();
        con_ed2k(&mut p, informe(true, Kad::Cortafuegos));
        assert!(p.bien, "{p:?}");
        // De los torrents no consta: su guía sigue a mano y el texto no los da por abiertos.
        assert_eq!(p.guia.as_ref().unwrap().reglas.len(), 2);
        assert!(p.texto.contains("no se pueden comprobar"), "{}", p.texto);
        assert!(p.texto.contains("Kad"), "{}", p.texto);
        // Los torrents se abrieron solos y eD2k no: la guía trae solo lo que falta.
        let mut p = explicar(&con(None), &PEDIDOS);
        con_ed2k(&mut p, informe(false, Kad::Abierto));
        assert_eq!(p.guia.unwrap().reglas.len(), 2);
        // Con CG-NAT la guía no serviría de nada.
        let mut p = explicar(&con(Some(Problema::Cgnat)), &PEDIDOS);
        con_ed2k(&mut p, informe(false, Kad::Abierto));
        assert!(p.guia.is_none());
    }

    /// El pie decía «Conexión completa» con los torrents sin abrir, y «limitada» sin decir de qué.
    #[test]
    fn cada_parte_dice_como_esta() {
        use Llegan::{No, NoConsta, Si};
        let sin_saber = || {
            let mut i = informe(false, Kad::Desconectado);
            i.baja = false;
            i
        };
        let sin_ip = || Diagnostico {
            ip_externa: None,
            ..con(None)
        };
        let no_deja = || con(Some(Problema::RouterNoAdmite));
        let (alta, baja) = (
            || informe(true, Kad::Abierto),
            || informe(false, Kad::Cortafuegos),
        );
        for (router, ed2k, partes, dice) in [
            (con(None), alta(), (Si, Si), "Conexión completa"),
            (
                con(None),
                baja(),
                (Si, No),
                "Torrents, abiertos. eD2k, limitado",
            ),
            (
                con(None),
                sin_saber(),
                (Si, NoConsta),
                "Torrents, abiertos. eD2k, sin comprobar",
            ),
            (
                no_deja(),
                alta(),
                (NoConsta, Si),
                "Torrents, sin comprobar. eD2k, abierto",
            ),
            (
                con(Some(Problema::Cgnat)),
                alta(),
                (No, Si),
                "Torrents, limitados. eD2k, abierto",
            ),
            (no_deja(), baja(), (No, No), "Torrents y eD2k, limitados"),
            (
                no_deja(),
                sin_saber(),
                (No, NoConsta),
                "Torrents, limitados. eD2k, sin comprobar",
            ),
            (
                sin_ip(),
                baja(),
                (NoConsta, No),
                "Torrents, sin comprobar. eD2k, limitado",
            ),
            (
                sin_ip(),
                sin_saber(),
                (NoConsta, NoConsta),
                "Torrents y eD2k, sin comprobar",
            ),
        ] {
            let mut p = explicar(&router, &PEDIDOS);
            con_ed2k(&mut p, ed2k);
            assert_eq!(
                (p.partes.torrents, p.partes.ed2k),
                (partes.0, Some(partes.1))
            );
            let motivo = p.texto.clone();
            let mut s = crate::state::State {
                puertos: Some(p),
                ..Default::default()
            };
            let c = crate::conexion::de(&s);
            assert_eq!(c.texto, dice);
            if partes == (Si, Si) {
                assert_eq!((c.motivo, c.arreglo), (None, None));
            } else {
                assert!(c.causa.contains("Puedes descargar igual"), "{}", c.causa);
                assert_eq!(c.motivo, Some(motivo), "el porqué, a un clic");
                assert!(c.arreglo.is_some(), "{dice}");
            }
            // Con eD2k apagado no se habla de él.
            s.preferencias.ed2k = false;
            let c = crate::conexion::de(&s).texto;
            assert!(!c.contains("eD2k"), "{c}");
        }
        // Si entra gente, los torrents están abiertos lo diga quien lo diga.
        let mut p = explicar(&no_deja(), &PEDIDOS);
        con_ed2k(&mut p, alta());
        let mut s = crate::state::State {
            puertos: Some(p),
            ..Default::default()
        };
        crate::runtime::aplicar(&mut s, crate::runtime::Evento::EntranATorrents);
        assert_eq!(crate::conexion::de(&s).texto, "Conexión completa");
    }

    /// La ID llega minutos después de abrir, o se pierde. El pie lo decía al volver a comprobar, y hasta entonces mentía.
    #[test]
    fn si_ed2k_cambia_solo_el_pie_y_su_motivo_van_con_el() {
        let estado = |id, causa| EstadoEd2k {
            puertos: Some(undaload_engines::manager::PuertosEd2k {
                tcp: 24_662,
                udp: 24_672,
                servidores: 24_665,
            }),
            id,
            kad: Some(Kad::Abierto),
            causa,
        };
        let mut p = explicar(&con(None), &PEDIDOS);
        con_ed2k(&mut p, informe(false, Kad::Cortafuegos));
        let faltaba = p.texto.clone();
        assert!(
            !p.bien && faltaba.ends_with("Falta el puerto de eD2k."),
            "{faltaba}"
        );
        let mut s = crate::state::State {
            puertos: Some(p),
            ..Default::default()
        };
        s.preferencias.ed2k = true;
        let pasa = |s: &mut crate::state::State, e| {
            crate::runtime::aplicar(s, crate::runtime::Evento::CambiaEd2k(e));
            let p = s.puertos.as_ref().expect("siguen");
            (crate::conexion::de(s).texto, p.bien, p.texto.clone())
        };
        // Aún entrando: no se dice nada nuevo.
        let (pie, _, texto) = pasa(&mut s, estado(None, None));
        assert_eq!(
            (pie, &texto),
            ("Torrents, abiertos. eD2k, limitado", &faltaba)
        );
        let (pie, bien, texto) = pasa(&mut s, estado(Some(Id::Alta), None));
        assert!(bien && pie == "Conexión completa", "{pie}");
        assert!(
            texto.ends_with("eD2k tiene ID alta: otros pueden llegar a ti."),
            "{texto}"
        );
        assert!(!texto.contains("Falta"), "{texto}");
        assert!(s.puertos.as_ref().expect("siguen").guia.is_none());
        let (pie, bien, texto) = pasa(&mut s, estado(Some(Id::Baja), None));
        assert!(
            !bien && pie == "Torrents, abiertos. eD2k, limitado",
            "{pie}"
        );
        assert!(texto.ends_with("Falta el puerto de eD2k."), "{texto}");
        assert!(!texto.contains("ID alta"), "{texto}");
        let (pie, _, texto) = pasa(&mut s, estado(None, Some(CausaEd2k::SinRed)));
        assert_eq!(pie, "Torrents, abiertos. eD2k, sin comprobar");
        assert!(
            texto.ends_with("El puerto de eD2k está sin comprobar."),
            "{texto}"
        );
    }

    /// Decía seguidas «Ya te pueden encontrar desde fuera» y «En eD2k otros todavía no pueden llegar a ti».
    #[test]
    fn el_motivo_solo_dice_lo_que_falta_y_de_que_red() {
        let dicho = |problema, ed2k| {
            let mut p = explicar(&con(problema), &PEDIDOS);
            con_ed2k(&mut p, ed2k);
            p.texto
        };
        let baja = || informe(false, Kad::Cortafuegos);
        assert_eq!(
            dicho(None, baja()),
            "Los torrents ya están abiertos en el router: 42000 TCP y UDP. Falta el puerto de eD2k."
        );
        let sin_saber = InformeIdAlta {
            baja: false,
            ..baja()
        };
        assert_eq!(
            dicho(None, sin_saber),
            "Los torrents ya están abiertos en el router: 42000 TCP y UDP. El puerto de eD2k está sin comprobar."
        );
        let entero = dicho(None, informe(true, Kad::Abierto));
        assert!(
            entero.ends_with(
                "Ya te pueden encontrar desde fuera. eD2k tiene ID alta: otros pueden llegar a ti."
            ),
            "{entero}"
        );
        let ninguno = dicho(Some(Problema::RouterNoAdmite), baja());
        assert!(
            ninguno.ends_with("Falta también el puerto de eD2k."),
            "{ninguno}"
        );
        // Lo que impide llegar a los dos se dice una vez.
        for problema in [
            Problema::Cgnat,
            Problema::DobleNat,
            Problema::CortafuegosMac,
        ] {
            let solo = explicar(&con(Some(problema.clone())), &PEDIDOS).texto;
            assert_eq!(dicho(Some(problema), baja()), solo);
        }
        // En los otros idiomas tampoco se contradice.
        for idioma in [
            undaload_idioma::Idioma::Ingles,
            undaload_idioma::Idioma::Chino,
        ] {
            undaload_idioma::con(idioma, || {
                let dice = dicho(None, baja());
                assert!(!dice.contains(ya_te_encuentran()), "{dice}");
                assert!(dice.ends_with(t!(" Falta el puerto de eD2k.")), "{dice}");
            });
        }
    }

    /// Abrir a mano un puerto que ya es de otro no sirve de nada.
    #[test]
    fn si_es_de_otro_aparato_se_ofrece_otro_y_no_abrirlo_a_mano() {
        for consta in [true, false] {
            let mut p = explicar(&con(Some(Problema::Ocupado { consta })), &PEDIDOS);
            assert!(!p.texto.contains("a mano"), "{}", p.texto);
            assert!(p.texto.contains("otro puerto"), "{}", p.texto);
            assert!(p.para_modelo().contains("usar otro"), "{}", p.para_modelo());
            con_ed2k(&mut p, informe(false, Kad::Cortafuegos));
            assert_eq!(p.partes.ocupado, Some(42_000));
            let s = crate::state::State {
                puertos: Some(p),
                ..Default::default()
            };
            let c = crate::conexion::de(&s);
            assert_eq!(c.arreglo, Some(crate::conexion::Arreglo::OtroPuerto));
        }
        // Los torrents abren y el de eD2k es de otro.
        let mut p = explicar(&con(None), &PEDIDOS);
        let suyo = InformeIdAlta {
            guia: None,
            ocupado: Some(24_662),
            ..informe(false, Kad::Cortafuegos)
        };
        con_ed2k(&mut p, suyo);
        assert_eq!(p.partes.ocupado, Some(24_662));
        assert!(
            p.guia.is_none() && p.texto.contains("cogido por otra"),
            "{}",
            p.texto
        );
        // Era la regla que puso la persona para este Mac, y llega: no hay nada que cambiar.
        let mut p = explicar(&con(Some(Problema::Ocupado { consta: false })), &PEDIDOS);
        con_ed2k(&mut p, informe(true, Kad::Abierto));
        assert!(p.bien && p.partes.ocupado.is_none());
    }

    #[test]
    fn sin_ed2k_en_marcha_los_que_ya_llegaban_no_parecen_un_fallo() {
        let mut p = explicar(&con(Some(Problema::RouterNoAdmite)), &PEDIDOS);
        assert!(!p.bien && !p.texto.contains("eD2k"), "{}", p.texto);
        ya_llegaban(&mut p);
        assert!(p.bien && !p.texto.contains("eD2k"), "{}", p.texto);
        assert!(p.texto.contains("a mano"), "{}", p.texto);
        // Lo que no se arregla en el router sigue diciendo por qué.
        let mut p = explicar(&con(Some(Problema::Cgnat)), &PEDIDOS);
        ya_llegaban(&mut p);
        assert!(!p.bien && p.texto.contains("CG-NAT"), "{}", p.texto);
    }

    #[test]
    fn sin_puerto_que_abrir_no_se_dice_que_esta_abierto() {
        assert!(!explicar(&con(None), &[]).bien);
    }

    const ANTES: std::net::Ipv4Addr = std::net::Ipv4Addr::new(192, 168, 1, 23);

    /// El router no abre nada solo y el Mac, que era la .23, es ahora la .20.
    fn con_causa(causa: Causa, reserva: Option<Reserva>) -> Puertos {
        let mut p = explicar(&con(Some(Problema::RouterNoAdmite)), &PEDIDOS);
        let mudanza = Some(Mudanza {
            antes: Some(ANTES),
            ahora: [192, 168, 1, 20].into(),
            causa,
        });
        con_ed2k(
            &mut p,
            InformeIdAlta {
                mudanza,
                reserva,
                ..informe(false, Kad::Cortafuegos)
            },
        );
        p
    }

    fn reserva(ip: std::net::Ipv4Addr) -> Reserva {
        Reserva {
            tarjeta: "00:00:5e:00:53:17".into(),
            ip,
        }
    }

    /// Lo que pasó de verdad: el Mac saltó a la red del repetidor. En el router no había nada que tocar.
    #[test]
    fn por_el_repetidor_se_manda_a_la_red_principal_y_no_al_router() {
        let p = con_causa(Causa::OtraRed { en_casa: true }, None);
        assert!(p.guia.is_none() && !p.bien);
        for parte in ["repetidor", "red principal", "«Acceder automáticamente"] {
            assert!(p.texto.contains(parte), "{}", p.texto);
            assert!(p.para_modelo().contains(parte), "{}", p.para_modelo());
        }
        let mut s = crate::state::State {
            puertos: Some(p),
            ..Default::default()
        };
        let c = crate::conexion::de(&s);
        assert!(c.causa.contains("otra red de la casa"), "{}", c.causa);
        crate::conexion::arreglar(&mut s, c.arreglo.expect("arreglo"));
        assert!(matches!(
            s.dialogo,
            Some(crate::state::Dialogo::Puertos { .. })
        ));
        // Un repetidor que hace de router parece un doble router: no hay que tocar el del operador.
        for (problema, dice) in [
            (Problema::DobleNat, "red principal"),
            (Problema::CortafuegosMac, "Firewall de macOS"),
        ] {
            let mut p = explicar(&con(Some(problema)), &PEDIDOS);
            let informe = InformeIdAlta {
                mudanza: Some(Mudanza {
                    antes: Some(ANTES),
                    ahora: [192, 168, 1, 20].into(),
                    causa: Causa::OtraRed { en_casa: false },
                }),
                guia: None,
                ..informe(false, Kad::Cortafuegos)
            };
            con_ed2k(&mut p, informe);
            assert!(p.texto.contains(dice), "{}", p.texto);
            assert!(!p.texto.contains("modo puente"), "{}", p.texto);
        }
        // Fuera de casa no se afirma que sea un repetidor.
        let fuera = con_causa(Causa::OtraRed { en_casa: false }, None);
        assert!(fuera.texto.contains("Si estás en casa"), "{}", fuera.texto);
    }

    #[test]
    fn en_la_misma_red_se_da_lo_que_hay_que_reservar() {
        let p = con_causa(Causa::OtraDireccion { intruso: None }, Some(reserva(ANTES)));
        assert!(p.texto.contains("apuntando a la 192.168.1.23"));
        let guia = p.guia.expect("guía");
        assert_eq!(
            guia.resumen(),
            "Reservar la dirección 192.168.1.23 para el equipo 00:00:5e:00:53:17"
        );
        let intruso = Causa::OtraDireccion {
            intruso: Some([192, 168, 1, 15].into()),
        };
        assert!(que_hacer(&intruso).contains("el de la 192.168.1.15"));
    }

    /// Un router que no abre puertos: los números, la dirección y la reserva, sin mandar a encender UPnP.
    #[test]
    fn sin_upnp_se_dan_los_puertos_la_direccion_y_la_reserva() {
        let mut p = explicar(&con(Some(Problema::RouterNoAdmite)), &PEDIDOS);
        con_ed2k(
            &mut p,
            InformeIdAlta {
                reserva: Some(reserva([192, 168, 1, 20].into())),
                ..informe(false, Kad::Cortafuegos)
            },
        );
        assert!(!p.texto.contains("UPnP") && p.mudanza.is_none());
        let guia = p.guia.expect("guía");
        assert!(guia.por_recuperar().is_none());
        assert_eq!(
            guia.resumen(),
            "Redirigir a 192.168.1.20, con el mismo puerto fuera y dentro: 42000 TCP, 42000 UDP, \
             24662 TCP, 24672 UDP. Reservar la dirección 192.168.1.20 para el equipo 00:00:5e:00:53:17"
        );
    }

    #[test]
    fn de_un_cambio_se_avisa_una_vez_y_solo_si_la_persona_quiere() {
        use crate::runtime::{Evento, aplicar};
        let p = con_causa(Causa::OtraRed { en_casa: true }, None);
        let mut s = crate::state::State::default();
        s.preferencias.mantener_id_alta = false;
        aplicar(&mut s, Evento::Puertos(p.clone(), false));
        assert!(s.aviso.is_none());
        s.preferencias.mantener_id_alta = true;
        aplicar(&mut s, Evento::Puertos(p.clone(), false));
        let lleva = s.aviso.take().expect("aviso").lleva;
        assert_eq!(lleva, Some(crate::errores::Lleva::Puertos));
        aplicar(&mut s, Evento::Puertos(p.clone(), false));
        assert!(s.aviso.is_none(), "ya se ha dicho");
        // Vuelve a la buena, aunque no se pueda comprobar que lleguen, y otro día salta otra vez.
        let vuelve = explicar(&con(Some(Problema::RouterNoAdmite)), &PEDIDOS);
        aplicar(&mut s, Evento::Puertos(vuelve, false));
        aplicar(&mut s, Evento::Puertos(p, false));
        assert!(s.aviso.is_some());
    }

    #[test]
    fn una_red_que_filtra_no_manda_a_nadie_a_abrir_puertos() {
        let mut p = explicar(
            &Diagnostico {
                problema: Some(Problema::RouterNoAdmite),
                ..Diagnostico::default()
            },
            &[(36_940, Protocolo::Tcp)],
        );
        assert!(p.guia.is_some());
        let filtrada = InformeIdAlta {
            filtrada: true,
            ..informe(false, Kad::Desconectado)
        };
        con_ed2k(&mut p, filtrada);
        assert!(p.guia.is_none() && !p.bien && p.filtrada);
        assert!(p.para_modelo().contains("control parental"));
        let mut s = crate::state::State {
            puertos: Some(p),
            ..Default::default()
        };
        let c = crate::conexion::de(&s);
        assert_eq!(
            (c.texto, c.arreglo),
            ("Red con filtro", Some(crate::conexion::Arreglo::Comprobar))
        );
        s.sin_red = true;
        assert_eq!(crate::conexion::de(&s).texto, "Sin conexión");
    }
}
