//! Los subtítulos que una tele pide aparte: los mismos, movidos en el tiempo y sin adornos que no entiende.

/// Cómo los quiere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Formato {
    /// WebVTT.
    Vtt,
    /// `SubRip`.
    Srt,
}

impl Formato {
    pub(crate) fn archivo(self) -> &'static str {
        match self {
            Self::Vtt => "aparte.vtt",
            Self::Srt => "aparte.srt",
        }
    }
}

/// Milésimas de «1:02:03,456».
fn instante(texto: &str) -> Option<i64> {
    let (reloj, mil) = texto.trim().split_once([',', '.'])?;
    let mut segundos = 0_i64;
    for parte in reloj.split(':') {
        let n = parte.parse::<u32>().ok()?;
        segundos = segundos.checked_mul(60)?.checked_add(i64::from(n))?;
    }
    let mil = mil.get(..3)?.parse::<u32>().ok()?;
    segundos.checked_mul(1000)?.checked_add(i64::from(mil))
}

fn escrito(milesimas: i64, coma: char) -> String {
    let s = milesimas / 1000;
    format!(
        "{:02}:{:02}:{:02}{coma}{:03}",
        s / 3600,
        s / 60 % 60,
        s % 60,
        milesimas % 1000
    )
}

/// Quita lo que muchas teles escriben tal cual en la pantalla: tipos de letra y posiciones. Deja la cursiva,
/// la negrita y el subrayado.
fn sin_adornos(texto: &str, formato: Formato) -> String {
    let mut limpio = String::with_capacity(texto.len());
    let mut resto = texto;
    while let Some(i) = resto.find(['<', '{', '&']) {
        limpio.push_str(&resto[..i]);
        resto = &resto[i..];
        let fin = match resto.as_bytes()[0] {
            b'<' => resto.find('>'),
            b'{' if resto.starts_with("{\\") => resto.find('}'),
            _ => None,
        };
        let Some(fin) = fin else {
            match (&resto[..1], formato) {
                ("<", Formato::Vtt) => limpio.push_str("&lt;"),
                ("&", Formato::Vtt) => limpio.push_str("&amp;"),
                (otro, _) => limpio.push_str(otro),
            }
            resto = &resto[1..];
            continue;
        };
        let marca = &resto[..=fin];
        if ["<i>", "</i>", "<b>", "</b>", "<u>", "</u>"].contains(&marca) {
            limpio.push_str(marca);
        }
        resto = &resto[fin + 1..];
    }
    limpio.push_str(resto);
    limpio
}

/// Escribe en `formato` los subtítulos de `srt`, contando desde el segundo `desde` y con `retraso`. Los que
/// ya han pasado no van.
pub(crate) fn mover(srt: &str, desde: f64, retraso: f64, formato: Formato) -> String {
    let mover = ((retraso - desde) * 1000.0).round() as i64;
    let coma = match formato {
        Formato::Vtt => '.',
        Formato::Srt => ',',
    };
    let mut salida = match formato {
        Formato::Vtt => "WEBVTT\n\n".to_owned(),
        Formato::Srt => String::new(),
    };
    let mut numero = 0;
    let texto = srt.replace("\r\n", "\n");
    for bloque in texto.split("\n\n") {
        let mut lineas = bloque.lines().skip_while(|l| !l.contains("-->"));
        let Some((empieza, acaba)) = lineas.next().and_then(|l| l.split_once("-->")) else {
            continue;
        };
        let (Some(empieza), Some(acaba)) = (instante(empieza), instante(acaba)) else {
            continue;
        };
        let (empieza, acaba) = (empieza + mover, acaba + mover);
        let dice: Vec<String> = lineas
            .map(|l| sin_adornos(l, formato))
            .filter(|l| !l.trim().is_empty())
            .collect();
        if acaba <= 0 || acaba <= empieza || dice.is_empty() {
            continue;
        }
        numero += 1;
        salida.push_str(&format!(
            "{numero}\n{} --> {}\n{}\n\n",
            escrito(empieza.max(0), coma),
            escrito(acaba, coma),
            dice.join("\n")
        ));
    }
    salida
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRT: &str = "1\n00:00:01,000 --> 00:00:02,500\nAntes\n\n\
        2\n00:00:30,000 --> 00:00:31,000\n<font size=\"24\"><i>¿Tú & yo?</i></font>\n{\\an8}arriba\n\n\
        3\n01:00:00,250 --> 01:00:02,000\na < b\n\nroto\n";

    #[test]
    fn se_mueven_y_lo_que_ya_ha_pasado_no_va() {
        let s = mover(SRT, 30.5, 0.0, Formato::Srt);
        assert_eq!(
            s,
            "1\n00:00:00,000 --> 00:00:00,500\n<i>¿Tú & yo?</i>\narriba\n\n\
             2\n00:59:29,750 --> 00:59:31,500\na < b\n\n"
        );
        let v = mover(SRT, 0.0, -1.5, Formato::Vtt);
        assert!(
            v.starts_with("WEBVTT\n\n1\n00:00:00.000 --> 00:00:01.000\nAntes\n\n2\n00:00:28.500 ")
        );
        assert!(v.contains("<i>¿Tú &amp; yo?</i>\narriba") && v.contains("a &lt; b"));
    }

    #[test]
    fn de_unos_rotos_sale_lo_que_se_entiende() {
        assert_eq!(mover("", 0.0, 0.0, Formato::Vtt), "WEBVTT\n\n");
        let raros = "1\n99999999999:00:00,000 --> x\nno\n\n00:00:01,0 --> 00:00:02,000\nno\n\n\
             00:00:03,000 --> 00:00:04,000 X1:0\n<ñ\n{\n\n";
        let s = mover(raros, 0.0, 0.0, Formato::Srt);
        assert_eq!(s, "1\n00:00:03,000 --> 00:00:04,000\n<ñ\n{\n\n");
    }
}
