//! Puente con RASTER (la app de juegos en la pared de Mamut Herd).
//!
//! RASTER abre Sonora con `--raster=<archivo>`: Sonora arranca sin mostrar la
//! ventana (queda sonando en la bandeja) y abre un puente HTTP chiquito solo en
//! 127.0.0.1, en un puerto libre. Escribe en `<archivo>` el puerto, una clave que
//! cambia en cada arranque y su pid. RASTER pregunta qué suena y manda órdenes
//! (pausa, siguiente, volumen, mostrar la ventana) con esa clave en el encabezado
//! `x-raster`. Nada sale de este computador y sin la clave no responde.
//!
//! Sin dependencias nuevas: `std::net` y un HTTP mínimo (una petición por conexión).

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::{Value, json};
use sonora_audio::PlaybackState;
use tauri::{AppHandle, Manager};

use crate::player::Player;

/// Prefijo del argumento con el que RASTER abre Sonora.
const ARG: &str = "--raster=";
/// Encabezado con la clave.
const KEY_HEADER: &str = "x-raster";
/// Lo más largo que se acepta de una petición (no hay cuerpos grandes).
const MAX_REQUEST: usize = 8 * 1024;

static ACTIVE: AtomicBool = AtomicBool::new(false);
static BRIDGE: OnceLock<(u16, String)> = OnceLock::new();

/// ¿Sonora corre para RASTER? (Arranca oculto y cerrar la ventana solo la esconde.)
pub fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

/// El archivo que pidió RASTER, si vino `--raster=<archivo>` en los argumentos.
pub fn requested<I, S>(args: I) -> Option<PathBuf>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    args.into_iter()
        .find_map(|a| a.as_ref().strip_prefix(ARG).map(PathBuf::from))
        .filter(|p| !p.as_os_str().is_empty())
}

/// Marca el modo RASTER antes de crear la ventana (para no mostrarla al arrancar).
pub fn mark_from_env() {
    if requested(std::env::args()).is_some() {
        ACTIVE.store(true, Ordering::Relaxed);
    }
}

/// Abre el puente (una sola vez) y escribe el archivo para RASTER. Si Sonora ya
/// estaba abierto, la segunda llamada solo vuelve a escribir el archivo.
pub fn start(app: &AppHandle, file: PathBuf) {
    ACTIVE.store(true, Ordering::Relaxed);
    if let Some((port, key)) = BRIDGE.get() {
        write_file(&file, *port, key);
        return;
    }
    let listener = match TcpListener::bind(("127.0.0.1", 0)) {
        Ok(l) => l,
        Err(e) => {
            tracing::warn!("raster: cannot open the bridge: {e}");
            return;
        }
    };
    let port = match listener.local_addr() {
        Ok(a) => a.port(),
        Err(e) => {
            tracing::warn!("raster: no local address: {e}");
            return;
        }
    };
    let key = new_key();
    let _ = BRIDGE.set((port, key.clone()));
    write_file(&file, port, &key);
    tracing::info!(port, "raster: bridge open");
    let app = app.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            let app = app.clone();
            let key = key.clone();
            // Una conexión a la vez es suficiente (RASTER pregunta cada segundo),
            // pero en su hilo, para que una conexión colgada no trabe el puente.
            std::thread::spawn(move || {
                if let Err(e) = serve(&app, &key, stream) {
                    tracing::debug!("raster: request failed: {e}");
                }
            });
        }
    });
}

fn write_file(file: &PathBuf, port: u16, key: &str) {
    let body = json!({ "port": port, "key": key, "pid": std::process::id() }).to_string();
    // Se escribe aparte y se renombra: RASTER nunca lee un archivo a medias.
    let tmp = file.with_extension("tmp");
    let done = std::fs::write(&tmp, body).and_then(|()| std::fs::rename(&tmp, file));
    if let Err(e) = done {
        tracing::warn!("raster: cannot write {}: {e}", file.display());
    }
}

/// Clave de 128 bits con la semilla al azar de `RandomState` (sin dependencias nuevas).
fn new_key() -> String {
    let mut out = String::with_capacity(32);
    for i in 0..2u64 {
        let mut h = RandomState::new().build_hasher();
        h.write_u64(i);
        h.write_u128(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0),
        );
        h.write_u32(std::process::id());
        out.push_str(&format!("{:016x}", h.finish()));
    }
    out
}

/// Una petición ya leída.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Request {
    pub method: String,
    pub path: String,
    pub query: String,
    pub key: Option<String>,
}

/// Lee la línea de la petición y los encabezados (los cuerpos no se usan).
pub(crate) fn parse(reader: &mut impl BufRead) -> Option<Request> {
    let mut line = String::new();
    let mut read = 0usize;
    read += reader.read_line(&mut line).ok()?;
    let mut parts = line.split_whitespace();
    let method = parts.next()?.to_owned();
    let target = parts.next()?;
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let mut key = None;
    loop {
        let mut h = String::new();
        let n = reader.read_line(&mut h).ok()?;
        read += n;
        if n == 0 || read > MAX_REQUEST {
            return None;
        }
        let h = h.trim_end();
        if h.is_empty() {
            break;
        }
        if let Some((name, value)) = h.split_once(':')
            && name.trim().eq_ignore_ascii_case(KEY_HEADER)
        {
            key = Some(value.trim().to_owned());
        }
    }
    Some(Request {
        method,
        path: path.to_owned(),
        query: query.to_owned(),
        key,
    })
}

