//! A cuántos se atiende a la vez, para que un solo aparato no deje fuera a los demás ni tire la app.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, PoisonError};

/// Conexiones a la vez de todos juntos.
const A_LA_VEZ: usize = 96;
/// De cada uno. LocalSend usa menos de diez, y un navegador, seis.
const DE_CADA_UNO: usize = 24;

#[derive(Debug, Default)]
pub(crate) struct Portero(Mutex<HashMap<IpAddr, usize>>);

/// Un sitio ocupado; se deja libre al soltarlo.
#[derive(Debug)]
pub(crate) struct Pase {
    de: Arc<Portero>,
    ip: IpAddr,
}

impl Portero {
    pub fn dejar_pasar(self: &Arc<Self>, ip: IpAddr) -> Option<Pase> {
        let mut dentro = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if dentro.values().sum::<usize>() >= A_LA_VEZ {
            return None;
        }
        let suyas = dentro.entry(ip).or_default();
        if *suyas >= DE_CADA_UNO {
            return None;
        }
        *suyas += 1;
        Some(Pase {
            de: Arc::clone(self),
            ip,
        })
    }
}

impl Drop for Pase {
    fn drop(&mut self) {
        let mut dentro = self.de.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(suyas) = dentro.get_mut(&self.ip) {
            *suyas -= 1;
            if *suyas == 0 {
                dentro.remove(&self.ip);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uno_solo_no_ocupa_todos_los_sitios() {
        let portero = Arc::new(Portero::default());
        let ip = |n: u8| IpAddr::from([192, 168, 1, n]);
        let mut pases: Vec<Pase> = std::iter::from_fn(|| portero.dejar_pasar(ip(1))).collect();
        assert_eq!(pases.len(), DE_CADA_UNO);
        assert!(portero.dejar_pasar(ip(2)).is_some(), "los demás entran");
        for n in 3..20 {
            pases.extend(std::iter::from_fn(|| portero.dejar_pasar(ip(n))));
        }
        assert_eq!(pases.len(), A_LA_VEZ);
        assert!(portero.dejar_pasar(ip(99)).is_none());
        pases.clear();
        assert!(portero.0.lock().unwrap().is_empty());
        assert!(portero.dejar_pasar(ip(99)).is_some());
    }
}
