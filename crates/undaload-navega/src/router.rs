//! La página del router: reconocer dónde se abren los puertos, qué es cada campo y qué toca hacer.
//!
//! Lo decide esto, sin ningún modelo: los nombres por los que se mueve están en unas listas cerradas y los valores
//! los pone la app. Solo añade, y solo quita lo que la app tiene apuntado que puso ella: lo demás que hay no lo cambia, y
//! no entra en nada más. Lo que no reconoce se lo deja a la persona.

mod palabras;

use std::collections::HashSet;
use std::net::Ipv4Addr;

use serde::{Deserialize, Serialize};

use crate::pagina::Asa;
use palabras::{
    APARATO, APLICA, DE_CAMINO, DE_LA_PERSONA, DE_LA_REGLA, DE_OTRA_COSA, DE_QUE_ES,
    DE_QUIEN_LLAMA, DENTRO, DESTINO, DISPARO, ENCIENDE, FUERA, GUARDA, GUARDA_TODO, LOS_DOS, NUEVA,
    QUE_SE_QUITA, QUITA, QUITARIA_DE_MAS, SE_ENCIENDE, SE_LLAMA, SEGUIR, SI, SI_QUITA, TRADUCIDO,
    comun, llano, tiene,
};

/// Lo que se pone en la página del router, además de lo de todas.
pub const GUION: &str = include_str!("router.js");

/// Quién dice ser su sesión ante el intermediario.
pub const QUIEN: &str = "router";

/// Con qué nombre se quedan las reglas en el router.
const COMO: &str = "Undaload";

/// Un puerto que hay que abrir.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Puerto {
    pub puerto: u16,
    pub tcp: bool,
    pub udp: bool,
}

impl Puerto {
    /// «4662 TCP», «51413 TCP y UDP».
    #[must_use]
    pub fn dicho(&self) -> String {
        let por = match (self.tcp, self.udp) {
            (true, true) => "TCP y UDP",
            (false, true) => "UDP",
            _ => "TCP",
        };
        format!("{} {por}", self.puerto)
    }
}

/// Lo que hay que dejar puesto, y dónde.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Encargo {
    /// El router.
    pub ip: Ipv4Addr,
    /// Otros nombres suyos, por si se manda a uno.
    pub nombres: Vec<String>,
    /// Este Mac.
    pub mac: Ipv4Addr,
    pub puertos: Vec<Puerto>,
    /// La dirección de su tarjeta de red, «a4:83:e7:01:02:03»: hay listas de aparatos que solo dan esa.
    #[serde(default)]
    pub tarjeta: Option<String>,
    /// Reglas que puso la app en ese router y ya sobran: van a una dirección que este Mac ya no tiene, o se deshacen.
    #[serde(default)]
    pub sobran: Vec<Sobra>,
    /// Con qué se reconoce la red de ese router: con otra, la misma dirección es otro aparato.
    #[serde(default)]
    pub red: String,
    /// Cómo se llama este Mac en su lista de aparatos, si la persona ya lo eligió. No sale de este proceso.
    #[serde(skip)]
    pub conocido: Option<String>,
}

/// Una regla que la app tiene apuntada que puso ella, y hay que quitar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sobra {
    pub puerto: Puerto,
    /// Adónde la mandaba.
    pub mac: Ipv4Addr,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Clase {
    #[default]
    Boton,
    Texto,
    Lista,
    Casilla,
    Opcion,
}

/// Lo que cuenta la página de un mando. De lo que lleve escrito, solo si está vacío.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mando {
    pub asa: Asa,
    pub clase: Clase,
    pub nombre: String,
    /// Cómo lo llama lo que tiene al lado o encima.
    pub rotulo: String,
    /// Lo que hay escrito justo delante: «192.168.1.».
    pub pegado: String,
    pub ident: String,
    pub opciones: Vec<String>,
    /// En qué lugar de la lista está ahora.
    pub elegida: usize,
    /// Lo más que admite; cero, lo que sea.
    pub largo: i32,
    pub vacio: bool,
    pub marcado: bool,
    pub apagado: bool,
    /// De qué formulario o cuadro es.
    pub grupo: u32,
    /// En qué fila está; cero si en ninguna.
    pub fila: u32,
    /// Está en un cuadro que tapa la página.
    pub en_cuadro: bool,
}

/// Una regla que ya está en la lista del router y habla de uno de los puertos.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct YaPuesta {
    pub puerto: u16,
    pub tcp: bool,
    pub udp: bool,
    /// Va a otro aparato.
    pub de_otro: bool,
    /// Es una de las que la app puso y ya sobran.
    pub sobra: bool,
    /// En qué fila está.
    pub fila: u32,
}

/// Lo que hay en la página en un momento.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Vista {
    /// Pide una clave.
    pub clave: bool,
    pub titulos: Vec<String>,
    pub mandos: Vec<Mando>,
    pub reglas: Vec<YaPuesta>,
    /// Lo que dice el cuadro que tapa la página, si hay uno.
    pub cuadro: String,
}

/// Qué se pone en un campo.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Pone {
    Texto(String),
    /// La que ocupa ese lugar en la lista, y lo que pone.
    Opcion(usize, String),
    Marcar(bool),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Dato {
    pub mando: Mando,
    pub pone: Pone,
}

/// Una regla lista para escribirse.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Relleno {
    /// Lo que abre, que puede ser solo uno de los dos protocolos.
    pub puerto: Puerto,
    pub datos: Vec<Dato>,
    /// Con qué se guarda, si se ve.
    pub guardar: Option<Mando>,
    /// Una lista de aparatos en la que este Mac no sale con su dirección: lo elige la persona.
    pub elige: Option<Mando>,
}

/// Lo que toca.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Paso {
    /// La clave la escribe la persona.
    Entrar,
    /// Por ahí se llega adonde se abren los puertos.
    Ir(Mando),
    /// La redirección de puertos entera está apagada: se enciende ahí, y eso lo hace la persona.
    Encender(Mando),
    /// Antes de la regla hay que decir de qué aparato es, y en la lista no se sabe cuál es este Mac.
    Elegir(Mando),
    /// Lo mismo, y ya se sabe: se elige ese.
    EsteMac(Dato),
    /// Con eso sale el formulario de una regla nueva.
    Nueva(Mando),
    Rellenar(Box<Relleno>),
    /// Con eso se quita esa, que la puso la app.
    Quitar(Mando, Sobra),
    /// El router pregunta en un cuadro suyo si se quita de verdad.
    Confirmar(Mando),
    /// Ese puerto ya lo tiene otro aparato.
    Ocupado(Puerto),
    /// Están todos en la lista. Algunos routers no lo dejan puesto hasta que se pulsa otro botón.
    Puestos(Option<Mando>),
    /// Aquí no se reconoce nada.
    Nada,
}

/// ¿Se le puede decir que sí a eso que pregunta el router sin que esté la persona? Lo escribe él, y solo vale para seguir
/// hacia los puertos o guardarlos, que es lo que ella ha pedido.
#[must_use]
pub fn se_dice_que_si(pregunta: &str) -> bool {
    let t = llano(pregunta);
    tiene(&t, SEGUIR) && !tiene(&t, DE_LA_PERSONA) && !tiene(&t, DE_OTRA_COSA)
}

