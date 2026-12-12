use super::*;
use axum::{
    body::{Body, to_bytes},
    http::Request,
};
use std::{path::Path, time::Instant};
use tower::ServiceExt;

const LONDON: &str = "81.2.69.142";
const JSON: &str = "application/json";

fn app(dir: &str, trust_proxy: bool) -> App {
    App {
        databases: Arc::new(ArcSwap::from_pointee(
            Databases::load(Path::new(dir)).unwrap(),
        )),
        trust_proxy,
    }
}

async fn fetch(ip: &str, path: &str, accept: &str) -> (StatusCode, String) {
    let request = Request::get(path)
        .extension(ConnectInfo(SocketAddr::new(ip.parse().unwrap(), 1234)))
        .header(header::ACCEPT, accept)
        .body(Body::empty())
        .unwrap();
    let response = router(app("tests/data", false))
        .oneshot(request)
        .await
        .unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), 65536).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

async fn get_json(ip: &str, path: &str) -> Value {
    let (status, body) = fetch(ip, path, JSON).await;
    assert_eq!(status, StatusCode::OK, "{path}: {body}");
    serde_json::from_str(&body).unwrap()
}

#[tokio::test]
async fn terminal_responses_are_plain_and_newline_terminated() {
    assert_eq!(
        fetch(LONDON, "/", "*/*").await.1,
        "London, England, United Kingdom\n"
    );
    assert_eq!(
        fetch(LONDON, "/coordinates", "text/plain").await.1,
        "51.5142,-0.0931\n"
    );
    assert_eq!(fetch("1.0.0.1", "/asn", "*/*").await.1, "AS15169\n");
    assert_eq!(fetch("1.0.0.1", "/org", "*/*").await.1, "Google Inc.\n");
    assert!(
        fetch(LONDON, "/all", "*/*")
            .await
            .1
            .contains("Europe/London\n")
    );
    assert!(
        fetch(LONDON, "/help", "*/*")
            .await
            .1
            .contains("/country-code")
    );
}

#[tokio::test]
async fn json_contract_and_field_projections() {
    let expected = json!({
        "ip": LONDON, "city":"London", "region":"England", "region_code":"ENG",
        "country":"United Kingdom", "country_code":"GB", "continent":"Europe",
        "continent_code":"EU", "postal_code":null, "latitude":51.5142, "longitude":-0.0931,
        "accuracy_radius":10, "timezone":"Europe/London", "eu":false, "asn":null, "organization":null
    });
    for path in ["/", "/json", "/all"] {
        assert_eq!(get_json(LONDON, path).await, expected);
    }
    for (key, value) in expected.as_object().unwrap() {
        let path = format!("/{}", key.replace('_', "-"));
        assert_eq!(get_json(LONDON, &path).await, json!({(key):value}));
    }
    assert_eq!(get_json("1.0.0.1", "/asn").await, json!({"asn":15169}));
    assert_eq!(
        get_json("1.0.0.1", "/org").await,
        json!({"organization":"Google Inc."})
    );
    assert_eq!(
        get_json(LONDON, "/coordinates").await,
        json!({"latitude":51.5142,"longitude":-0.0931})
    );
    for path in ["/docs", "/ready"] {
        assert!(get_json(LONDON, path).await.is_object());
    }
}

