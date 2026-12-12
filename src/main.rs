mod accept;
mod geo;
mod openapi;
mod traffic;
mod web;

use std::{
    env,
    future::IntoFuture,
    net::{IpAddr, SocketAddr},
    path::PathBuf,
    sync::Arc,
    time::Duration,
};

use arc_swap::ArcSwap;
use axum::{
    Json, Router,
    extract::{ConnectInfo, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header},
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::{Value, json};
use tokio::signal::unix::{SignalKind, signal};
use tower_http::cors::{Any, CorsLayer};

use accept::Format;
use geo::Databases;

#[derive(Clone)]
struct App {
    databases: Arc<ArcSwap<Databases>>,
    trust_proxy: bool,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let dir = PathBuf::from(env::var_os("GEOIP_DIR").unwrap_or_else(|| "data".into()));
    let addr: SocketAddr = env::var("BIND_ADDR")
        .unwrap_or_else(|_| "0.0.0.0:8080".into())
        .parse()?;
    let trust_proxy = env::var("TRUST_PROXY")
        .unwrap_or_else(|_| "false".into())
        .parse()?;
    let databases = Arc::new(ArcSwap::from_pointee(Databases::load(&dir)?));
    Databases::watch(dir, databases.clone());
    let listener = tokio::net::TcpListener::bind(addr).await?;
    eprintln!("Listening on port {}", listener.local_addr()?.port());
    let mut traffic = traffic::Traffic::default();
    let app = traffic.track(router(App {
        databases,
        trust_proxy,
    }));
    // Docker sends SIGTERM to PID 1 before replacing a volume-backed service.
    let mut terminate = signal(SignalKind::terminate())?;
    let server = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        terminate.recv().await;
    })
    .into_future();
    tokio::pin!(server);
    loop {
        let finished = tokio::select! {
            result = &mut server => Some(result),
            _ = tokio::time::sleep(Duration::from_secs(300)) => None,
        };
        // Flush the final partial window after graceful shutdown, too.
        if let Some(line) = traffic.summary() {
            eprintln!("{line}");
        }
        if let Some(result) = finished {
            return Ok(result?);
        }
    }
}

fn router(app: App) -> Router {
    Router::new()
        .route("/fonts/geist-v5/{file}", get(web::font))
        .fallback(get(handle))
        .layer(CorsLayer::new().allow_origin(Any).allow_methods([
            Method::GET,
            Method::HEAD,
            Method::OPTIONS,
        ]))
        .with_state(app)
}

fn client_ip(peer: IpAddr, headers: &HeaderMap, trust_proxy: bool) -> Option<IpAddr> {
    // Only enable this with a private listener behind one trusted proxy (Caddy).
    // Never take the leftmost, potentially caller-supplied address in a chain.
    let ip = if trust_proxy && !(peer.is_loopback() && !headers.contains_key("x-forwarded-for")) {
        headers
            .get_all("x-forwarded-for")
            .iter()
            .next_back()?
            .to_str()
            .ok()?
            .rsplit(',')
            .next()?
            .trim()
            .parse()
            .ok()?
    } else {
        peer
    };
    Some(ip.to_canonical())
}

async fn handle(
    State(app): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    uri: Uri,
    headers: HeaderMap,
) -> Response {
    let mut response = respond(&app, peer.ip(), uri.path(), &headers);
    let headers = response.headers_mut();
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    headers.insert(header::VARY, HeaderValue::from_static("Accept"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

fn error(status: StatusCode, message: &str, format: Format) -> Response {
    if format == Format::Json {
        (status, Json(json!({"error": message}))).into_response()
    } else {
        (status, format!("{message}\n")).into_response()
    }
}

fn respond(app: &App, peer: IpAddr, path: &str, headers: &HeaderMap) -> Response {
    match path {
        "/llms.txt" => return include_str!("../templates/llms.txt").into_response(),
        "/openapi.json" => {
            return (
                [(header::CONTENT_TYPE, "application/json")],
                openapi::DOCUMENT.as_str(),
            )
                .into_response();
        }
        _ => {}
    }
    let default = if matches!(path, "/docs" | "/privacy" | "/terms") {
        Format::Html
    } else {
        Format::Text
    };
    let format = if path == "/json" {
        Format::Json
    } else if let Some(format) =
        accept::negotiate(headers, default, path == "/" || default == Format::Html)
    {
        format
    } else {
        return StatusCode::NOT_ACCEPTABLE.into_response();
    };
    let path = if path == "/org" {
        "/organization"
    } else {
        path
    };
    let field = match path {
        "/ready" if format == Format::Json => return Json(json!({"ready":true})).into_response(),
        "/ready" => return "ok\n".into_response(),
        "/docs" | "/help" => return web::help(format),
        "/privacy" => return web::PRIVACY.respond(format),
        "/terms" => return web::TERMS.respond(format),
        "/" | "/json" | "/all" | "/coordinates" => None,
        _ => match web::FIELDS.iter().find(|field| field.path == path) {
            Some(field) => Some(field),
            None => return error(StatusCode::NOT_FOUND, "Unknown endpoint. Try /help", format),
        },
    };
    let Some(ip) = client_ip(peer, headers, app.trust_proxy) else {
        return error(
            StatusCode::BAD_REQUEST,
            "Missing or invalid client IP",
            format,
        );
    };
    let network = matches!(path, "/asn" | "/organization");
    let city = !network && path != "/ip";
    let full = matches!(path, "/all" | "/json") || (path == "/" && format != Format::Text);
    let snapshot = app.databases.load();
    let Ok(geo) = snapshot.lookup(ip, city, network || full) else {
        return error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Lookup unavailable",
            format,
        );
    };
    match (format, field) {
        (Format::Html, _) => web::home(&geo),
        (_, None) if path == "/coordinates" => {
            if format == Format::Json {
                Json(json!({"latitude":geo.latitude,"longitude":geo.longitude})).into_response()
            } else if let (Some(lat), Some(lon)) = (geo.latitude, geo.longitude) {
                format!("{lat},{lon}\n").into_response()
            } else {
                StatusCode::NOT_FOUND.into_response()
            }
        }
        (Format::Json, None) => Json(geo).into_response(),
        (Format::Text, None) if path == "/all" => web::all(&geo).into_response(),
        (Format::Text, None) => format!("{}\n", geo.location()).into_response(),
        (_, Some(field)) => {
            let key = field.key;
            let value = (field.value)(&geo);
            if format == Format::Json {
                Json(json!({(key):value})).into_response()
            } else if value == Value::Null {
                StatusCode::NOT_FOUND.into_response()
            } else {
                format!("{}\n", web::plain(key, &value)).into_response()
            }
        }
    }
}

#[cfg(test)]
mod tests;
