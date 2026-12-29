use undaload_sources::adaptadores::fecha;

use super::*;

/// Una carpeta personal de mentira, que se borra al acabar.
struct Casa(PathBuf);

impl Casa {
    fn nueva(nombre: &str) -> Self {
        let casa = std::env::temp_dir().join(format!(
            "undaload-prueba-de-otras-{nombre}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&casa);
        std::fs::create_dir_all(&casa).expect("carpeta");
        Self(casa)
    }

    fn poner(&self, donde: &str, que: &[u8]) -> PathBuf {
        let ruta = self.0.join(donde);
        std::fs::create_dir_all(ruta.parent().expect("carpeta")).expect("carpeta");
        std::fs::write(&ruta, que).expect("escribir");
        ruta
    }

    fn base(&self, donde: &str, sql: &str) {
        let ruta = self.poner(donde, b"");
        let db = rusqlite::Connection::open(ruta).expect("base");
        db.execute_batch(sql).expect("tablas");
    }

    /// Como la guardan las apps: en binario.
    fn propiedades(&self, donde: &str, dentro: &str) {
        let xml = format!(
            "<?xml version=\"1.0\"?><!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
             \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\"><plist version=\"1.0\">{dentro}</plist>"
        );
        let ruta = self.poner(donde, xml.as_bytes());
        let hecho = std::process::Command::new("/usr/bin/plutil")
            .args(["-convert", "binary1"])
            .arg(ruta)
            .status()
            .expect("plutil");
        assert!(hecho.success());
    }
}

impl Drop for Casa {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const SOPORTE: &str = "Library/Application Support";

fn de(leidas: &[Leida], app: App) -> &DeUna {
    let suya = leidas.iter().find(|(a, _)| *a == app).expect("esa app");
    suya.1.as_ref().expect("leída")
}

#[test]
fn solo_se_mira_la_carpeta_de_una_persona() {
    let suya = Path::new("/Users/yo/Library/Application Support");
    assert_eq!(casa_de(suya), Some(Path::new("/Users/yo")));
    assert_eq!(casa_de(Path::new("/tmp/prueba")), None);
}

#[test]
fn de_mpv_se_sabe_por_donde_se_iba_aunque_solo_apunte_una_huella() {
    let casa = Casa::nueva("mpv");
    let conocido = PathBuf::from("/v/Silo S01E03.mkv");
    let apunte = |ruta: &str, que: &str| {
        let huella = vistos::huella(ruta.as_bytes());
        casa.poner(&format!(".config/mpv/watch_later/{huella}"), que.as_bytes());
    };
    assert!(hay(&casa.0).is_empty(), "sin nada no se ofrece");
    apunte("/v/Silo S01E03.mkv", "start=1390.500000\nvolume=80\n");
    apunte(
        "/otro/Metropolis (1927).mkv",
        "# /otro/Metropolis (1927).mkv\nstart=60\n",
    );
    apunte("/v/no se sabe.mkv", "start=33\n");
    apunte("/v", "# redirect entry\n");
    assert_eq!(hay(&casa.0), [App::Mpv]);
    let leidas = leer(&casa.0, std::slice::from_ref(&conocido));
    let suyo = de(&leidas, App::Mpv);
    let punto = |r: &Path| suyo.puntos.iter().find(|p| p.ruta == r).map(|p| p.segundo);
    assert_eq!(punto(&conocido), Some(1390.5));
    assert_eq!(punto(Path::new("/otro/Metropolis (1927).mkv")), Some(60.0));
    assert_eq!((suyo.puntos.len(), suyo.sin_reconocer), (2, 1));
}

#[test]
fn de_iina_el_historial_dice_que_video_es_y_cuanto_dura() {
    let casa = Casa::nueva("iina");
    casa.poner(
        &format!("{SOPORTE}/com.colliderli.iina/watch_later/ABCDEF"),
        b"start=600\n",
    );
    let uid = |n: u8| format!("<dict><key>CF$UID</key><integer>{n}</integer></dict>");
    casa.propiedades(
        &format!("{SOPORTE}/com.colliderli.iina/history.plist"),
        &format!(
            "<dict><key>$version</key><integer>100000</integer>\
             <key>$top</key><dict><key>root</key>{raiz}</dict>\
             <key>$objects</key><array><string>$null</string>\
             <dict><key>NS.objects</key><array>{uno}</array></dict>\
             <dict><key>IINAPHMpvmd5</key>{md5}<key>IINAPHUrl</key>{url}\
             <key>IINAPHDuration</key><real>5400</real><key>IINAPHDate</key>{fecha}</dict>\
             <string>abcdef</string>\
             <dict><key>NS.base</key>{nada}<key>NS.relative</key>{relativa}</dict>\
             <dict><key>NS.time</key><real>788918400</real></dict>\
             <string>file:///v/La%20r%C3%ADa%20(1931).mkv</string></array></dict>",
            raiz = uid(1),
            uno = uid(2),
            md5 = uid(3),
            url = uid(4),
            fecha = uid(5),
            nada = uid(0),
            relativa = uid(6),
        ),
    );
    let leidas = leer(&casa.0, &[]);
    let [punto] = &de(&leidas, App::Iina).puntos[..] else {
        panic!("uno");
    };
    assert_eq!(punto.ruta, Path::new("/v/La ría (1931).mkv"));
    assert_eq!((punto.segundo, punto.duracion), (600.0, Some(5400.0)));
}

#[test]
fn de_vlc_salen_los_archivos_y_lo_ultimo_va_antes() {
    let casa = Casa::nueva("vlc");
    casa.propiedades(
        "Library/Preferences/org.videolan.vlc.plist",
        "<dict><key>recentlyPlayedMedia</key><dict>\
         <key>file:///v/uno.mkv</key><integer>300</integer>\
         <key>file:///v/dos.mkv</key><integer>900</integer>\
         <key>https://ejemplo.org/tres.mp4</key><integer>10</integer></dict>\
         <key>recentlyPlayedMediaList</key><array><string>file:///v/uno.mkv</string>\
         <string>https://ejemplo.org/tres.mp4</string><string>file:///v/dos.mkv</string></array></dict>",
    );
    let leidas = leer(&casa.0, &[]);
    let puntos = &de(&leidas, App::Vlc).puntos;
    let dicho: Vec<_> = puntos
        .iter()
        .map(|p| (p.ruta.to_str().expect("ruta"), p.segundo))
        .collect();
    assert_eq!(dicho, [("/v/dos.mkv", 900.0), ("/v/uno.mkv", 300.0)]);
    assert!(puntos[0].cuando > puntos[1].cuando);
}

#[test]
fn de_kodi_lo_visto_y_lo_que_se_dejo_a_medias_sin_decir_de_que_servidor() {
    let casa = Casa::nueva("kodi");
    let tablas = "CREATE TABLE path (idPath INTEGER PRIMARY KEY, strPath TEXT);
        CREATE TABLE files (idFile INTEGER PRIMARY KEY, idPath INTEGER, strFilename TEXT,
                            playCount INTEGER, lastPlayed TEXT);
        CREATE TABLE bookmark (idFile INTEGER, timeInSeconds DOUBLE, totalTimeInSeconds DOUBLE, type INTEGER);
        INSERT INTO path VALUES (1, '/v/'), (2, 'smb://yo:clave@casa/cine/');
        INSERT INTO files VALUES (1, 1, 'uno.mkv', 2, '2026-12-20 21:00:00'),
                                 (2, 2, 'Metropolis (1927).mkv', NULL, '2026-12-21 21:00:00'),
                                 (3, 1, 'nunca.mkv', NULL, NULL);
        INSERT INTO bookmark VALUES (2, 1200.0, 9000.0, 1), (3, 40.0, 90.0, 0);";
    casa.base(
        &format!("{SOPORTE}/Kodi/userdata/Database/MyVideos131.db"),
        tablas,
    );
    casa.poner(
        &format!("{SOPORTE}/Kodi/userdata/Database/MyVideos99.db"),
        b"de antes",
    );
    let leidas = leer(&casa.0, &[]);
    let suyo = de(&leidas, App::Kodi);
    assert_eq!(suyo.vistos.len(), 1);
    assert_eq!(suyo.vistos[0].que, Que::Archivo("/v/uno.mkv".into()));
    assert!(suyo.vistos[0].cuando > 1_766_000_000);
    let [punto] = &suyo.puntos[..] else {
        panic!("uno")
    };
    assert_eq!(punto.ruta, Path::new("Metropolis (1927).mkv"));
    assert_eq!(punto.duracion, Some(9000.0));
}

#[test]
fn de_calibre_los_subrayados_en_su_orden_y_por_donde_se_iba() {
    let casa = Casa::nueva("calibre");
    let suya = casa.0.join("Libros de calibre");
    casa.poner(
        "Library/Preferences/calibre/global.py.json",
        format!("{{\"library_path\": {:?}}}", suya.display().to_string()).as_bytes(),
    );
    casa.base(
        "Libros de calibre/metadata.db",
        r#"CREATE TABLE books (id INTEGER PRIMARY KEY, title TEXT, path TEXT);
        CREATE TABLE authors (id INTEGER PRIMARY KEY, name TEXT);
        CREATE TABLE books_authors_link (book INTEGER, author INTEGER);
        CREATE TABLE data (book INTEGER, format TEXT, name TEXT);
        CREATE TABLE annotations (id INTEGER PRIMARY KEY, book INTEGER, format TEXT, annot_type TEXT, annot_data TEXT);
        CREATE TABLE last_read_positions (book INTEGER, format TEXT, epoch REAL, pos_frac REAL);
        INSERT INTO books VALUES (1, 'El faro', 'Ana Ria/El faro (1)');
        INSERT INTO authors VALUES (1, 'Ría| Ana');
        INSERT INTO books_authors_link VALUES (1, 1);
        INSERT INTO data VALUES (1, 'EPUB', 'El faro - Ana Ria');
        INSERT INTO last_read_positions VALUES (1, 'EPUB', 1, 0.1), (1, 'EPUB', 2, 0.4);
        INSERT INTO annotations VALUES
          (1, 1, 'EPUB', 'highlight', '{"highlighted_text":"el segundo","spine_index":2,"start_cfi":"/2/4[c10]/1:5"}'),
          (2, 1, 'EPUB', 'highlight', '{"highlighted_text":"el primero","notes":"una nota","spine_index":2,"start_cfi":"/2/2/1:90","style":{"which":"blue"},"timestamp":"2026-12-20T10:00:00.000Z"}'),
          (3, 1, 'EPUB', 'highlight', '{"removed":true,"highlighted_text":"quitado"}'),
          (4, 1, 'EPUB', 'bookmark', '{"title":"una señal"}');"#,
    );
    let leidas = leer(&casa.0, &[]);
    let [libro] = &de(&leidas, App::Calibre).libros[..] else {
        panic!("uno")
    };
    assert_eq!(
        (libro.titulo.as_str(), libro.autor.as_str()),
        ("El faro", "Ría, Ana")
    );
    assert_eq!(libro.parte, Some(0.4));
    assert_eq!(
        libro.ruta,
        Some(suya.join("Ana Ria/El faro (1)/El faro - Ana Ria.epub"))
    );
    let dicho: Vec<&str> = libro.subrayados.iter().map(|x| x.dice.as_str()).collect();
    assert_eq!(dicho, ["el primero", "el segundo"]);
    let primero = &libro.subrayados[0];
    assert_eq!(
        (primero.nota.as_str(), primero.tinta),
        ("una nota", Tinta::Azul)
    );
    assert_eq!(Some(primero.cuando), fecha("2026-12-20T10:00:00Z"));
}

const KOREADER: &str = r#"-- /mnt/onboard/El faro.sdr/metadata.epub.lua
return {
    ["annotations"] = {
        [1] = {
            ["datetime"] = "2026-12-20 10:00:00",
            ["drawer"] = "lighten",
            ["color"] = "green",
            ["note"] = "con \"comillas\"",
            ["page"] = "/body/DocFragment[3]/body/p[2]/text().0",
            ["text"] = "la ven los que\
se han perdido",
        },
        [2] = {
            ["datetime"] = "2026-12-20 11:00:00",
            ["text"] = "en la página 5",
        },
    },
    ["doc_props"] = {
        ["authors"] = "Ana Ría",
        ["title"] = "El faro",
    },
    ["font_size"] = -1.5,
    ["percent_finished"] = 0.25,
    ["summary"] = {},
    ["vacio"] = nil,
}
"#;

#[test]
fn de_koreader_lo_que_esta_junto_a_cada_libro() {
    let casa = Casa::nueva("koreader");
    let libro = casa.poner("Libros/El faro.epub", b"x");
    casa.poner("Libros/El faro.sdr/metadata.epub.lua", KOREADER.as_bytes());
    casa.poner("Libros/Roto.sdr/metadata.epub.lua", b"return { [\"a\"] = {");
    let leidas = leer(&casa.0, std::slice::from_ref(&libro));
    let [suyo] = &de(&leidas, App::KoReader).libros[..] else {
        panic!("uno")
    };
    assert_eq!((suyo.titulo.as_str(), suyo.parte), ("El faro", Some(0.25)));
    assert_eq!(suyo.ruta.as_deref(), Some(libro.as_path()));
    let [x] = &suyo.subrayados[..] else {
        panic!("la señal no es un subrayado")
    };
    assert_eq!(x.dice, "la ven los que\nse han perdido");
    assert_eq!(
        (x.nota.as_str(), x.tinta),
        ("con \"comillas\"", Tinta::Verde)
    );
    // Lo mismo, eligiendo la carpeta del lector.
    let del_lector = de_un_archivo(&casa.0).expect("algo");
    assert_eq!(
        (del_lector.app, del_lector.libros.len()),
        (App::KoReader, 1)
    );
}

#[test]
fn de_un_kindle_cada_nota_va_con_su_subrayado_en_cualquier_idioma() {
    let suyo = leidos::recortes(
        "\u{feff}El faro (Ría, Ana)\r\n- Tu subrayado en la página 5 | posición 100-102 | Añadido el lunes\r\n\r\nla ven los que\r\n==========\r\n\
         El faro (Ría, Ana)\r\n- Tu subrayado en la página 5 | posición 100-104 | Añadido el lunes\r\n\r\nla ven los que se han perdido\r\n==========\r\n\
         El faro (Ría, Ana)\r\n- Tu nota en la página 5 | posición 104 | Añadido el lunes\r\n\r\nqué verdad\r\n==========\r\n\
         El faro (Ría, Ana)\r\n- Tu marcador en la página 9 | posición 200 | Añadido el lunes\r\n\r\n\r\n==========\r\n\
         三体 (刘慈欣)\r\n- 您在位置 #1406-8的标注 | 添加于 2026年12月20日\r\n\r\n黑暗森林\r\n==========\r\n",
    );
    let [faro, otro] = &suyo.libros[..] else {
        panic!("dos libros")
    };
    assert_eq!(
        (faro.titulo.as_str(), faro.autor.as_str()),
        ("El faro", "Ría, Ana")
    );
    let [x] = &faro.subrayados[..] else {
        panic!("alargarlo no lo repite, y una señal no cuenta")
    };
    assert_eq!(
        (x.dice.as_str(), x.nota.as_str()),
        ("la ven los que se han perdido", "qué verdad")
    );
    assert_eq!(
        (otro.titulo.as_str(), otro.autor.as_str()),
        ("三体", "刘慈欣")
    );
}

#[test]
fn de_un_kindle_una_palabra_suelta_no_se_pierde_porque_salga_en_otra_frase() {
    let uno = |sitio: &str, dice: &str| {
        format!(
            "El faro (Ría, Ana)\r\n- Tu subrayado en la posición {sitio} | Añadido el lunes\r\n\r\n{dice}\r\n==========\r\n"
        )
    };
    let suyo = leidos::recortes(
        &[
            uno("10-10", "mar"),
            uno("100-102", "la mar estaba en calma"),
            uno("900-900", "calma"),
            // Este sí es el segundo, alargado.
            uno("100-104", "la mar estaba en calma y sin luna"),
            // Un sitio que no cabe en ningún libro no tira lo demás.
            uno("18446744073709551615-9", "lejos"),
        ]
        .concat(),
    );
    let dicen: Vec<&str> = suyo.libros[0]
        .subrayados
        .iter()
        .map(|x| x.dice.as_str())
        .collect();
    assert_eq!(
        dicen,
        ["mar", "la mar estaba en calma y sin luna", "calma", "lejos"]
    );
}

#[test]
fn una_biblioteca_de_calibre_rota_no_deja_sin_traer_las_demas() {
    let casa = Casa::nueva("calibre-rota");
    let (buena, rota) = (casa.0.join("Buena"), casa.0.join("Rota"));
    let ajustes = "Library/Preferences/calibre";
    casa.poner(
        &format!("{ajustes}/global.py.json"),
        format!("{{\"library_path\": {:?}}}", rota.display().to_string()).as_bytes(),
    );
    casa.poner("Rota/metadata.db", b"esto no es una base");
    assert!(
        leer(&casa.0, &[])
            .iter()
            .any(|(app, suyo)| *app == App::Calibre && suyo.is_err()),
        "si es la única, se dice"
    );
    casa.poner(
        &format!("{ajustes}/gui.json"),
        format!(
            "{{\"library_usage_stats\": {{{:?}: 1}}}}",
            buena.display().to_string()
        )
        .as_bytes(),
    );
    casa.base(
        "Buena/metadata.db",
        r#"CREATE TABLE books (id INTEGER PRIMARY KEY, title TEXT, path TEXT);
        CREATE TABLE authors (id INTEGER PRIMARY KEY, name TEXT);
        CREATE TABLE books_authors_link (book INTEGER, author INTEGER);
        CREATE TABLE data (book INTEGER, format TEXT, name TEXT);
        CREATE TABLE annotations (id INTEGER PRIMARY KEY, book INTEGER, format TEXT, annot_type TEXT, annot_data TEXT);
        CREATE TABLE last_read_positions (book INTEGER, format TEXT, epoch REAL, pos_frac REAL);
        INSERT INTO books VALUES (1, 'El faro', 'Ana Ria/El faro (1)');
        INSERT INTO last_read_positions VALUES (1, 'EPUB', 1, 0.4);"#,
    );
    let leidas = leer(&casa.0, &[]);
    assert_eq!(de(&leidas, App::Calibre).libros.len(), 1);
}

#[test]
fn de_libros_y_podcasts_lo_que_tienen_y_no_lo_que_siguen_por_su_cuenta() {
    let casa = Casa::nueva("apple");
    assert!(leer_de_apple(&casa.0).is_empty(), "sin usarlos no hay nada");
    let libros = "Library/Containers/com.apple.iBooksX/Data/Documents";
    casa.base(
        &format!("{libros}/BKLibrary/BKLibrary-1-091020131601.sqlite"),
        "CREATE TABLE ZBKLIBRARYASSET (ZASSETID TEXT, ZTITLE TEXT, ZAUTHOR TEXT, ZREADINGPROGRESS FLOAT);
         INSERT INTO ZBKLIBRARYASSET VALUES ('A', 'El faro', 'Ana Ría', 0.5), ('B', 'Sin abrir', NULL, 0.0);",
    );
    casa.base(
        &format!("{libros}/AEAnnotation/AEAnnotation_v10312011_1727_local.sqlite"),
        "CREATE TABLE ZAEANNOTATION (Z_PK INTEGER PRIMARY KEY, ZANNOTATIONASSETID TEXT, ZANNOTATIONSELECTEDTEXT TEXT,
             ZANNOTATIONNOTE TEXT, ZANNOTATIONSTYLE INTEGER, ZANNOTATIONCREATIONDATE TIMESTAMP,
             ZANNOTATIONDELETED INTEGER, ZPLLOCATIONRANGESTART INTEGER);
         INSERT INTO ZAEANNOTATION VALUES
             (1, 'A', 'el segundo', NULL, 3, 788918400.0, 0, 20), (2, 'A', 'el primero', 'nota', 2, 788918400.0, 0, 10),
             (3, 'A', 'quitado', NULL, 1, 1.0, 1, 5), (4, 'A', NULL, NULL, 0, 1.0, 0, 1),
             (5, 'Z', 'de uno que ya no está', NULL, 1, 1.0, 0, 1);",
    );
    casa.base(
        "Library/Group Containers/243LU875E5.groups.com.apple.podcasts/Documents/MTLibrary.sqlite",
        "CREATE TABLE ZMTPODCAST (ZTITLE TEXT, ZAUTHOR TEXT, ZFEEDURL TEXT, ZUPDATEDFEEDURL TEXT, ZIMAGEURL TEXT,
             ZSUBSCRIBED INTEGER, ZISIMPLICITLYFOLLOWED INTEGER);
         INSERT INTO ZMTPODCAST VALUES
             ('Marea', 'Ana', 'https://a.org/viejo', 'https://a.org/nuevo', NULL, 1, 0),
             ('Por su cuenta', 'Leo', 'https://b.org/c', NULL, NULL, 1, 1),
             ('Dejado', 'Eva', 'https://c.org/c', NULL, NULL, 0, 0);
         CREATE TABLE ZMTEPISODE (ZTITLE TEXT, ZENCLOSUREURL TEXT, ZPLAYHEAD FLOAT, ZDURATION FLOAT,
             ZLASTDATEPLAYED TIMESTAMP, ZPLAYSTATE INTEGER);
         INSERT INTO ZMTEPISODE VALUES ('A medias', 'https://a.org/1.mp3', 700.0, 3600.0, 788918400.0, 1),
             ('Oído', 'https://a.org/0.mp3', 10.0, 3600.0, 1.0, 0);",
    );
    let leidas = leer_de_apple(&casa.0);
    let [libro] = &de(&leidas, App::Libros).libros[..] else {
        panic!("uno")
    };
    assert_eq!((libro.titulo.as_str(), libro.parte), ("El faro", Some(0.5)));
    let dicho: Vec<_> = libro
        .subrayados
        .iter()
        .map(|x| (x.dice.as_str(), x.tinta))
        .collect();
    assert_eq!(
        dicho,
        [("el primero", Tinta::Azul), ("el segundo", Tinta::Amarillo)]
    );
    assert_eq!(
        Some(libro.subrayados[0].cuando),
        fecha("2026-01-01T00:00:00Z")
    );
    let suyo = de(&leidas, App::Podcasts);
    let canales: Vec<&str> = suyo.programas.iter().map(|p| p.canal.as_str()).collect();
    assert_eq!(canales, ["https://a.org/nuevo"]);
    assert_eq!(suyo.oidos.len(), 1);
    assert_eq!(suyo.oidos[0].titulo, "A medias");
}

#[test]
fn una_lista_de_podcast_trae_los_canales_y_nada_que_no_sea_de_internet() {
    let casa = Casa::nueva("opml");
    let ruta = casa.poner(
        "pódcast.opml",
        br#"<?xml version="1.0"?><opml version="2.0"><body><outline text="Carpeta">
        <outline type="rss" text="Marea" xmlUrl="https://a.org/c"/><outline text="Otra vez" xmlUrl="https://a.org/c"/>
        <outline text="Malo" xmlUrl="file:///etc/passwd"/></outline></body></opml>"#,
    );
    assert!(lo_parece(&ruta));
    let suyo = de_un_archivo(&ruta).expect("lista");
    assert_eq!(suyo.programas.len(), 1);
    assert_eq!(suyo.programas[0].titulo, "Marea");
    let ajeno = casa.poner("notas.txt", b"cualquier cosa");
    assert!(!lo_parece(&ajeno));
    assert!(de_un_archivo(&ajeno).is_err());
}

#[test]
fn de_trakt_letterboxd_e_imdb_lo_visto_y_no_lo_que_se_queria_ver() {
    use std::io::Write as _;
    let casa = Casa::nueva("webs");
    let trakt = casa.0.join("trakt.zip");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&trakt).expect("zip"));
    let opciones = zip::write::SimpleFileOptions::default();
    for (nombre, dentro) in [
        (
            "watched-movies.json",
            r#"[{"plays":1,"last_watched_at":"2026-01-02T03:04:05.000Z","movie":{"title":"Metropolis","year":1927,"ids":{"imdb":"tt0017136"}}}]"#,
        ),
        (
            "watched-shows.json",
            r#"[{"show":{"title":"Silo","year":2023,"ids":{}},"seasons":[{"number":1,"episodes":[{"number":3,"last_watched_at":"2026-02-01T00:00:00Z"}]}]}]"#,
        ),
        (
            "watchlist.json",
            r#"[{"listed_at":"2026-01-01T00:00:00Z","type":"movie","movie":{"title":"Por ver","year":2000}}]"#,
        ),
    ] {
        zip.start_file(nombre, opciones).expect("entrada");
        zip.write_all(dentro.as_bytes()).expect("dentro");
    }
    zip.finish().expect("zip");
    let suyo = de_un_archivo(&trakt).expect("trakt");
    assert_eq!((suyo.app, suyo.vistos.len()), (App::Trakt, 2));
    assert_eq!(
        suyo.vistos[1].que,
        Que::Pelicula {
            titulo: "Metropolis".into(),
            año: Some(1927),
            imdb: Some("tt0017136".into()),
        }
    );
    assert!(matches!(
        suyo.vistos[0].que,
        Que::Episodio {
            temporada: 1,
            episodio: 3,
            ..
        }
    ));

    let diario = casa.poner(
        "watched.csv",
        "Date,Name,Year,Letterboxd URI\n2026-01-02,\"La ría, en 1920\",1920,https://boxd.it/a\n"
            .as_bytes(),
    );
    let suyo = de_un_archivo(&diario).expect("letterboxd");
    assert_eq!(suyo.app, App::Letterboxd);
    assert!(
        matches!(&suyo.vistos[0].que, Que::Pelicula { titulo, .. } if titulo == "La ría, en 1920")
    );

    let notas = casa.poner(
        "ratings.csv",
        b"Const,Your Rating,Date Rated,Title,Title Type,Year\ntt0017136,9,2026-01-02,Metropolis,Movie,1927\ntt14688458,8,2026-01-02,Silo,TV Series,2023\n",
    );
    let suyo = de_un_archivo(&notas).expect("imdb");
    assert_eq!((suyo.app, suyo.vistos.len()), (App::Imdb, 1));
}