/// Lo mismo, cuando lo que se está haciendo es quitar una regla de la app: que pregunte por esa, y no por todas ni por el
/// router entero.
#[must_use]
pub fn se_dice_que_si_a_quitar(pregunta: &str) -> bool {
    let t = llano(pregunta);
    let de_la_persona = |p: &str| {
        DE_LA_PERSONA.contains(&p) && !QUE_SE_QUITA.contains(&p) || QUITARIA_DE_MAS.contains(&p)
    };
    tiene(&t, QUE_SE_QUITA) && !tiene(&t, DE_OTRA_COSA) && !t.split(' ').any(de_la_persona)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Campo {
    Nombre,
    Fuera,
    Dentro,
    /// Uno solo, para los dos lados.
    Unico,
    Ip,
    Protocolo,
    Activa,
}

/// Qué es un campo, por cómo lo llama la página y, si no dice nada, por cómo lo llama quien la hizo.
fn campo(m: &Mando) -> Option<Campo> {
    [format!("{} {}", m.nombre, m.rotulo), m.ident.clone()]
        .iter()
        .find_map(|t| que_es(m, &llano(t)))
}

fn que_es(m: &Mando, t: &str) -> Option<Campo> {
    let t = &comun(t);
    // Quién puede llamar: vacío es cualquiera, y así se deja. Lo que abre al disparar otro puerto no es esto.
    if tiene(t, DE_QUIEN_LLAMA) || tiene(t, DISPARO) {
        return None;
    }
    match m.clase {
        Clase::Boton => None,
        Clase::Casilla | Clase::Opcion => {
            if tiene(t, &["tcp", "udp"]) {
                return Some(Campo::Protocolo);
            }
            // Solo la de la regla: al lado puede haber una del DMZ, del UPnP o de la administración remota.
            let suya = t
                .split(' ')
                .all(|p| p.is_empty() || ENCIENDE.contains(&p) || DE_LA_REGLA.contains(&p));
            (m.clase == Clase::Casilla && suya && tiene(t, ENCIENDE)).then_some(Campo::Activa)
        }
        // Se llame como se llame: hay quien le dice «Service Type» al nombre del servicio, y quien se lo dice a esto.
        Clase::Lista if solo_protocolos(&m.opciones) => Some(Campo::Protocolo),
        Clase::Texto | Clase::Lista => {
            let se_llama = tiene(t, SE_LLAMA);
            if tiene(t, &["port"]) && !se_llama {
                let campo = if tiene(t, DENTRO) {
                    Campo::Dentro
                } else if tiene(t, FUERA) {
                    Campo::Fuera
                } else if tiene(t, TRADUCIDO) {
                    Campo::Dentro
                } else {
                    Campo::Unico
                };
                return (m.clase == Clase::Texto).then_some(campo);
            }
            if tiene(t, &["protocol"]) {
                return (m.clase == Clase::Lista).then_some(Campo::Protocolo);
            }
            if tiene(t, APARATO) && !tiene(t, &["external", "wan"]) && !se_llama {
                return Some(Campo::Ip);
            }
            let nombre = se_llama || tiene(t, DE_QUE_ES);
            (m.clase == Clase::Texto && nombre).then_some(Campo::Nombre)
        }
    }
}

/// Una lista de protocolos se conoce por lo que ofrece.
fn solo_protocolos(opciones: &[String]) -> bool {
    let todas: Vec<(bool, bool)> = opciones.iter().map(|o| protocolos(o)).collect();
    let alguno = todas
        .iter()
        .any(|o| *o == (true, false) || *o == (false, true));
    alguno && !todas.contains(&(false, false))
}

fn protocolos(opcion: &str) -> (bool, bool) {
    let t = llano(opcion);
    if tiene(&t, LOS_DOS) {
        return (true, true);
    }
    (tiene(&t, &["tcp"]), tiene(&t, &["udp"]))
}

/// Las direcciones de tarjeta que hay en un texto, sin separadores y en minúsculas.
fn tarjetas(t: &str) -> Vec<String> {
    let suya = |p: &str| {
        let partes: Vec<&str> = p.split([':', '-']).collect();
        let dos = |x: &str| x.len() == 2 && x.bytes().all(|b| b.is_ascii_hexdigit());
        (partes.len() == 6 && partes.iter().all(|x| dos(x))).then(|| partes.concat().to_lowercase())
    };
    t.split(|c: char| !c.is_ascii_hexdigit() && c != ':' && c != '-')
        .filter_map(suya)
        .collect()
}

/// La dirección, en un campo, en cuatro casillas, detrás de un trozo ya puesto o en una lista.
fn direccion(campos: &[&Mando], e: &Encargo) -> Option<Vec<Dato>> {
    let mac = e.mac;
    let dato = |m: &Mando, pone| Dato {
        mando: m.clone(),
        pone,
    };
    let entera = mac.to_string();
    let partes: Vec<String> = mac.octets().iter().map(u8::to_string).collect();
    if campos.len() == 4 && campos.iter().all(|m| m.clase == Clase::Texto) {
        let casillas = campos.iter().zip(&partes);
        return Some(
            casillas
                .map(|(m, p)| dato(m, Pone::Texto(p.clone())))
                .collect(),
        );
    }
    // Si se puede elegir o escribir, se escribe: en la lista puede salir con un nombre que no se conoce.
    let texto = campos
        .iter()
        .find(|m| m.clase == Clase::Texto && !m.apagado);
    if let Some(m) = texto {
        let prefijo = format!("{}.{}.{}.", partes[0], partes[1], partes[2]);
        if (1..=3).contains(&m.largo) {
            let casa = m.pegado.replace(' ', "").ends_with(&prefijo);
            return casa.then(|| vec![dato(m, Pone::Texto(partes[3].clone()))]);
        }
        return Some(vec![dato(m, Pone::Texto(entera))]);
    }
    let lista = campos.iter().find(|m| m.clase == Clase::Lista)?;
    // Cómo se llama un aparato lo elige él, y puede llamarse como la dirección de este Mac. Solo vale si cada uno lleva
    // la suya y una sola: si alguno va por su nombre, elige la persona. La primera suele ser «Selecciona uno».
    let suyas = |o: &String| -> Vec<Ipv4Addr> {
        o.split(|c: char| !c.is_ascii_digit() && c != '.')
            .filter_map(|p| p.trim_matches('.').parse().ok())
            .collect()
    };
    let ips: Vec<Vec<Ipv4Addr>> = lista.opciones.iter().map(suyas).collect();
    let i = la_unica(&ips, &mac)
        .or_else(|| {
            let suya = tarjetas(e.tarjeta.as_deref()?).pop()?;
            let todas: Vec<Vec<String>> = lista.opciones.iter().map(|o| tarjetas(o)).collect();
            la_unica(&todas, &suya)
        })
        .or_else(|| el_conocido(&lista.opciones, e))?;
    Some(vec![dato(
        lista,
        Pone::Opcion(i, lista.opciones[i].clone()),
    )])
}

/// El que la persona ya dijo que era este Mac. Con dos que se llamen igual, o si ese nombre lleva otra dirección, se le
/// pregunta otra vez.
fn el_conocido(opciones: &[String], e: &Encargo) -> Option<usize> {
    let suyo = e.conocido.as_deref().filter(|c| !c.is_empty())?;
    let mut cuales = (0..opciones.len()).filter(|i| opciones[*i] == suyo);
    match (cuales.next(), cuales.next()) {
        (Some(i), None) => Some(i),
        _ => None,
    }
}

/// Cuál lleva esa, si todas llevan la suya y ninguna se repite.
fn la_unica<T: PartialEq>(todas: &[Vec<T>], esta: &T) -> Option<usize> {
    let claras = todas
        .iter()
        .enumerate()
        .all(|(i, suyas)| suyas.len() == 1 || i == 0 && suyas.is_empty());
    let mut cuales = (0..todas.len()).filter(|i| todas[*i].contains(esta));
    match (cuales.next(), cuales.next(), claras) {
        (Some(i), None, true) => Some(i),
        _ => None,
    }
}

/// Una casilla sin nombre detrás de la del puerto es hasta dónde llega. Con algo ya escrito abriría más de lo que se dice.
fn abriria_de_mas(mandos: &[&Mando]) -> bool {
    mandos.windows(2).any(|w| {
        let [puerto, otra] = w else { return false };
        let sin_nombre = otra.clase == Clase::Texto
            && campo(otra).is_none()
            && llano(&format!("{} {}", otra.nombre, otra.rotulo)).is_empty();
        sin_nombre && !otra.vacio && matches!(campo(puerto), Some(Campo::Fuera | Campo::Unico))
    })
}

/// Escribe una regla en esos campos. Nada si falta alguno de los que hacen falta o no se sabe qué poner: a medias no.
/// Con `elegido`, de qué aparato es ya se ha dicho antes.
fn regla(mandos: &[&Mando], quiere: Puerto, e: &Encargo, elegido: bool) -> Option<Relleno> {
    let de = |cual: Campo| -> Vec<&Mando> {
        mandos
            .iter()
            .filter(|m| !m.apagado && campo(m) == Some(cual))
            .copied()
            .collect()
    };
    let (fuera, dentro, unico) = (de(Campo::Fuera), de(Campo::Dentro), de(Campo::Unico));
    let puertos: Vec<&Mando> = [&fuera, &dentro, &unico]
        .into_iter()
        .flatten()
        .copied()
        .collect();
    // Con dos casillas es un rango; con más, son varias reglas y no se sabe cuál.
    // Una casilla suelta de esas no dice nada de este formulario; un campo, sí.
    let dispara = |m: &&Mando| {
        matches!(m.clase, Clase::Texto | Clase::Lista)
            && tiene(&llano(&format!("{} {}", m.nombre, m.rotulo)), DISPARO)
    };
    if mandos.iter().any(dispara)
        || fuera.is_empty() && unico.is_empty()
        || [&fuera, &dentro, &unico].iter().any(|c| c.len() > 2)
        || puertos.iter().any(|m| !m.vacio)
        || abriria_de_mas(mandos)
    {
        return None;
    }
    let mut abre = quiere;
    let mut datos = Vec::new();
    let mut poner = |m: &Mando, pone: Pone| {
        datos.push(Dato {
            mando: m.clone(),
            pone,
        });
    };
    let elige = de(Campo::Protocolo);
    if let Some(lista) = elige.iter().find(|m| m.clase == Clase::Lista) {
        let todas: Vec<(bool, bool)> = lista.opciones.iter().map(|o| protocolos(o)).collect();
        let busca = |que: (bool, bool)| todas.iter().position(|o| *o == que).map(|i| (i, que));
        // Si no los admite juntos, de uno en uno.
        let suelto = (quiere.tcp, false);
        let (i, (tcp, udp)) = busca((quiere.tcp, quiere.udp))
            .or_else(|| quiere.tcp.then(|| busca(suelto)).flatten())?;
        (abre.tcp, abre.udp) = (tcp, udp);
        poner(lista, Pone::Opcion(i, lista.opciones[i].clone()));
    } else if !elige.is_empty() {
        let que = |m: &Mando| {
            let suyo = protocolos(&m.nombre);
            if suyo == (false, false) {
                protocolos(&m.ident)
            } else {
                suyo
            }
        };
        let opciones = elige.iter().filter(|m| m.clase == Clase::Opcion).count();
        if opciones > 0 {
            let busca = |que_: (bool, bool)| elige.iter().find(|m| que(m) == que_);
            let juntos = busca((quiere.tcp, quiere.udp));
            let m = juntos.or_else(|| quiere.tcp.then(|| busca((true, false)))?)?;
            (abre.tcp, abre.udp) = que(m);
            poner(m, Pone::Marcar(true));
        } else {
            for m in &elige {
                let (tcp, udp) = que(m);
                let toca = tcp && quiere.tcp || udp && quiere.udp;
                // Uno que ya viene marcado y no se quiere abriría de más.
                if !toca && m.marcado {
                    return None;
                }
                if toca {
                    poner(m, Pone::Marcar(true));
                }
            }
        }
    }
    let numero = quiere.puerto.to_string();
    for m in puertos {
        poner(m, Pone::Texto(numero.clone()));
    }
    if let Some(m) = de(Campo::Nombre).first() {
        poner(m, Pone::Texto(format!("{COMO} {numero}")));
    }
    let activa = de(Campo::Activa);
    if activa.len() > 1 {
        return None;
    }
    for m in activa {
        poner(m, Pone::Marcar(true));
    }
    let ip = de(Campo::Ip);
    let mut elige = None;
    match direccion(&ip, e) {
        Some(suya) => datos.extend(suya),
        None if ip.is_empty() && elegido => {}
        None => elige = Some((*ip.iter().find(|m| m.clase == Clase::Lista)?).clone()),
    }
    // En el orden de la página: lo que se elige antes puede cambiar lo que hay después.
    let lugar = |d: &Dato| mandos.iter().position(|m| m.asa == d.mando.asa);
    datos.sort_by_key(lugar);
    Some(Relleno {
        puerto: abre,
        datos,
        guardar: None,
        elige,
    })
}

impl Relleno {
    /// Lo que tiene que seguir igual al guardar: lo rellenado y lo que ha elegido la persona, que ha visto en la guía.
    #[must_use]
    pub fn aprobado(&self) -> Vec<Dato> {
        let suya = self.elige.as_ref().and_then(|m| {
            let dice = m.opciones.get(m.elegida)?.clone();
            Some(Dato {
                mando: m.clone(),
                pone: Pone::Opcion(m.elegida, dice),
            })
        });
        self.datos.iter().cloned().chain(suya).collect()
    }
}

/// El que se llama como alguno de esos, por el orden de la lista.
fn llamado<'a>(
    mandos: impl Iterator<Item = &'a Mando> + Clone,
    cuales: &[&str],
) -> Option<&'a Mando> {
    let mut botones = mandos.filter(|m| m.clase == Clase::Boton && !m.apagado);
    let botones: Vec<(&Mando, String)> = botones.by_ref().map(|m| (m, senas(m))).collect();
    cuales
        .iter()
        .find_map(|c| botones.iter().find(|(_, n)| n == c).map(|(m, _)| *m))
}

