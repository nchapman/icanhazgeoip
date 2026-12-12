# icanhazgeoip

[![CI](https://github.com/nchapman/icanhazgeoip/actions/workflows/ci.yml/badge.svg)](https://github.com/nchapman/icanhazgeoip/actions/workflows/ci.yml)
[![License: Apache-2.0](https://img.shields.io/badge/License-Apache_2.0-blue.svg)](LICENSE)

Where does the internet think you are? **icanhazgeoip.com** answers with the approximate location of your public IP, looked up against local MaxMind GeoLite2 City and ASN databases. Lookups never make outgoing requests, and the server writes no access logs or visitor data — just an aggregate request count.

## Usage

```sh
curl https://icanhazgeoip.com              # Your location
curl https://icanhazgeoip.com/all          # Every available field
curl https://icanhazgeoip.com/json         # Full JSON record
curl https://icanhazgeoip.com/country-code # One field
```

```console
$ curl https://icanhazgeoip.com
Bakersfield, California, United States

$ curl https://icanhazgeoip.com/country-code
US

$ curl -H 'Accept: application/json' https://icanhazgeoip.com/ip
{"ip":"174.134.143.67"}
```

Send `Accept: application/json` for JSON on any endpoint, or browse `/docs` (`/help` in a terminal). JSON changes are additive; missing values are `null` in JSON and an empty 404 for individual text fields. IP location is approximate, not a street address. Use `curl -4` / `curl -6` to check a specific address family.

### Endpoints

| Endpoint | Returns |
|---|---|
| `/` | Location line (`City, Region, Country`); full record as HTML with `Accept: text/html` |
| `/all` | Every available field |
| `/json` | Full JSON record |
| `/coordinates` | `latitude,longitude` |
| `/city`, `/region`, `/country`, `/asn`, … | A single field — see `/help` for the full list |
| `/org` | Alias for `/organization` |
| `/ready` | Health probe; excluded from traffic counts |
| `/docs`, `/help`, `/privacy`, `/terms` | Documentation and policies |

## Why

- **No tracking** — no access logs, and no visitor IPs, headers, paths, queries, or location data are stored. Only one aggregate count line every five minutes.
- **No outgoing lookups** — GeoLite2 databases load into memory and hot-reload when the updater replaces them; a failed reload keeps serving the previous data.
- **Script-friendly** — plain text by default, JSON on request, additive schema.
- **Rate-limited** — Caddy caps each client IP at 60 requests per rolling minute before requests reach the app.

## Local development

Install [mise](https://mise.jdx.dev/), then `mise trust && mise install`.

- `mise run demo` — run locally against the bundled **synthetic** MaxMind test databases.
- `mise run update` then `mise run dev` — run against real data. Put `MAXMIND_ACCOUNT_ID` and `MAXMIND_API_KEY` (the GeoLite download license key) in `.env` first.

Both tasks bind to `127.0.0.1:8080`, and loopback has no location. Simulate a proxy locally:

```sh
curl -H 'X-Forwarded-For: 81.2.69.142' http://127.0.0.1:8080/json
```

Other tasks:

- `mise run test` — offline fixture tests.
- `mise run check` — formatting, Clippy, tests, and the [Vamos](https://github.com/nchapman/vamos) manifest (requires the Vamos CLI). GitHub Actions runs the same checks on every push and pull request.
- `mise run bench` — response generation in release mode, excluding HTTP transport. Uses `data/` when present, otherwise the fixtures.

## Deploy with Vamos

Before public launch, confirm the [GeoLite license](https://www.maxmind.com/en/geolite/eula) covers the intended distribution of results. Point the domain at the server, select the intended Vamos server, and stage the MaxMind credentials with the hidden prompts:

```sh
vamos secrets stage maxmind-account-id
vamos secrets stage maxmind-license-key
vamos deploy
vamos status
```

Operation notes:

- The app defaults to `BIND_ADDR=0.0.0.0:8080`, `GEOIP_DIR=data`, and `TRUST_PROXY=false`. **Only enable proxy trust on a private listener behind a single trusted reverse proxy.** Vamos uses Caddy and the rightmost `X-Forwarded-For` address.
- Keep ingress caching disabled. `redirect_https: false` lets `curl icanhazgeoip.com` return a result without following a redirect. Plain HTTP is unencrypted; prefer explicit HTTPS in scripts.
- The container populates `/data` on first start, and Vamos runs `update-geoip` daily at 03:17 UTC. The server checks for replacements every 30 seconds. Check `vamos jobs` for updater failures and `vamos logs --service web` for reload errors.
- `/ready` reports both databases as loaded. Volume-backed deployments stop the old container before starting its replacement.

### Request counts and privacy

Every five minutes the app writes one timestamped line via Docker if there was traffic, for example `requests=42 total=159`. `requests` is the count since the previous report; `total` is the count since this process started. All HTTP requests reaching the app count, including errors and preflights, except `/ready`. These are requests, not unique visitors. Graceful shutdown flushes the last interval. Totals reset on restart, and Vamos shows logs for the current container, not a historical archive.

Keep proxy access logging off; proxy or host diagnostics are separate and can contain client addresses on errors. The rate limiter keeps counters in memory but logs the IP of blocked requests to Caddy's rotating Docker logs. Excess requests receive `429` with `Retry-After` before reaching the app, so they aren't included in its counts.

## Contributing

Bug reports and pull requests are welcome. Open an issue first for larger changes, and run `mise run check` before submitting.

## License

Licensed under the Apache License, Version 2.0. See [LICENSE](LICENSE) for the full text.

This product includes GeoLite data created by [MaxMind](https://www.maxmind.com/).