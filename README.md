# icanhazgeoip.com

Where does the internet think you are? A Rust/Axum service that looks up the requesting IP in local MaxMind GeoLite2 City and ASN databases. No outgoing requests during lookups.

```sh
curl https://icanhazgeoip.com
curl https://icanhazgeoip.com/all
curl https://icanhazgeoip.com/country-code
curl https://icanhazgeoip.com/json
curl -H 'Accept: application/json' https://icanhazgeoip.com/asn
```

See `/help` in a terminal or `/docs` in a browser. JSON changes are additive. Missing values are `null` in JSON and an empty 404 for individual text fields. IP location is approximate, not a street address.

## Local development

Install [mise](https://mise.jdx.dev/), then `mise trust && mise install`. Run `mise run demo` with the bundled **synthetic** test databases, or put `MAXMIND_ACCOUNT_ID` and `MAXMIND_API_KEY` (the GeoLite download license key) in `.env`, then `mise run update` and `mise run dev` for real data.

Both tasks bind to `127.0.0.1:8080`. Loopback has no location. Simulate a proxy locally:

```sh
curl -H 'X-Forwarded-For: 81.2.69.142' http://127.0.0.1:8080/json
```

- `mise run test` runs offline fixture tests after dependencies are installed.
- `mise run check` checks formatting, Clippy, tests and the [Vamos](https://github.com/nchapman/vamos) manifest (requires the Vamos CLI).
- `mise run bench` measures response generation in release mode, excluding HTTP transport. It uses `data/` when present, otherwise the fixtures.

## Request counts and privacy

```sh
vamos logs --service web --tail 300 | grep 'requests='
```

Every five minutes the app writes one timestamped line via Docker if there was traffic, for example `requests=42 total=159`. `requests` is the count since the previous report; `total` is the count since this process started. All HTTP requests reaching the app count, including errors and preflights, except `/ready`. These are requests, not unique visitors. Graceful shutdown flushes the last interval. Totals reset on restart, and Vamos shows logs for the current container, not a historical archive.

The app uses the caller’s IP for the lookup but writes no access logs, IPs, headers, paths, queries or location data. Other application logs cover startup and database maintenance. Keep proxy access logging off; proxy or host diagnostics are separate and can contain client addresses on errors.

Caddy limits each connection IP to 60 requests per rolling minute per hostname across all paths. Excess requests receive `429` with `Retry-After` before reaching the app, so they aren’t included in its counts. The limiter keeps counters in memory but logs the IP of blocked requests to Caddy’s rotating Docker logs.

## Deploy with Vamos

Before public launch, confirm the [GeoLite license](https://www.maxmind.com/en/geolite/eula) covers the intended distribution of results. Point the domain at the server, select the intended Vamos server and use the hidden prompts:

```sh
vamos secrets stage maxmind-account-id
vamos secrets stage maxmind-license-key
vamos deploy
vamos status
```

The app defaults to `BIND_ADDR=0.0.0.0:8080`, `GEOIP_DIR=data`, and `TRUST_PROXY=false`. **Only enable proxy trust on a private listener behind a single trusted reverse proxy.** Vamos uses Caddy and the rightmost `X-Forwarded-For` address. Keep ingress caching disabled. `redirect_https: false` lets `curl icanhazgeoip.com` return a result without following a redirect. Plain HTTP is unencrypted; prefer explicit HTTPS in scripts. Use `curl -4 https://icanhazgeoip.com/ip` or `curl -6 https://icanhazgeoip.com/ip` to check a specific address family.

The container populates `/data` on first start. Vamos runs `update-geoip` daily at 03:17 UTC. The server checks for replacements every 30 seconds and keeps the previous in-memory readers if reload fails. Check `vamos jobs` for updater failures and `vamos logs --service web` for reload errors. `/ready` indicates the server has loaded both databases. Volume-backed deployments stop the old container before starting its replacement.

This product includes GeoLite data created by [MaxMind](https://www.maxmind.com/).