#[tokio::test]
async fn accept_weights_wildcards_and_explicit_json_path() {
    let browser = "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8";
    let html = fetch(LONDON, "/", browser).await.1;
    assert!(html.contains(r#"<p class="place">London</p>"#) && html.contains("MaxMind"));
    assert!(
        fetch(LONDON, "/docs", browser)
            .await
            .1
            .contains("/country-code")
    );
    assert_eq!(fetch(LONDON, "/city", browser).await.1, "London\n");
    for accept in [
        "text/plain;q=0.5, application/json",
        "APPLICATION/JSON, */*",
        "application/json; charset=utf-8",
    ] {
        assert_eq!(
            fetch(LONDON, "/city", accept).await.1,
            r#"{"city":"London"}"#
        );
    }
    assert_eq!(
        fetch(LONDON, "/city", "application/json;q=0, */*").await.1,
        "London\n"
    );
    assert_eq!(
        fetch(LONDON, "/", "image/png").await.0,
        StatusCode::NOT_ACCEPTABLE
    );
    assert!(fetch(LONDON, "/json", browser).await.1.starts_with('{'));
}

#[tokio::test]
async fn html_pages_have_stable_search_metadata() {
    for path in ["/", "/docs", "/privacy", "/terms"] {
        let html = fetch(LONDON, path, "text/html").await.1;
        let head = html.split_once("</head>").unwrap().0;
        assert!(head.contains(" · icanhazgeoip.com</title>"), "{path}");
        let (_, description) = head
            .split_once(r#"<meta name="description" content=""#)
            .unwrap();
        assert!(!description.starts_with('"'), "{path}");
        assert!(head.contains(&format!(
            r#"<link rel="canonical" href="https://icanhazgeoip.com{path}">"#
        )));
        let other = fetch("127.0.0.1", path, "text/html").await.1;
        assert_eq!(head, other.split_once("</head>").unwrap().0);
    }
}

#[tokio::test]
async fn home_offers_json_with_the_result_even_when_details_are_missing() {
    for ip in [LONDON, "127.0.0.1"] {
        let (status, html) = fetch(ip, "/", "text/html").await;
        assert_eq!(status, StatusCode::OK);
        let (header, body) = html.split_once("</header>").unwrap();
        assert!(!header.contains("href=\"/json\""));
        let (_, result) = body.split_once("Connection details").unwrap();
        let (details, _) = result.split_once("</section>").unwrap();
        assert!(details.contains("href=\"/json\""));
        if ip == LONDON {
            assert!(details.contains("51.5142, -0.0931"));
            assert!(details.contains("Europe/London"));
        } else {
            assert!(body.contains(ip));
            assert!(details.contains("loopback"));
            assert!(!details.contains("Coordinates"));
        }
    }
}

#[tokio::test]
async fn geist_fonts_are_served_locally_and_cacheable() {
    let html = fetch(LONDON, "/", "text/html").await.1;
    assert!(!html.contains("fonts.googleapis.com") && !html.contains("fonts.gstatic.com"));
    let service = router(app("tests/data", true));
    for subset in [
        "latin",
        "latin-ext",
        "vietnamese",
        "cyrillic",
        "cyrillic-ext",
    ] {
        let path = format!("/fonts/geist-v5/{subset}.woff2");
        assert!(html.contains(&path));
        let request = Request::get(path).body(Body::empty()).unwrap();
        let response = service.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CONTENT_TYPE], "font/woff2");
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "public, max-age=31536000, immutable"
        );
        let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
        assert!(bytes.starts_with(b"wOF2"));
    }
}

#[tokio::test]
async fn shared_footer_links_to_policies_and_less_is_better() {
    for path in ["/", "/docs", "/privacy", "/terms"] {
        let (status, html) = fetch(LONDON, path, "text/html").await;
        assert_eq!(status, StatusCode::OK);
        let footer = html.split_once("<footer>").unwrap().1;
        for href in [
            "/privacy",
            "/terms",
            "https://lessisbetter.co/",
            "https://www.maxmind.com/",
        ] {
            assert!(
                footer.contains(&format!("href=\"{href}\"")),
                "{path}: {href}"
            );
        }
    }
}

