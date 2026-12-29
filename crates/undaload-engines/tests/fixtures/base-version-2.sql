-- Base de la versión 2 tal como la creaba la app: el SQL sale de su `crear_esquema`, sin retocar.
-- Los datos son inventados; hay algo en todas sus tablas.
BEGIN TRANSACTION;
CREATE TABLE ajustes_torrent (
    infohash TEXT PRIMARY KEY,
    regla TEXT NOT NULL DEFAULT 'general',
    ratio REAL,
    tiempo INTEGER,
    bajada INTEGER,
    subida INTEGER,
    publicos TEXT NOT NULL DEFAULT '[]',
    subido INTEGER NOT NULL DEFAULT 0
, nombre TEXT);
INSERT INTO "ajustes_torrent" VALUES('cccccccccccccccccccccccccccccccccccccccc','propia',2.0,3600,NULL,51200,'["udp://publico.ejemplo.org:80/announce"]',777,NULL);
CREATE TABLE analisis (
    infohash TEXT PRIMARY KEY,
    terminado INTEGER NOT NULL DEFAULT 0,
    esperados INTEGER NOT NULL DEFAULT 0,
    mirados INTEGER NOT NULL DEFAULT 0,
    errores TEXT NOT NULL DEFAULT '[]',
    actualizado_at INTEGER NOT NULL
);
INSERT INTO "analisis" VALUES('cccccccccccccccccccccccccccccccccccccccc',1,1,1,'[]',1766000000);
CREATE TABLE cache_veredictos (
    sha256 TEXT PRIMARY KEY,
    veredicto TEXT NOT NULL,
    fuentes TEXT NOT NULL,
    creado_at INTEGER NOT NULL
);
INSERT INTO "cache_veredictos" VALUES('aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa','limpio','clamscan',1766000000);
INSERT INTO "cache_veredictos" VALUES('bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb','malware','yara',1766000000);
CREATE TABLE compartidas (
    infohash TEXT PRIMARY KEY,
    desde_unix INTEGER NOT NULL
);
INSERT INTO "compartidas" VALUES('cccccccccccccccccccccccccccccccccccccccc',1766000000);
CREATE TABLE compartidos_propios (
    infohash TEXT PRIMARY KEY,
    carpeta_ed2k TEXT,
    enlace_ed2k TEXT
);
INSERT INTO "compartidos_propios" VALUES('eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee',NULL,'ed2k://|file|obra.txt|2048|00000000000000000000000000000000|/');
CREATE TABLE completadas (
    infohash TEXT PRIMARY KEY,
    fecha_unix INTEGER NOT NULL
);
INSERT INTO "completadas" VALUES('cccccccccccccccccccccccccccccccccccccccc',1766000000);
CREATE TABLE downloads (
    infohash TEXT PRIMARY KEY,
    nombre TEXT NOT NULL,
    motor TEXT NOT NULL,
    estado TEXT NOT NULL,
    progreso REAL NOT NULL DEFAULT 0,
    tamano INTEGER,
    ruta TEXT
);
INSERT INTO "downloads" VALUES('cccccccccccccccccccccccccccccccccccccccc','Sintel (2010) ñ','rqbit','completada',100.0,129302391,'/Users/ana/Downloads/Undaload/Sintel');
INSERT INTO "downloads" VALUES('dddddddddddddddddddddddddddddddddddddddd','Metropolis','directa','pausada',42.5,NULL,NULL);
INSERT INTO "downloads" VALUES('eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee','Obra propia','rqbit','completada',100.0,2048,'/Users/ana/obra');
CREATE TABLE identidades_v2 (
    infohash TEXT PRIMARY KEY,
    v2 TEXT NOT NULL UNIQUE
);
INSERT INTO "identidades_v2" VALUES('cccccccccccccccccccccccccccccccccccccccc','ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff');
CREATE TABLE prioridad_archivo (
    infohash TEXT PRIMARY KEY,
    indice INTEGER NOT NULL,
    seleccion_previa_json TEXT,
    indices_json TEXT
);
INSERT INTO "prioridad_archivo" VALUES('cccccccccccccccccccccccccccccccccccccccc',1,'[0,1]','[1]');
CREATE TABLE selecciones (
    infohash TEXT PRIMARY KEY,
    indices_json TEXT NOT NULL
);
INSERT INTO "selecciones" VALUES('cccccccccccccccccccccccccccccccccccccccc','[0,2]');
CREATE TABLE sin_remedio (
    infohash TEXT PRIMARY KEY,
    resumen_json TEXT NOT NULL
);
INSERT INTO "sin_remedio" VALUES('dddddddddddddddddddddddddddddddddddddddd','{"nota":"x"}');
CREATE TABLE trafico (
    hora_unix INTEGER PRIMARY KEY,
    bajado INTEGER NOT NULL DEFAULT 0,
    subido INTEGER NOT NULL DEFAULT 0
);
INSERT INTO "trafico" VALUES(1765998000,1000,200);
INSERT INTO "trafico" VALUES(1766001600,5,7);
CREATE TABLE trafico_cursores (
    clave TEXT PRIMARY KEY,
    bajado INTEGER NOT NULL DEFAULT 0,
    subido INTEGER NOT NULL DEFAULT 0
);
INSERT INTO "trafico_cursores" VALUES('rqbit:cccccccccccccccccccccccccccccccccccccccc',1000,200);
CREATE TABLE veredictos (
    infohash TEXT NOT NULL,
    archivo TEXT NOT NULL,
    veredicto TEXT NOT NULL,
    escaner TEXT NOT NULL,
    creado_at INTEGER NOT NULL,
    PRIMARY KEY (infohash, archivo)
);
INSERT INTO "veredictos" VALUES('cccccccccccccccccccccccccccccccccccccccc','Sintel/Sintel.mp4','limpio','clamscan',1766000000);
INSERT INTO "veredictos" VALUES('eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee','obra.txt','limpio','clamscan',1766000001);
INSERT INTO "veredictos" VALUES('dddddddddddddddddddddddddddddddddddddddd','malo.exe','malware','yara',1766000002);
CREATE TABLE vistas (
    infohash TEXT NOT NULL,
    indice INTEGER NOT NULL,
    segundo REAL NOT NULL,
    retraso REAL NOT NULL DEFAULT 0,
    orden INTEGER NOT NULL,
    PRIMARY KEY (infohash, indice)
);
INSERT INTO "vistas" VALUES('cccccccccccccccccccccccccccccccccccccccc',0,61.5,0.25,4);
CREATE TABLE webseeds (
    infohash TEXT PRIMARY KEY,
    urls_json TEXT NOT NULL
);
INSERT INTO "webseeds" VALUES('cccccccccccccccccccccccccccccccccccccccc','["https://ejemplo.org/sintel/"]');
COMMIT;
PRAGMA user_version = 2;
