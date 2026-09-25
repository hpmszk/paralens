# Railway configs — currently reference-only

`incentives-api.json` and `server.json` mirror Railway's `railway.json` schema
and state each service's intended build and deploy settings. They are **not
wired up**: Railway deprecated *Config as Code* (the mechanism that reads a
file like this via *Settings → Config-as-code path*), and a service that has
never enabled it cannot opt in anymore. Both services in this project are new,
so this applies to both.

Until Railway's replacement (*Infrastructure as Code*) supports reading a repo
file directly, set the equivalent settings by hand in each service's
dashboard — see [`docs/deploy.md`](../../docs/deploy.md#railway--the-two-rust-services)
for the exact fields. If IaC later adds repo-file support, these are the
values to port over.