#[tokio::test]
async fn agent_references_are_linked_and_independent_of_the_callers_ip() {
    let docs = fetch(LONDON, "/docs", "text/html").await.1;
    for path in ["/llms.txt", "/openapi.json"] {
        assert!(docs.contains(&format!("href=\"{path}\"")));
        let (status, body) = fetch(LONDON, path, "*/*").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, fetch("127.0.0.1", path, "text/html").await.1);
        assert!(!body.contains(LONDON));
    }
    let guide = fetch(LONDON, "/llms.txt", "text/plain").await.1;
    assert!(guide.starts_with("# icanhazgeoip"));
    assert!(guide.contains("https://icanhazgeoip.com/openapi.json"));
}

#[tokio::test]
async fn openapi_describes_the_fields_returned_by_each_lookup() {
    let spec = get_json(LONDON, "/openapi.json").await;
    let help = get_json(LONDON, "/help").await;
    let fields = help["fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap());
    for path in fields.chain(["/", "/all", "/json"]) {
        let responses = &spec["paths"][path]["get"]["responses"];
        let content = &responses["200"]["content"];
        assert_eq!(content.get("text/plain").is_some(), path != "/json");
        let mut schema = &content[JSON]["schema"];
        if let Some(reference) = schema["$ref"].as_str() {
            schema = spec.pointer(reference.strip_prefix('#').unwrap()).unwrap();
        }
        let actual = get_json(LONDON, path).await;
        let keys = actual.as_object().unwrap().keys();
        assert_eq!(
            schema["properties"]
                .as_object()
                .unwrap()
                .keys()
                .collect::<Vec<_>>(),
            keys.collect::<Vec<_>>(),
            "{path}"
        );
    }
}

#[tokio::test]
async fn help_lists_both_policies_and_links_to_working_endpoints() {
    let help = get_json(LONDON, "/help").await;
    let paths = help["endpoints"].as_array().unwrap();
    for path in ["/privacy", "/terms"] {
        assert!(paths.contains(&json!(path)));
    }
    for path in paths {
        get_json(LONDON, path.as_str().unwrap()).await;
    }
}

#[tokio::test]
async fn policies_share_the_same_copy_across_formats() {
    for (path, title, heading) in [
        ("/privacy", "Privacy policy", "What we log"),
        ("/terms", "Terms of service", "Fair use"),
    ] {
        let html = fetch(LONDON, path, "*/*").await.1;
        assert!(html.contains(&format!("<h1>{title}</h1>")));
        assert!(html.contains(&format!("<h2>{heading}</h2>")));
        let policy = get_json(LONDON, path).await;
        assert_eq!(policy["title"], title);
        let text = policy["text"].as_str().unwrap();
        assert!(text.contains(heading) && text.contains("hello@lessisbetter.co"));
        assert!(fetch(LONDON, path, "text/plain").await.1.ends_with(text));
    }
}

#[tokio::test]
async fn unknown_and_partial_locations_do_not_invent_data() {
    let unknown = "192.0.2.15";
    assert_eq!(fetch(unknown, "/", "*/*").await.1, "Unknown location\n");
    assert_eq!(get_json(unknown, "/city").await, json!({"city":null}));
    assert_eq!(get_json(unknown, "/eu").await, json!({"eu":null}));
    for path in ["/city", "/coordinates"] {
        assert_eq!(
            fetch(unknown, path, "*/*").await,
            (StatusCode::NOT_FOUND, String::new())
        );
    }
    assert_eq!(fetch("2001:218::1", "/", "*/*").await.1, "Japan\n");
    assert_eq!(
        fetch("::ffff:81.2.69.142", "/ip", "*/*").await.1,
        format!("{LONDON}\n")
    );
    let (status, body) = fetch(LONDON, "/v1/json", JSON).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(serde_json::from_str::<Value>(&body).unwrap()["error"].is_string());
}

#[test]
fn only_the_trusted_proxy_can_supply_an_address() {
    let peer: IpAddr = "192.0.2.10".parse().unwrap();
    let mut headers = HeaderMap::new();
    assert_eq!(client_ip(peer, &headers, true), None);
    headers.append("x-forwarded-for", "8.8.8.8".parse().unwrap());
    headers.append("x-forwarded-for", "1.1.1.1, 2001:218::1".parse().unwrap());
    assert_eq!(client_ip(peer, &headers, false), Some(peer));
    assert_eq!(
        client_ip(peer, &headers, true),
        Some("2001:218::1".parse().unwrap())
    );
    headers.append("x-forwarded-for", "not an IP".parse().unwrap());
    assert_eq!(client_ip(peer, &headers, true), None);
}

#[tokio::test]
async fn head_cors_and_shared_cache_protection() {
    let router = router(app("tests/data", false));
    for method in [Method::HEAD, Method::GET, Method::OPTIONS, Method::POST] {
        let req = Request::builder()
            .method(method.clone())
            .uri("/json")
            .extension(ConnectInfo("192.0.2.2:80".parse::<SocketAddr>().unwrap()))
            .header(header::ORIGIN, "https://example.org")
            .body(Body::empty())
            .unwrap();
        let res = router.clone().oneshot(req).await.unwrap();
        if method == Method::POST {
            assert_eq!(res.status(), StatusCode::METHOD_NOT_ALLOWED);
            continue;
        }
        assert!(res.status().is_success());
        assert_eq!(res.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN], "*");
        if method != Method::OPTIONS {
            assert_eq!(res.headers()[header::CACHE_CONTROL], "private, no-store");
            assert_eq!(res.headers()[header::CONTENT_TYPE], JSON);
            assert_eq!(res.headers()[header::VARY], "Accept");
        }
        if method == Method::HEAD {
            assert!(to_bytes(res.into_body(), 0).await.unwrap().is_empty());
        }
    }
}