/// El nombre con el que se recuerda por dónde se ha pasado ya.
#[must_use]
pub fn senas(m: &Mando) -> String {
    if m.nombre.trim() == "+" {
        return "anadir".to_owned();
    }
    llano(&m.nombre)
}

/// Lo que se recuerda de una página a otra.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Camino {
    /// El último sitio por el que se ha entrado.
    pub por: Option<String>,
    /// Todos.
    pub vistos: HashSet<String>,
    /// La persona ya ha dicho en la página cuál es este Mac.
    pub elegido: bool,
    /// Las reglas que se han visto en la lista: el formulario puede ir en otra página, sin ella delante.
    pub reglas: Vec<YaPuesta>,
    /// Se acaba de mandar quitar una: si el router pregunta, es por ella.
    pub quitando: bool,
}

impl Camino {
    /// Se queda con las reglas que se ven ahora.
    pub fn recordar(&mut self, v: &Vista) {
        for r in v.reglas.iter().filter(|r| !r.sobra) {
            // Al volver a pintar la lista, la misma regla está en otra fila.
            let r = YaPuesta { fila: 0, ..*r };
            if !self.reglas.contains(&r) {
                self.reglas.push(r);
            }
        }
    }
}

/// ¿Es adonde se abren los puertos? Lo dice algún título, o el último sitio por el que se ha entrado.
fn en_su_pagina(v: &Vista, por: Option<&str>) -> bool {
    let titulos: Vec<String> = v.titulos.iter().map(|t| llano(t)).collect();
    if titulos
        .iter()
        .any(|t| DE_OTRA_COSA.contains(&t.as_str()) || tiene(t, DISPARO))
    {
        return false;
    }
    let es = |t: &str| DESTINO.contains(&t);
    titulos.iter().any(|t| es(t)) || por.is_some_and(es)
}

