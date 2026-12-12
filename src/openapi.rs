use std::sync::LazyLock;

use serde_json::{Value, json};

use crate::web::FIELDS;

// The contract is identical for every caller. Build it once, without doing a lookup.
pub static DOCUMENT: LazyLock<String> = LazyLock::new(|| document().to_string());

fn field_schema(key: &str) -> Value {
    match key {
        "ip" => json!({"type":"string", "description":"Public IPv4 or IPv6 address"}),
        "latitude" | "longitude" => json!({"type":["number", "null"]}),
        "accuracy_radius" => {
            json!({"type":["integer", "null"], "description":"Radius in kilometers"})
        }
        "asn" => json!({"type":["integer", "null"], "description":"Autonomous system number"}),
        "eu" => json!({"type":["boolean", "null"], "description":"EU membership of the country"}),
        "country_code" => {
            json!({"type":["string", "null"], "description":"ISO 3166-1 alpha-2 code"})
        }
        "timezone" => json!({"type":["string", "null"], "description":"IANA time zone"}),
        _ => json!({"type":["string", "null"]}),
    }
}

fn record(keys: &[&str]) -> Value {
    let mut properties = json!({});
    for key in keys {
        properties[*key] = field_schema(key);
    }
    json!({"type":"object", "required":keys, "properties":properties})
}

fn add_lookup(paths: &mut Value, path: &str, summary: &str, schema: Value) {
    let mut content = json!({"application/json": {"schema":schema}});
    let mut responses = json!({
        "429": {"description":"Rate limit exceeded", "headers": {
            "Retry-After": {"description":"Seconds to wait", "schema":{"type":"integer"}}
        }},
        "503": {"description":"Lookup unavailable"}
    });
    if path != "/json" {
        content["text/plain"] = json!({"schema":{"type":"string"}});
        responses["406"] = json!({"description":"No acceptable response format"});
    }
    if path == "/" {
        content["text/html"] = json!({"schema":{"type":"string"}});
    }
    if !matches!(path, "/" | "/all" | "/json" | "/ip") {
        responses["404"] = json!({"description":"Missing plain text value (empty body). JSON returns 200 with null for missing fields."});
    }
    responses["200"] = json!({"description":"Lookup result", "content":content});
    let name = if path == "/" {
        "location"
    } else {
        path.trim_start_matches('/')
    };
    paths[path] = json!({"get": {
        "operationId": format!("get_{}", name.replace('-', "_")),
        "summary":summary,
        "responses":responses
    }});
}

fn document() -> Value {
    let keys: Vec<_> = FIELDS.iter().map(|field| field.key).collect();
    let full = json!({"$ref":"#/components/schemas/Location"});
    let mut paths = json!({});
    for (path, summary) in [
        ("/", "One-line location, HTML page, or full JSON record"),
        (
            "/all",
            "All available fields as text or the full JSON record",
        ),
        ("/json", "Full JSON record regardless of Accept header"),
    ] {
        add_lookup(&mut paths, path, summary, full.clone());
    }
    for field in FIELDS {
        add_lookup(&mut paths, field.path, field.label, record(&[field.key]));
    }
    add_lookup(
        &mut paths,
        "/org",
        "Alias for /organization",
        record(&["organization"]),
    );
    add_lookup(
        &mut paths,
        "/coordinates",
        "Latitude and longitude",
        record(&["latitude", "longitude"]),
    );

    json!({
        "openapi":"3.1.0",
        "info": {
            "title":"icanhazgeoip IP geolocation API",
            "version":env!("CARGO_PKG_VERSION"),
            "description":"Looks up the caller's public IP, not an arbitrary address. A hosted agent sees its own connection, not the user's. Locations are approximate. No API key. Use Accept: application/json for JSON; otherwise curl gets text by default. Text ASNs have an AS prefix. Limit: 60 requests per public IP per rolling minute."
        },
        "servers":[{"url":"https://icanhazgeoip.com"}],
        "externalDocs":{"url":"https://icanhazgeoip.com/docs"},
        "paths":paths,
        "components":{"schemas":{"Location":record(&keys)}}
    })
}
