use axum::http::{HeaderMap, header::ACCEPT};

#[derive(Clone, Copy, PartialEq)]
pub enum Format {
    Text,
    Json,
    Html,
}

// Prefer the most specific range for each representation, then compare weights.
// A bare */* (curl's default) must never turn into HTML or JSON.
pub fn negotiate(headers: &HeaderMap, default: Format, allow_html: bool) -> Option<Format> {
    if !headers.contains_key(ACCEPT) {
        return Some(default);
    }
    let mut options = [
        (Format::Text, "text/plain", "text/*", 0, 0.0),
        (Format::Json, "application/json", "application/*", 0, 0.0),
        (Format::Html, "text/html", "text/*", 0, 0.0),
    ];
    for line in headers.get_all(ACCEPT) {
        let Ok(line) = line.to_str() else { continue };
        for entry in line.split(',') {
            let mut parts = entry.split(';');
            let mime = parts.next().unwrap_or_default().trim();
            let weight = parts
                .filter_map(|p| p.split_once('='))
                .find(|(name, _)| name.trim().eq_ignore_ascii_case("q"))
                .map_or(1.0, |(_, value)| value.trim().parse::<f32>().unwrap_or(0.0));
            if !(0.0..=1.0).contains(&weight) {
                continue;
            }
            for (_, exact, wildcard, specificity, quality) in &mut options {
                let rank = if mime.eq_ignore_ascii_case(exact) {
                    3
                } else if mime.eq_ignore_ascii_case(wildcard) {
                    2
                } else if mime == "*/*" {
                    1
                } else {
                    continue;
                };
                if rank > *specificity || (rank == *specificity && weight > *quality) {
                    *specificity = rank;
                    *quality = weight;
                }
            }
        }
    }
    options
        .into_iter()
        .filter(|(format, _, _, _, q)| *q > 0.0 && (*format != Format::Html || allow_html))
        .max_by_key(|(format, _, _, rank, q)| (q.to_bits(), *rank, *format == default))
        .map(|(format, ..)| format)
}
