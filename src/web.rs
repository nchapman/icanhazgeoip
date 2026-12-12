use std::fmt::Write;

use askama::Template;
use axum::{
    Json,
    extract::Path,
    http::{StatusCode, header},
    response::{Html, IntoResponse, Response},
};
use serde_json::{Value, json};

use crate::{accept::Format, geo::Geo};

// Google Fonts Geist v5. Keep the URL versioned so only static assets are cached.
pub async fn font(Path(file): Path<String>) -> Response {
    let bytes: &[u8] = match file.as_str() {
        "latin.woff2" => include_bytes!("../fonts/geist-v5/latin.woff2"),
        "latin-ext.woff2" => include_bytes!("../fonts/geist-v5/latin-ext.woff2"),
        "vietnamese.woff2" => include_bytes!("../fonts/geist-v5/vietnamese.woff2"),
        "cyrillic.woff2" => include_bytes!("../fonts/geist-v5/cyrillic.woff2"),
        "cyrillic-ext.woff2" => include_bytes!("../fonts/geist-v5/cyrillic-ext.woff2"),
        "OFL.txt" => return include_str!("../fonts/geist-v5/OFL.txt").into_response(),
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    (
        [
            (header::CONTENT_TYPE, "font/woff2"),
            (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
        ],
        bytes,
    )
        .into_response()
}

pub struct Field {
    pub path: &'static str,
    pub key: &'static str,
    pub label: &'static str,
    pub value: fn(&Geo) -> Value,
}

// Keep the URL, JSON projection, /all and docs in sync with the typed record.
macro_rules! field {
    ($key:ident, $path:literal, $label:literal) => {
        Field {
            path: $path,
            key: stringify!($key),
            label: $label,
            value: |geo| json!(geo.$key),
        }
    };
}

pub const FIELDS: &[Field] = &[
    field!(ip, "/ip", "IP"),
    field!(city, "/city", "City"),
    field!(region, "/region", "Region"),
    field!(region_code, "/region-code", "Region code"),
    field!(country, "/country", "Country"),
    field!(country_code, "/country-code", "Country code"),
    field!(continent, "/continent", "Continent"),
    field!(continent_code, "/continent-code", "Continent code"),
    field!(postal_code, "/postal-code", "Postal code"),
    field!(latitude, "/latitude", "Latitude"),
    field!(longitude, "/longitude", "Longitude"),
    field!(accuracy_radius, "/accuracy-radius", "Radius (km)"),
    field!(timezone, "/timezone", "Timezone"),
    field!(eu, "/eu", "EU member"),
    field!(asn, "/asn", "ASN"),
    field!(organization, "/organization", "Organization"),
];

pub fn plain(key: &str, value: &Value) -> String {
    match value {
        Value::Null => "—".into(),
        Value::String(s) => s.clone(),
        _ if key == "asn" => format!("AS{value}"),
        _ => value.to_string(),
    }
}

pub fn all(geo: &Geo) -> String {
    let mut output = String::new();
    for field in FIELDS {
        let value = (field.value)(geo);
        if !value.is_null() {
            writeln!(output, "{:<15}{}", field.label, plain(field.key, &value)).unwrap();
        }
    }
    output
}

#[derive(Template)]
#[template(path = "home.html")]
struct Home<'a> {
    geo: &'a Geo<'a>,
    city: &'a str,
    area: String,
    coordinates: String,
    radius: String,
    network: String,
}

#[derive(Template)]
#[template(path = "docs.html")]
struct Docs {
    fields: &'static [Field],
}

#[derive(Template, serde::Serialize)]
#[template(path = "policy.html")]
pub struct Policy {
    #[serde(skip)]
    path: &'static str,
    #[serde(skip)]
    description: &'static str,
    title: &'static str,
    updated: &'static str,
    text: &'static str,
}

pub const PRIVACY: Policy = Policy {
    path: "/privacy",
    description: "How icanhazgeoip.com uses your IP address to estimate your location, what we log, and how we handle requests from other apps.",
    title: "Privacy policy",
    updated: "December 12, 2026",
    text: include_str!("../templates/privacy.txt"),
};

pub const TERMS: Policy = Policy {
    path: "/terms",
    description: "Terms for using the icanhazgeoip.com website and API, including fair use, location accuracy, and your responsibilities when building apps.",
    title: "Terms of service",
    updated: "December 12, 2026",
    text: include_str!("../templates/terms.txt"),
};

impl Policy {
    pub fn respond(self, format: Format) -> Response {
        match format {
            Format::Html => html(self),
            Format::Json => Json(self).into_response(),
            Format::Text => {
                format!("{}\nUpdated {}\n\n{}", self.title, self.updated, self.text).into_response()
            }
        }
    }
}

fn html(template: impl Template) -> Response {
    match template.render() {
        Ok(body) => Html(body).into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

pub fn home(geo: &Geo) -> Response {
    let mut location = [geo.city, geo.region, geo.country].into_iter().flatten();
    let city = location.next().unwrap_or("Unknown location");
    let area = location.collect::<Vec<_>>().join(", ");
    let coordinates = match (geo.latitude, geo.longitude) {
        (Some(lat), Some(lon)) => format!("{lat}, {lon}"),
        _ => "—".into(),
    };
    let radius = geo
        .accuracy_radius
        .map_or_else(|| "—".into(), |km| format!("{km} km"));
    let network = match (geo.organization, geo.asn) {
        (Some(name), Some(number)) => format!("{name} · AS{number}"),
        (None, Some(number)) => format!("AS{number}"),
        (name, None) => name.unwrap_or("—").into(),
    };
    html(Home {
        geo,
        city,
        area,
        coordinates,
        radius,
        network,
    })
}

pub fn help(format: Format) -> Response {
    if format == Format::Html {
        return html(Docs { fields: FIELDS });
    }
    let paths: Vec<_> = FIELDS
        .iter()
        .map(|f| f.path)
        .chain(["/coordinates", "/org"])
        .collect();
    if format == Format::Json {
        return Json(json!({"endpoints":["/", "/all", "/json", "/docs", "/help", "/privacy", "/terms"],"fields":paths}))
            .into_response();
    }
    format!(
        "icanhazgeoip.com — approximate location of your public IP\n\n\
        curl https://icanhazgeoip.com           Location\n\
        curl https://icanhazgeoip.com/all       All available fields\n\
        curl https://icanhazgeoip.com/json      JSON object\n\
        curl https://icanhazgeoip.com/city      One field\n\n\
        Fields:\n  {}\n\n\
        Send Accept: application/json for JSON on any endpoint.\n\
        Docs: https://icanhazgeoip.com/docs\n",
        paths
            .chunks(4)
            .map(|row| row.join("  "))
            .collect::<Vec<_>>()
            .join("\n  ")
    )
    .into_response()
}
