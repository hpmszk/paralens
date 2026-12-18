# paralens.ai DNS on Namecheap BasicDNS (DNS as code)

The zone is defined in [`deploy/dns/paralens.ai.json`](../../deploy/dns/paralens.ai.json)
and applied through the Namecheap API by [`scripts/dns.py`](../../scripts/dns.py).
[`scripts/cutover.sh`](../../scripts/cutover.sh) points the VM at the real hostnames.
Nothing here needs the Namecheap web UI except the one-time API setup.

## One-time setup (owner)

1. Namecheap → Profile → Tools → Business & Dev Tools → **Namecheap API Access** → ON.
   Namecheap gates production API access on account requirements; if the toggle
   is refused, its page says to contact support.
2. In the same panel, whitelist the VM's IPv4 **129.225.114.72**. All API calls go
   out from the VM over ssh, so this one address is enough.
3. Put `NAMECHEAP_API_USER` (the account username) and `NAMECHEAP_API_KEY` in `.env`.

## Commands

```bash
scripts/dns.py plan      # difference between the zone file and Namecheap
scripts/dns.py apply     # switch to BasicDNS if needed, set every record, verify
scripts/dns.py verify    # authoritative + 1.1.1.1 + 8.8.8.8 answer every record
scripts/dns.py rollback  # nameservers back to Vercel
scripts/cutover.sh       # wait for DNS, set the public URL, deploy, check HTTPS
```

`setHosts` replaces the whole zone, so the zone file is the full truth: a record
missing from it is deleted on `apply`. Edit the file, run `plan`, then `apply`.

## State on 2026-12-18

- Nameservers are already Namecheap (`dns1/dns2.registrar-servers.com`).
- Web records and CAA are live; the cutover ran: `https://api.paralens.ai` and
  `https://paralens.ai` serve from the VM, `www` redirects to the apex.
- Mail records restored by `scripts/dns.py apply`: all 16 records answer on the
  authoritative server, 1.1.1.1 and 8.8.8.8 (`verify`: 48/48).
- The live API returns `<host>` elements in lowercase, unlike the docs example (`<Host>`);
  the script accepts both.

## Record reference (copied from the Vercel zone on 2026-12-18)


TTL: Automatic. Type TXT values **without** quotes.

### Web: now served by the VM `129.225.114.72`

| Type | Host | Value |
| --- | --- | --- |
| A | `@` | `129.225.114.72` |
| A | `www` | `129.225.114.72` |
| A | `api` | `129.225.114.72` |

### Certificates (Caddy uses Let's Encrypt, with ZeroSSL/Sectigo as fallback)

| Type | Host | Flag | Tag | Value |
| --- | --- | --- | --- | --- |
| CAA | `@` | 0 | issue | `letsencrypt.org` |
| CAA | `@` | 0 | issue | `sectigo.com` |

### Mail: copied unchanged

The MX records only appear after **Mail Settings** is set to **Custom MX**.

| Type | Host | Priority | Value |
| --- | --- | --- | --- |
| MX | `@` | 10 | `mx.zoho.com` |
| MX | `@` | 20 | `mx2.zoho.com` |
| MX | `@` | 50 | `mx3.zoho.com` |
| MX | `@` | 9 | `receive-apne1.forge.rmta.net` |
| MX | `resend` | 9 | `receive-apne1.forge.rmta.net` |

| Type | Host | Value |
| --- | --- | --- |
| TXT | `@` | `v=spf1 include:zoho.com ~all` |
| TXT | `@` | `zoho-verification=zb51335508.zmverify.zoho.com` |
| TXT | `_dmarc` | `v=DMARC1; p=quarantine; rua=mailto:admin@paralens.ai; adkim=r; aspf=r` |
| TXT | `resend._domainkey` | `p=MIGfMA0GCSqGSIb3DQEBAQUAA4GNADCBiQKBgQDeZcYpmtjYxbxV3qbnMdDcNX+hRC+7tLnA/6BfUgSV1qrXz6uxdqSVE60ByFYhqfylPmk3CEvL2Y5TKf+JfjQ7UXPOhv5m6B52qdYdXUwdkbkrH+EGbmuTUxfZuqmPs2RspBdrMfVYPjtJKzo80sEePLvxqqgphrIkJfv9pibMNQIDAQAB` |
| CNAME | `send` | `send.forge.rmta.net.` |
| CNAME | `rsend` | `rsend-apne1.forge.rmta.net.` |

The apex MX with priority 9 (Resend inbound) ranks ahead of Zoho (10/20/50), so mail to `@paralens.ai` goes to Resend first. This copies today's behaviour exactly. If you meant mail to go to Zoho, delete that one record.

### Not carried over (no longer used)

| Record | Why |
| --- | --- |
| `api` CNAME `hesgc35v.up.railway.app` | Dead Railway app; replaced by the A record above |
| `_railway-verify.api` TXT | Railway only |
| `marketing` A | Service deleted on 2026-12-17 |
| `@` and `*` ALIAS to Vercel | Site leaves Vercel; `<slug>.paralens.ai` share links end |
| CAA `pki.goog` | Only needed for Vercel/Google-issued certificates |