/// Las filas y los formularios en los que podría caber una regla.
fn sitios(v: &Vista) -> Vec<Vec<&Mando>> {
    let mut salen: Vec<Vec<&Mando>> = Vec::new();
    let mut claves: Vec<(u32, u32)> = Vec::new();
    // Una fila con el puerto y la dirección es una regla entera; si no, lo es todo el formulario.
    let filas: HashSet<(u32, u32)> = v
        .mandos
        .iter()
        .filter(|m| m.fila != 0 && campo(m) == Some(Campo::Ip))
        .filter(|ip| {
            v.mandos.iter().any(|m| {
                (m.grupo, m.fila) == (ip.grupo, ip.fila)
                    && matches!(campo(m), Some(Campo::Fuera | Campo::Unico))
            })
        })
        .map(|m| (m.grupo, m.fila))
        .collect();
    for m in &v.mandos {
        let clave = if filas.contains(&(m.grupo, m.fila)) {
            (m.grupo, m.fila)
        } else {
            (m.grupo, 0)
        };
        if let Some(i) = claves.iter().position(|c| *c == clave) {
            salen[i].push(m);
        } else {
            claves.push(clave);
            salen.push(vec![m]);
        }
    }
    salen
}

/// Lo que falta de un puerto con esas reglas ya en la lista del router.
#[must_use]
pub fn falta(reglas: &[YaPuesta], p: Puerto) -> Option<Puerto> {
    let suyas = || reglas.iter().filter(|r| r.puerto == p.puerto && !r.de_otro);
    let queda = Puerto {
        tcp: p.tcp && !suyas().any(|r| r.tcp),
        udp: p.udp && !suyas().any(|r| r.udp),
        ..p
    };
    (queda.tcp || queda.udp).then_some(queda)
}

/// «Activar redirección de puertos: Sí / No», con el «No» puesto.
fn apagada(v: &Vista) -> Option<&Mando> {
    v.mandos.iter().find(|m| {
        let de = comun(&llano(&m.rotulo));
        let si = SI.contains(&llano(&m.nombre).as_str());
        let suya = m.clase == Clase::Opcion && si || m.clase == Clase::Casilla;
        let de = if m.clase == Clase::Casilla {
            format!("{de} {}", comun(&llano(&m.nombre)))
        } else {
            de
        };
        suya && !m.marcado
            && tiene(&de, SE_ENCIENDE)
            && tiene(&de, &["port", "nat"])
            && !tiene(&de, &["upnp", "dmz", "remota", "remote"])
            && !tiene(&de, DISPARO)
    })
}

/// Lo que toca en esta página.
#[must_use]
pub fn que_toca(v: &Vista, e: &Encargo, camino: &Camino) -> Paso {
    if v.clave {
        return Paso::Entrar;
    }
    if camino.quitando && se_dice_que_si_a_quitar(&v.cuadro) {
        let suyos = v.mandos.iter().filter(|m| m.en_cuadro);
        if let Some(m) = llamado(suyos, SI_QUITA) {
            return Paso::Confirmar(m.clone());
        }
    }
    let aparatos = v
        .mandos
        .iter()
        .find(|m| m.clase == Clase::Lista && !m.apagado && campo(m) == Some(Campo::Ip));
    if en_su_pagina(v, camino.por.as_deref()) {
        if let Some(m) = apagada(v) {
            return Paso::Encender(m.clone());
        }
        // Primero, lo que sobra: con el mismo puerto, el router no aceptaría la nueva.
        if let Some((m, cual)) = lo_que_sobra(v, e) {
            return Paso::Quitar(m.clone(), cual);
        }
        // Al lado de los campos de una regla, «Añadir» ya la guarda: eso no se pulsa sin preguntar.
        let guardaria = |b: &Mando| {
            v.mandos.iter().any(|m| {
                let puerto = matches!(campo(m), Some(Campo::Fuera | Campo::Dentro | Campo::Unico));
                puerto && (m.grupo == b.grupo || m.fila != 0 && m.fila == b.fila)
            })
        };
        let reglas = [&v.reglas[..], &camino.reglas].concat();
        let faltan: Vec<Puerto> = e
            .puertos
            .iter()
            .filter_map(|p| falta(&reglas, *p))
            .collect();
        let Some(primero) = faltan.first().copied() else {
            // En la ficha de un aparato hay que aceptar antes de volver a la lista, que es donde se aplica. Un «Guardar» de
            // la página entera también vale, pero no el de un formulario que se ha quedado en blanco.
            let falta = match aparatos {
                Some(_) => llamado(v.mandos.iter(), GUARDA),
                None => llamado(v.mandos.iter(), APLICA)
                    .or_else(|| llamado(v.mandos.iter().filter(|m| !guardaria(m)), GUARDA_TODO)),
            };
            return Paso::Puestos(falta.cloned());
        };
        // De todos los que faltan, y antes de poner ninguno: si uno hay que cambiarlo, los demás de eD2k cambian con él.
        let choca = |p: &Puerto| {
            v.reglas
                .iter()
                .any(|r| r.puerto == p.puerto && r.de_otro && (r.tcp && p.tcp || r.udp && p.udp))
        };
        if let Some(ocupado) = faltan.iter().copied().find(choca) {
            return Paso::Ocupado(ocupado);
        }
        // El último que valga: los cuadros se abren después de la lista.
        let hecha = sitios(v)
            .into_iter()
            .rev()
            .find_map(|s| regla(&s, primero, e, camino.elegido));
        if let Some(hecha) = hecha {
            let ultimo = hecha.datos.last();
            let guardar = ultimo.and_then(|d| con_que_se_guarda(v, &d.mando));
            return Paso::Rellenar(Box::new(Relleno {
                guardar: guardar.cloned(),
                ..hecha
            }));
        }
        if let Some(m) = aparatos.filter(|_| !camino.elegido) {
            let sabido = direccion(&[m], e).and_then(|mut d| d.pop());
            return sabido.map_or_else(|| Paso::Elegir(m.clone()), Paso::EsteMac);
        }
        if let Some(m) = llamado(v.mandos.iter().filter(|m| !guardaria(m)), NUEVA) {
            return Paso::Nueva(m.clone());
        }
    }
    let nuevos = || {
        v.mandos
            .iter()
            .filter(|m| !camino.vistos.contains(&senas(m)))
    };
    match llamado(nuevos(), DESTINO).or_else(|| llamado(nuevos(), DE_CAMINO)) {
        Some(m) => Paso::Ir(m.clone()),
        None => Paso::Nada,
    }
}