#[tokio::test]
async fn traffic_logs_only_aggregate_counts_and_ignores_health_checks() {
    let mut traffic = traffic::Traffic::default();
    let service = traffic.track(router(app("tests/data", true)));
    let send = |method, path: &'static str| {
        let req = Request::builder()
            .method(method)
            .uri(path)
            .extension(ConnectInfo("192.0.2.2:8080".parse::<SocketAddr>().unwrap()))
            .header("x-forwarded-for", LONDON)
            .header(header::USER_AGENT, "private user agent")
            .body(Body::empty())
            .unwrap();
        service.clone().oneshot(req)
    };
    send(Method::GET, "/ready?probe=1").await.unwrap();
    assert_eq!(traffic.summary(), None);
    send(Method::GET, "/json?secret=private").await.unwrap();
    send(Method::HEAD, "/private-path").await.unwrap();
    send(Method::OPTIONS, "/country-code").await.unwrap();
    assert_eq!(traffic.summary().as_deref(), Some("requests=3 total=3"));
    assert_eq!(traffic.summary(), None);
    send(Method::POST, "/ip").await.unwrap();
    assert_eq!(traffic.summary().as_deref(), Some("requests=1 total=4"));
}

#[test]
#[ignore = "manual release-mode microbenchmark: mise run bench"]
fn benchmark() {
    let dir = if Path::new("data/GeoLite2-City.mmdb").exists() {
        "data"
    } else {
        "tests/data"
    };
    let app = app(dir, false);
    let ips = [LONDON, "1.0.0.1", "2001:218::1", "89.160.20.128"].map(|s| s.parse().unwrap());
    let headers = HeaderMap::new();
    for path in ["/ip", "/", "/country-code", "/json"] {
        let start = Instant::now();
        for i in 0..100_000 {
            let response = respond(&app, ips[i % ips.len()], path, &headers);
            // Some networks only have ASN data; a plain field can legitimately be missing.
            let status = std::hint::black_box(response).status();
            assert!(
                status.is_success() || (path == "/country-code" && status == StatusCode::NOT_FOUND)
            );
        }
        eprintln!(
            "{dir} {path}: {:?} per response (no HTTP transport)",
            start.elapsed() / 100_000
        );
    }
}