#[test]
fn de_apple_music_las_canciones_con_lo_suyo_y_sus_listas() {
    let casa = Casa::nueva("apple-music");
    let suena = casa.poner("Música/Uno.mp3", b"x");
    let url = format!("file://{}", suena.display()).replace('ú', "%C3%BA");
    let biblioteca = format!(
        "<?xml version=\"1.0\"?><!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
         \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\"><plist version=\"1.0\"><dict><key>Tracks</key><dict>\
         <key>7</key><dict><key>Track ID</key><integer>7</integer><key>Name</key><string>Uno</string>\
         <key>Total Time</key><integer>61500</integer><key>Play Count</key><integer>3</integer>\
         <key>Play Date UTC</key><date>2025-01-02T00:00:00Z</date><key>Rating</key><integer>100</integer>\
         <key>Location</key><string>{url}</string></dict></dict><key>Playlists</key><array><dict>\
         <key>Name</key><string>Verano</string><key>Playlist Items</key><array><dict><key>Track ID</key>\
         <integer>7</integer></dict></array></dict></array></dict></plist>"
    );
    let ruta = casa.poner("Biblioteca.xml", biblioteca.as_bytes());
    assert!(lo_parece(&ruta));
    let suyo = de_un_archivo(&ruta).expect("se lee");
    let esperada = Cancion {
        titulo: "Uno".into(),
        duracion: 61.5,
        ruta: Some(suena),
        veces: 3,
        ultima: fecha("2025-01-02T00:00:00Z").expect("fecha"),
        estrellas: Some(5),
        ..Cancion::default()
    };
    assert_eq!(
        (suyo.app, suyo.canciones),
        (App::AppleMusic, vec![esperada])
    );
    assert_eq!(
        suyo.listas,
        [ListaDeMusica {
            nombre: "Verano".into(),
            canciones: vec![0],
        }]
    );
    // Los ajustes de cualquier app también son una lista de propiedades.
    let otra = casa.poner(
        "otra.xml",
        b"<plist><dict><key>a</key><true/></dict></plist>",
    );
    assert!(de_un_archivo(&otra).is_err());
}

#[test]
fn una_copia_de_la_base_de_otra_app_no_se_queda_por_ahi() {
    let casa = Casa::nueva("copia");
    casa.base("suya.db", "CREATE TABLE uno (a, b);");
    let copia = base::Copia::de(&casa.0.join("suya.db")).expect("copia");
    assert_eq!(copia.columnas("uno").expect("columnas").len(), 2);
    assert!(copia.columnas("no hay").expect("columnas").is_empty());
    let ruta = PathBuf::from(copia.db.path().expect("ruta"));
    assert!(ruta.is_file());
    drop(copia);
    assert!(!ruta.exists());
}