/// Una de las que sobran, con el botón que la quita. El de su fila y ningún otro.
fn lo_que_sobra<'a>(v: &'a Vista, e: &Encargo) -> Option<(&'a Mando, Sobra)> {
    v.reglas
        .iter()
        .filter(|r| r.sobra && r.fila != 0)
        .find_map(|r| {
            let cual = e.sobran.iter().find(|s| s.puerto.puerto == r.puerto)?;
            let suyos = v.mandos.iter().filter(|m| m.fila == r.fila);
            Some((llamado(suyos, QUITA)?, *cual))
        })
}

/// El botón de su fila, el de su formulario o el primero que venga después.
fn con_que_se_guarda<'a>(v: &'a Vista, ultimo: &Mando) -> Option<&'a Mando> {
    let despues = v.mandos.iter().position(|m| m.asa == ultimo.asa)?;
    let fila = v
        .mandos
        .iter()
        .filter(|m| m.fila != 0 && (m.grupo, m.fila) == (ultimo.grupo, ultimo.fila));
    let grupo = v.mandos[despues..]
        .iter()
        .filter(|m| m.grupo == ultimo.grupo);
    llamado(fila, GUARDA).or_else(|| llamado(grupo, GUARDA))
}

/// ¿Se puede pulsar sin la persona? Solo por donde se pasa y lo que abre una regla en blanco. Guardar, no.
#[must_use]
pub fn solo_mueve(m: &Mando) -> bool {
    let n = senas(m);
    m.clase == Clase::Boton
        && [DESTINO, DE_CAMINO, NUEVA]
            .iter()
            .any(|l| l.contains(&n.as_str()))
}

/// ¿Lleva a otro sitio? Lo que abre una regla en blanco no, y hará falta más de una vez.
#[must_use]
pub fn lleva(m: &Mando) -> bool {
    let n = senas(m);
    [DESTINO, DE_CAMINO].iter().any(|l| l.contains(&n.as_str()))
}

/// ¿Es de los que quitan una regla? Solo se pulsa en la fila de una que haya puesto la app: ver
/// [`crate::motor::Pagina::quitar_en_router`].
#[must_use]
pub fn quita(m: &Mando) -> bool {
    m.clase == Clase::Boton && m.fila != 0 && QUITA.contains(&senas(m).as_str())
}

/// ¿Es el sí de un cuadro del router?
#[must_use]
pub fn confirma(m: &Mando) -> bool {
    m.clase == Clase::Boton && m.en_cuadro && SI_QUITA.contains(&senas(m).as_str())
}