/// Compara la clave sin cortar en la primera diferencia.
fn same_key(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0u8, |acc, (x, y)| acc | (x ^ y))
            == 0
}

fn serve(app: &AppHandle, key: &str, stream: TcpStream) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    stream.set_write_timeout(Some(Duration::from_secs(2)))?;
    let mut reader = BufReader::new(stream.try_clone()?.take(MAX_REQUEST as u64));
    let mut out = stream;
    let Some(req) = parse(&mut reader) else {
        return respond(&mut out, 400, &json!({ "error": "bad request" }));
    };
    if !req.key.as_deref().is_some_and(|k| same_key(k, key)) {
        return respond(&mut out, 403, &json!({ "error": "forbidden" }));
    }
    let (status, body) = route(app, &req);
    respond(&mut out, status, &body)
}

fn route(app: &AppHandle, req: &Request) -> (u16, Value) {
    let player = app.try_state::<Arc<Player>>().map(|p| p.inner().clone());
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/estado") => match player {
            Some(p) => (200, state_json(&p)),
            None => (503, json!({ "error": "no audio" })),
        },
        ("POST", order) if order.starts_with("/orden/") => {
            let order = &order["/orden/".len()..];
            match run(app, player.as_ref(), order, &req.query) {
                Ok(()) => (200, json!({ "ok": true })),
                Err(e) => (400, json!({ "error": e })),
            }
        }
        _ => (404, json!({ "error": "not found" })),
    }
}

fn run(
    app: &AppHandle,
    player: Option<&Arc<Player>>,
    order: &str,
    query: &str,
) -> Result<(), &'static str> {
    let need = || player.ok_or("no audio");
    match order {
        "pausa" => need()?.toggle(),
        "siguiente" => need()?.next(),
        "anterior" => need()?.previous(),
        "volumen" => {
            let v = query_value(query, "v").ok_or("v")?;
            need()?.set_volume(v.clamp(0.0, 1.0));
        }
        "mostrar" => crate::tray::show_main(app),
        "esconder" => {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.hide();
            }
        }
        "salir" => app.exit(0),
        _ => return Err("unknown order"),
    }
    Ok(())
}

pub(crate) fn query_value(query: &str, name: &str) -> Option<f32> {
    query
        .split('&')
        .filter_map(|kv| kv.split_once('='))
        .find(|(k, _)| *k == name)
        .and_then(|(_, v)| v.parse::<f32>().ok())
        .filter(|v| v.is_finite())
}

fn state_json(player: &Player) -> Value {
    let s = player.state();
    let track = s.current.as_ref().map(|e| &e.track);
    json!({
        "title": track.map(|t| t.title.clone()),
        "artists": track.map(|t| t.artist_names()),
        "cover": track.and_then(|t| t.thumbnail.as_ref().map(|th| th.url.clone())),
        "playing": matches!(s.status, PlaybackState::Playing),
        "positionMs": s.position_ms,
        "durationMs": s.duration_ms,
        "volume": s.volume,
        "muted": s.muted,
        "hasNext": s.has_next,
        "hasPrevious": s.has_previous,
    })
}

fn respond(out: &mut TcpStream, status: u16, body: &Value) -> std::io::Result<()> {
    let text = body.to_string();
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        _ => "Service Unavailable",
    };
    write!(
        out,
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{text}",
        text.len()
    )?;
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_file_argument() {
        assert_eq!(
            requested(["sonora.exe", "--raster=C:/x/sonora.json"]),
            Some(PathBuf::from("C:/x/sonora.json"))
        );
        assert_eq!(requested(["sonora.exe"]), None);
        assert_eq!(requested(["sonora.exe", "--raster="]), None);
    }

    #[test]
    fn parses_a_request_with_its_key() {
        let raw = b"POST /orden/volumen?v=0.4 HTTP/1.1\r\nHost: x\r\nX-Raster: abc\r\n\r\n";
        let req = parse(&mut &raw[..]).unwrap();
        assert_eq!(req.method, "POST");
        assert_eq!(req.path, "/orden/volumen");
        assert_eq!(query_value(&req.query, "v"), Some(0.4));
        assert_eq!(req.key.as_deref(), Some("abc"));
    }

    #[test]
    fn rejects_a_request_that_never_ends() {
        let mut raw = b"GET /estado HTTP/1.1\r\n".to_vec();
        for _ in 0..2000 {
            raw.extend_from_slice(b"X-Pad: aaaaaaaa\r\n");
        }
        assert_eq!(parse(&mut &raw[..]), None);
    }

    #[test]
    fn keys_compare_whole() {
        assert!(same_key("abcd", "abcd"));
        assert!(!same_key("abcd", "abce"));
        assert!(!same_key("abc", "abcd"));
        assert_eq!(new_key().len(), 32);
        assert_ne!(new_key(), new_key());
    }

    #[test]
    fn volume_must_be_a_number() {
        assert_eq!(query_value("v=abc", "v"), None);
        assert_eq!(query_value("v=NaN", "v"), None);
        assert_eq!(query_value("x=1&v=1", "v"), Some(1.0));
    }
}