/// ¿Es de los que guardan? Lo demás no se pulsa ni con un sí.
#[must_use]
pub fn guarda(m: &Mando) -> bool {
    let n = senas(m);
    m.clase == Clase::Boton
        && [GUARDA, APLICA, GUARDA_TODO]
            .iter()
            .any(|l| l.contains(&n.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAC: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 50);

    fn encargo() -> Encargo {
        Encargo {
            ip: Ipv4Addr::new(192, 168, 1, 1),
            nombres: Vec::new(),
            mac: MAC,
            puertos: vec![Puerto {
                puerto: 4662,
                tcp: true,
                udp: false,
            }],
            tarjeta: None,
            sobran: Vec::new(),
            red: String::new(),
            conocido: None,
        }
    }

    fn boton(n: u32, nombre: &str) -> Mando {
        Mando {
            asa: Asa { vuelta: 1, n },
            nombre: nombre.to_owned(),
            ..Mando::default()
        }
    }

    fn campo_de(n: u32, rotulo: &str) -> Mando {
        Mando {
            clase: Clase::Texto,
            rotulo: rotulo.to_owned(),
            vacio: true,
            ..boton(n, "")
        }
    }

    fn lista(n: u32, rotulo: &str, opciones: &[&str]) -> Mando {
        Mando {
            clase: Clase::Lista,
            opciones: opciones.iter().map(|o| (*o).to_owned()).collect(),
            ..campo_de(n, rotulo)
        }
    }

    /// El formulario de siempre, en su página.
    fn formulario() -> Vista {
        Vista {
            titulos: vec!["Redirección de puertos".to_owned()],
            mandos: vec![
                campo_de(1, "Nombre"),
                campo_de(2, "Puerto externo"),
                campo_de(3, "Puerto interno"),
                campo_de(4, "Dirección IP"),
                lista(5, "Protocolo", &["UDP", "TCP", "Ambos"]),
                campo_de(6, "IP de origen"),
                boton(7, "Cancelar"),
                boton(8, "Guardar"),
            ],
            ..Vista::default()
        }
    }

    fn rellena(v: &Vista) -> Option<Relleno> {
        match que_toca(v, &encargo(), &Camino::default()) {
            Paso::Rellenar(r) => Some(*r),
            _ => None,
        }
    }

    #[test]
    fn sola_solo_dice_que_si_a_seguir_y_a_guardar() {
        for si in [
            "Vas a entrar en la configuración avanzada",
            "¿Guardar los cambios?",
            "Are you sure you want to add this rule?",
            "Apply changes to port forwarding?",
        ] {
            assert!(se_dice_que_si(si), "{si}");
        }
        for no in [
            "El router se reiniciará para aplicar los cambios",
            "Save and reboot?",
            "¿Eliminar esta regla?",
            "Guardar desactivará el cortafuegos",
            "Se perderá la conexión al guardar",
            "¿Abrir la DMZ y guardar?",
            "¿Seguro?",
            "",
        ] {
            assert!(!se_dice_que_si(no), "{no}");
        }
    }

    #[test]
    fn se_rellena_lo_justo_y_se_guarda_con_su_boton() {
        let r = rellena(&formulario()).expect("se entiende");
        let puesto: Vec<(u32, Pone)> = r
            .datos
            .iter()
            .map(|d| (d.mando.asa.n, d.pone.clone()))
            .collect();
        let texto = |t: &str| Pone::Texto(t.to_owned());
        assert_eq!(
            puesto,
            [
                (1, texto("Undaload 4662")),
                (2, texto("4662")),
                (3, texto("4662")),
                (4, texto("192.168.1.50")),
                (5, Pone::Opcion(1, "TCP".to_owned())),
            ]
        );
        assert_eq!(r.guardar.expect("está").asa.n, 8);
    }

    /// Lo que ya hay no se pisa, y a medias no se escribe nada.
    #[test]
    fn si_algo_no_cuadra_no_se_escribe_nada() {
        let con = |cambia: fn(&mut Vista)| {
            let mut v = formulario();
            cambia(&mut v);
            rellena(&v)
        };
        assert!(con(|_| {}).is_some());
        type Estropea = (&'static str, fn(&mut Vista));
        let no: [Estropea; 7] = [
            ("un puerto ya escrito", |v| v.mandos[1].vacio = false),
            ("hasta el último puerto", |v| {
                let hasta = Mando {
                    vacio: false,
                    ..campo_de(20, "-")
                };
                v.mandos.insert(2, hasta);
            }),
            ("sin dirección", |v| drop(v.mandos.remove(3))),
            ("sin TCP", |v| v.mandos[4].opciones = vec!["UDP".to_owned()]),
            ("tres puertos de fuera", |v| {
                v.mandos.insert(2, campo_de(20, "Puerto externo"));
                v.mandos.insert(2, campo_de(21, "Puerto externo"));
            }),
            ("abriría UDP de más", |v| {
                v.mandos[4] = Mando {
                    clase: Clase::Casilla,
                    nombre: "UDP".to_owned(),
                    marcado: true,
                    ..boton(5, "")
                };
            }),
            ("tres cifras y otra red", |v| {
                v.mandos[3].largo = 3;
                v.mandos[3].pegado = "10.0.0.".to_owned();
            }),
        ];
        for (que, cambia) in no {
            assert!(con(cambia).is_none(), "{que}");
        }
        let r = con(|v| {
            v.mandos[3].largo = 3;
            v.mandos[3].pegado = "192.168.1.".to_owned();
        });
        let ip = &r.expect("la última cifra").datos[3];
        assert_eq!(ip.pone, Pone::Texto("50".to_owned()));
    }

    /// El nombre de un aparato lo elige él: no puede quedarse con el puerto llamándose como la dirección de este Mac.
    #[test]
    fn un_aparato_que_se_hace_pasar_por_este_mac_no_se_lleva_el_puerto() {
        let elige = |opciones: &[&str]| {
            let mut v = formulario();
            v.mandos[3] = lista(4, "Dispositivo", opciones);
            rellena(&v).map(|r| {
                r.datos.iter().find_map(|d| match &d.pone {
                    Pone::Opcion(i, que) if d.mando.asa.n == 4 => Some((*i, que.clone())),
                    _ => None,
                })
            })
        };
        let mio = "Mac (192.168.1.50)";
        assert_eq!(
            elige(&["Selecciona uno", "tele (192.168.1.7)", mio]),
            Some(Some((2, mio.to_owned())))
        );
        let no: [&[&str]; 4] = [
            &["192.168.1.50 (192.168.1.7)", mio],
            &["192.168.1.50 (192.168.1.7)", "tele (192.168.1.8)"],
            &["Selecciona uno", "192.168.1.50", "MacBook"],
            &["192.168.1.50", mio],
        ];
        for opciones in no {
            assert!(!matches!(elige(opciones), Some(Some(_))), "{opciones:?}");
        }
    }

    /// Un cortafuegos o el DMZ tienen los mismos campos, y ahí abrir sería otra cosa.
    #[test]
    fn en_otra_pagina_no_se_rellena_aunque_se_parezca() {
        for titulo in ["DMZ", "Port Triggering", "Filtrado", "Reglas"] {
            let mut v = formulario();
            v.titulos = vec![titulo.to_owned()];
            assert!(rellena(&v).is_none(), "{titulo}");
        }
        let mut v = formulario();
        v.titulos.push("DMZ".to_owned());
        assert!(rellena(&v).is_none(), "manda lo que prohíbe");
        v.clave = true;
        assert_eq!(que_toca(&v, &encargo(), &Camino::default()), Paso::Entrar);
    }

    #[test]
    fn se_va_por_lo_mas_cercano_y_no_se_vuelve_por_lo_mismo() {
        let menu = |nombres: &[&str]| Vista {
            mandos: (1..).zip(nombres).map(|(n, m)| boton(n, m)).collect(),
            ..Vista::default()
        };
        let va = |v: &Vista, vistos: &[&str]| {
            let camino = Camino {
                vistos: vistos.iter().map(|v| (*v).to_owned()).collect(),
                ..Camino::default()
            };
            match que_toca(v, &encargo(), &camino) {
                Paso::Ir(m) => m.nombre,
                otro => format!("{otro:?}"),
            }
        };
        let v = menu(&["Wi-Fi", "Avanzado", "Reiniciar", "NAT/PAT", "DMZ"]);
        assert_eq!(va(&v, &[]), "NAT/PAT");
        assert_eq!(va(&v, &["nat pat"]), "Avanzado");
        assert_eq!(va(&v, &["nat pat", "avanzado"]), "Nada");
        let v = menu(&[
            "Reiniciar",
            "Actualizar firmware",
            "Administración remota",
            "Eliminar",
        ]);
        assert_eq!(va(&v, &[]), "Nada");
    }

    #[test]
    fn lo_que_ya_esta_no_se_repite_y_lo_de_otro_no_se_toca() {
        let regla = |tcp, udp, de_otro| YaPuesta {
            puerto: 4662,
            tcp,
            udp,
            de_otro,
            ..YaPuesta::default()
        };
        let con = |r: YaPuesta| {
            let mut v = formulario();
            v.reglas = vec![r];
            que_toca(&v, &encargo(), &Camino::default())
        };
        assert_eq!(con(regla(true, false, false)), Paso::Puestos(None));
        assert!(matches!(con(regla(false, true, false)), Paso::Rellenar(_)));
        assert!(matches!(con(regla(true, true, true)), Paso::Ocupado(_)));

        // El segundo es de otro: se sabe antes de poner el primero, que cambiará con él.
        let mut dos = encargo();
        let segundo = Puerto {
            puerto: 4672,
            tcp: false,
            udp: true,
        };
        dos.puertos.push(segundo);
        let mut v = formulario();
        v.reglas = vec![YaPuesta {
            puerto: 4672,
            tcp: false,
            udp: true,
            de_otro: true,
            ..YaPuesta::default()
        }];
        let toca = que_toca(&v, &dos, &Camino::default());
        assert_eq!(toca, Paso::Ocupado(segundo));
    }

    /// Hay routers con el formulario en otra página: lo que se vio en la lista sigue contando.
    #[test]
    fn lo_puesto_se_recuerda_cuando_la_lista_no_esta_delante() {
        let mut camino = Camino::default();
        camino.recordar(&Vista {
            reglas: vec![YaPuesta {
                puerto: 4662,
                tcp: true,
                ..YaPuesta::default()
            }],
            ..Vista::default()
        });
        assert_eq!(
            que_toca(&formulario(), &encargo(), &camino),
            Paso::Puestos(None)
        );
    }

    /// Un «Añadir» junto a los campos ya guarda, y si están escritos volvería a guardar lo de antes.
    #[test]
    fn un_anadir_que_guarda_no_se_pulsa_solo() {
        let mut v = formulario();
        v.mandos[7].nombre = "Añadir".to_owned();
        v.mandos[1].vacio = false;
        assert_eq!(que_toca(&v, &encargo(), &Camino::default()), Paso::Nada);
        // Sin campos de puertos a su lado, solo abre una en blanco.
        v.mandos.drain(..7);
        assert!(matches!(
            que_toca(&v, &encargo(), &Camino::default()),
            Paso::Nueva(_)
        ));
    }

    #[test]
    fn se_pide_encender_la_redireccion_y_nada_mas() {
        let con = |nombre: &str| {
            let mut v = formulario();
            v.mandos.push(Mando {
                clase: Clase::Casilla,
                ..boton(30, nombre)
            });
            que_toca(&v, &encargo(), &Camino::default())
        };
        assert!(matches!(con("Enable Port Forwarding"), Paso::Encender(_)));
        for no in ["Enable UPnP port mapping", "Enable Port Triggering"] {
            assert!(matches!(con(no), Paso::Rellenar(_)), "{no}");
        }
    }

    #[test]
    fn solo_se_enciende_la_casilla_de_la_regla() {
        let casilla = |n, nombre: &str| Mando {
            clase: Clase::Casilla,
            ..boton(n, nombre)
        };
        let marca = |nombres: &[&str]| {
            let mut v = formulario();
            v.mandos
                .extend((30..).zip(nombres).map(|(n, m)| casilla(n, m)));
            let r = rellena(&v)?;
            let marcadas = r.datos.iter().filter(|d| d.pone == Pone::Marcar(true));
            Some(marcadas.map(|d| d.mando.nombre.clone()).collect::<Vec<_>>())
        };
        for suya in [
            "Activar",
            "Enable This Entry",
            "Activar habilitación",
            "Estado",
        ] {
            assert_eq!(marca(&[suya]).expect("se rellena"), [suya]);
        }
        let ajenas = [
            "Activar DMZ",
            "Enable UPnP",
            "Activar administración remota",
            "Habilitar Wi-Fi",
            "Enable Remote Management",
        ];
        assert!(marca(&ajenas).expect("se rellena").is_empty());
        assert_eq!(
            marca(&["Enable UPnP", "Activar"]).expect("se rellena"),
            ["Activar"]
        );
        assert!(marca(&["Activar", "Estado"]).is_none(), "no se sabe cuál");
    }

    /// Hay listas que solo dan la tarjeta de red de cada aparato.
    #[test]
    fn sin_direcciones_a_la_vista_este_mac_se_conoce_por_su_tarjeta() {
        let suya = "macbook a4:83:e7:01:02:03";
        let elige = |tarjeta: Option<&str>, opciones: &[&str]| {
            let mut v = formulario();
            v.mandos[3] = lista(4, "Dispositivo", opciones);
            let e = Encargo {
                tarjeta: tarjeta.map(str::to_owned),
                ..encargo()
            };
            let Paso::Rellenar(r) = que_toca(&v, &e, &Camino::default()) else {
                return None;
            };
            r.datos.iter().find_map(|d| match &d.pone {
                Pone::Opcion(i, _) if d.mando.asa.n == 4 => Some(*i),
                _ => None,
            })
        };
        let mia = Some("A4-83-E7-01-02-03");
        let tele = "tele (10:20:30:40:50:60)";
        assert_eq!(elige(mia, &["Selecciona uno", tele, suya]), Some(2));
        // Sin saberla, o si alguno se hace pasar por ella o va solo con su nombre, elige la persona.
        assert_eq!(elige(None, &["Selecciona uno", tele, suya]), None);
        let falso = "a4:83:e7:01:02:03 10:20:30:40:50:60";
        for no in [falso, "impresora", suya] {
            assert_eq!(elige(mia, &["-", no, suya]), None, "{no}");
        }
    }

    /// Lo que la persona eligió una vez no se le pregunta más, mientras no haya duda.
    #[test]
    fn el_mac_que_eligio_ella_se_recuerda() {
        let opciones = &["Selecciona uno", "tele-del-salon", "macbook"];
        let con = |opciones: &[&str], conocido: &str| {
            let mut v = formulario();
            v.mandos[3] = lista(4, "Dispositivo", opciones);
            let e = Encargo {
                conocido: Some(conocido.to_owned()),
                ..encargo()
            };
            match que_toca(&v, &e, &Camino::default()) {
                Paso::Rellenar(r) => r.elige.is_none(),
                otro => panic!("{otro:?}"),
            }
        };
        assert!(con(opciones, "macbook"));
        assert!(!con(opciones, "mac") && !con(opciones, ""));
        assert!(!con(&["-", "macbook", "macbook"], "macbook"), "dos iguales");
        // En los que se elige antes de llegar al formulario, también.
        let v = Vista {
            titulos: vec!["Redirección de puertos".to_owned()],
            mandos: vec![lista(4, "Dispositivo", opciones)],
            ..Vista::default()
        };
        let toca = |conocido: Option<&str>| {
            let e = Encargo {
                conocido: conocido.map(str::to_owned),
                ..encargo()
            };
            que_toca(&v, &e, &Camino::default())
        };
        assert!(matches!(toca(None), Paso::Elegir(_)));
        let Paso::EsteMac(d) = toca(Some("macbook")) else {
            panic!("no lo elige");
        };
        assert_eq!(d.pone, Pone::Opcion(2, "macbook".to_owned()));
    }

    /// De la lista solo se quita lo que la app tiene apuntado, con el botón de su fila.
    #[test]
    fn se_quita_lo_que_sobra_y_nada_mas() {
        let antes = Ipv4Addr::new(192, 168, 1, 33);
        let suyo = encargo().puertos[0];
        let sobra = Sobra {
            puerto: suyo,
            mac: antes,
        };
        let e = Encargo {
            sobran: vec![sobra],
            ..encargo()
        };
        let quitar = |n, fila| Mando {
            fila,
            ..boton(n, "Eliminar")
        };
        let con = |sobra, mandos: Vec<Mando>| {
            let mut v = formulario();
            v.reglas = vec![YaPuesta {
                puerto: 4662,
                tcp: true,
                de_otro: true,
                sobra,
                fila: 7,
                ..YaPuesta::default()
            }];
            v.mandos.extend(mandos);
            que_toca(&v, &e, &Camino::default())
        };
        let dos = || vec![quitar(30, 6), quitar(31, 7)];
        assert_eq!(con(true, dos()), Paso::Quitar(quitar(31, 7), sobra));
        // Una de otro, o sin su botón: no se toca.
        assert_eq!(con(false, dos()), Paso::Ocupado(suyo));
        assert_eq!(con(true, vec![quitar(30, 6)]), Paso::Ocupado(suyo));
        let toda = Mando {
            fila: 7,
            ..boton(32, "Eliminar todas")
        };
        assert_eq!(con(true, vec![toda.clone()]), Paso::Ocupado(suyo));
        assert!(!quita(&toda) && !quita(&boton(33, "Eliminar")));
        // Sin ninguna que poner, al quitarla se ha acabado.
        let solo_quitar = Encargo {
            puertos: Vec::new(),
            ..e.clone()
        };
        let v = formulario();
        assert_eq!(
            que_toca(&v, &solo_quitar, &Camino::default()),
            Paso::Puestos(None)
        );
    }

    #[test]
    fn al_quitar_solo_se_dice_que_si_a_quitar_esa() {
        for si in [
            "¿Eliminar esta regla?",
            "Are you sure you want to delete this rule?",
            "Regel wirklich löschen?",
        ] {
            assert!(se_dice_que_si_a_quitar(si), "{si}");
        }
        for no in [
            "¿Eliminar todas las reglas?",
            "Delete all entries?",
            "¿Eliminar la regla y reiniciar el router?",
            "¿Borrar la DMZ?",
            "¿Seguro?",
            "¿Eliminar la contraseña?",
            "",
        ] {
            assert!(!se_dice_que_si_a_quitar(no), "{no}");
        }
        // El cuadro es suyo solo si se acaba de quitar una.
        let si = Mando {
            en_cuadro: true,
            ..boton(40, "Aceptar")
        };
        let v = Vista {
            cuadro: "¿Eliminar esta regla?".to_owned(),
            mandos: vec![boton(39, "Aceptar"), si.clone()],
            ..Vista::default()
        };
        let mut camino = Camino::default();
        assert_eq!(que_toca(&v, &encargo(), &camino), Paso::Nada);
        camino.quitando = true;
        assert_eq!(que_toca(&v, &encargo(), &camino), Paso::Confirmar(si));
    }

    /// Ni diciendo que sí se pulsa lo que no sea de moverse o de guardar.
    #[test]
    fn solo_se_pulsa_lo_de_las_listas() {
        for no in [
            "Eliminar",
            "Borrar todo",
            "Reiniciar",
            "Restablecer valores de fábrica",
            "Cambiar contraseña",
            "Actualizar",
            "Activar DMZ",
            "",
        ] {
            let m = boton(1, no);
            assert!(!solo_mueve(&m) && !guarda(&m), "{no}");
        }
        assert!(solo_mueve(&boton(1, "- Virtual Servers")));
        assert!(!solo_mueve(&boton(1, "Guardar")) && guarda(&boton(1, "Guardar")));
        assert!(solo_mueve(&boton(1, "+")) && !lleva(&boton(1, "+")));
    }

    /// Los formularios que cuentan los manuales, en su idioma: qué se escribe en cada campo, por su orden.
    #[test]
    fn se_entiende_en_los_siete_idiomas() {
        let ip = MAC.to_string();
        let los_tres = ["TCP", "UDP", "TCP AND UDP"];
        let aparatos = ["-", "192.168.1.50 (macbook)", "192.168.1.7 (tele)"];
        for (titulo, proto, campos) in [
            // Jazztel lo escribe así, sin la «t».
            (
                "Port Forwarding",
                "Protocol",
                &[
                    "WAN Start Port",
                    "WAN End Port",
                    "LAN Host IP Address",
                    "Star Mapping Port",
                    "End Mapping Port",
                ][..],
            ),
            (
                "Encaminhamento de Portos",
                "Protocolo",
                &["Portos externos", "Portos internos", "IP do servidor"],
            ),
            (
                "Encaminhamento de porta",
                "Protocolo",
                &[
                    "Porta Externa (Inicial-Final)",
                    "Porta Local (Inicial-Final)",
                    "Endereço IP",
                ],
            ),
            (
                "Port-Forwarding",
                "Protokoll",
                &["LAN-IP-Adresse", "LAN Port-Bereich", "WAN Port-Bereich"],
            ),
            (
                "Inoltro Porta",
                "protocollo",
                &[
                    "Porta esterna Iniziale",
                    "Porta di traslazione iniziale",
                    "Indirizzo IP",
                ],
            ),
            (
                "NAT/PAT",
                "protocole",
                &["port externe", "port interne", "adresse IP"],
            ),
            (
                "端口映射",
                "协议类型",
                &["外部端口", "内部端口", "服务器IP地址"],
            ),
        ] {
            let mut mandos: Vec<Mando> = (1..).zip(campos).map(|(n, c)| campo_de(n, c)).collect();
            mandos.push(lista(20, proto, &los_tres));
            mandos.push(boton(21, "OK"));
            let v = Vista {
                titulos: vec![titulo.to_owned()],
                mandos: mandos.clone(),
                ..Vista::default()
            };
            let r = rellena(&v).unwrap_or_else(|| panic!("{titulo}: no lo entiende"));
            let puesto = |c: &str| {
                r.datos
                    .iter()
                    .find(|d| d.mando.rotulo == *c)
                    .map(|d| d.pone.clone())
            };
            for c in campos {
                let es_ip = llano(c).split(' ').any(|p| p == "ip");
                let toca = if es_ip { ip.clone() } else { "4662".to_owned() };
                assert_eq!(puesto(c), Some(Pone::Texto(toca)), "{titulo}: {c}");
            }
            assert_eq!(
                puesto(proto),
                Some(Pone::Opcion(0, "TCP".to_owned())),
                "{titulo}"
            );
            // Donde solo se puede elegir de una lista, también.
            for m in &mut mandos {
                if llano(&m.rotulo).split(' ').any(|p| p == "ip") {
                    *m = lista(m.asa.n, &m.rotulo, &aparatos);
                }
            }
            let r = rellena(&Vista { mandos, ..v }).expect("con lista");
            let elegida = r
                .datos
                .iter()
                .find(|d| d.pone == Pone::Opcion(1, aparatos[1].to_owned()));
            assert!(elegida.is_some() && r.elige.is_none(), "{titulo}");
        }
    }

    /// Hay guías oficiales que mandan a la activación por disparo como si fuera esto, y campos que se llaman casi igual.
    #[test]
    fn ante_la_duda_no_se_rellena() {
        let con = |titulo: &str, cambia: &dyn Fn(&mut Vista)| {
            let mut v = formulario();
            v.titulos = vec![titulo.to_owned()];
            cambia(&mut v);
            que_toca(&v, &encargo(), &Camino::default())
        };
        let igual = |_: &mut Vista| {};
        assert!(matches!(con("Port Forwarding", &igual), Paso::Rellenar(_)));
        for titulo in [
            "Activación de puerto",
            "Port Triggering",
            "Port Forwarding / Port Triggering",
            "Portauslösung",
            "端口触发",
            "防火墙",
        ] {
            assert_eq!(con(titulo, &igual), Paso::Nada, "{titulo}");
        }
        // La página se llama bien y los campos no son.
        let disparo = |v: &mut Vista| v.mandos.push(campo_de(40, "Trigger Port Start"));
        assert_eq!(con("Port Forwarding", &disparo), Paso::Nada);
        // «Service Type» es el protocolo en unos y el servicio en otros: lo dice lo que se puede elegir.
        assert_eq!(
            campo(&lista(1, "Service Type", &["HTTP", "FTP", "TELNET"])),
            None
        );
        assert_eq!(
            campo(&lista(1, "Service Type", &["TCP", "UDP", "Both"])),
            Some(Campo::Protocolo)
        );
        assert_eq!(
            campo(&campo_de(1, "Port mapping name")),
            Some(Campo::Nombre)
        );
        for los_dos in [
            "TCP和UDP",
            "TCP/UDP",
            "TCP AND UDP",
            "Entrambi",
            "Beide",
            "全部",
        ] {
            assert_eq!(protocolos(los_dos), (true, true), "{los_dos}");
        }
        assert_eq!(protocolos("TCP (Standard)"), (true, false));
        assert_eq!(campo(&campo_de(1, "WAN Host Start IP Address")), None);
        assert_eq!(campo(&campo_de(1, "Quelle Port")), None);
        // «Port» se dice igual en casi todas partes: lo que corta Internet lo contesta la persona en cualquiera.
        for pregunta in [
            "Port speichern? Der Router wird neu gestartet",
            "Enregistrer le port ? La box va redémarrer",
            "Salvare port mapping? Il modem verrà riavviato",
            "Guardar porta (port)? O router vai reiniciar",
            "保存端口？路由器将重启",
        ] {
            assert!(!se_dice_que_si(pregunta), "{pregunta}");
        }
    }

    /// En unos cuantos, lo añadido se pierde si no se pulsa otro botón de la página.
    #[test]
    fn si_la_pagina_entera_se_guarda_aparte_se_pulsa() {
        let puesta = YaPuesta {
            puerto: 4662,
            tcp: true,
            ..YaPuesta::default()
        };
        let con = |titulo: &str, mandos: Vec<Mando>| {
            let v = Vista {
                titulos: vec![titulo.to_owned()],
                reglas: vec![puesta],
                mandos,
                ..Vista::default()
            };
            que_toca(&v, &encargo(), &Camino::default())
        };
        for (titulo, nombre) in [
            ("端口转发", "保存并生效"),
            ("Virtual Server", "Save"),
            ("Encaminhamento de porta", "Aplicar"),
            ("Inoltro Porta", "Applica"),
        ] {
            let m = boton(1, nombre);
            assert!(guarda(&m), "{nombre}");
            assert_eq!(
                con(titulo, vec![m.clone()]),
                Paso::Puestos(Some(m)),
                "{nombre}"
            );
        }
        // El de un formulario en blanco guardaría una regla vacía.
        let en_blanco = vec![campo_de(1, "External Port"), boton(2, "Save")];
        assert_eq!(con("Virtual Server", en_blanco), Paso::Puestos(None));
    }
}
