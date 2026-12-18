# Moving paralens.ai DNS from Vercel to Namecheap BasicDNS

Prepared 2026-12-18 from the live Vercel zone (`vercel dns ls` and `dig @ns1.vercel-dns.com`, which matched).

## Records to create (Namecheap → Domain List → paralens.ai → Advanced DNS)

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

## Order

1. Namecheap → Domain → **Nameservers: Namecheap BasicDNS** → save.
2. Advanced DNS → set **Mail Settings: Custom MX** → add every record above. Mail servers retry for days, so a gap of a few minutes loses nothing.
3. Check propagation (each command must print the VM address or the mail values):

   ```bash
   dig +short NS paralens.ai
   dig +short A api.paralens.ai
   dig +short MX paralens.ai
   ```

4. When `api.paralens.ai` resolves to `129.225.114.72`, run the cutover:

   ```bash
   PARALENS_API_HOSTS="api.paralens.ai api.129-225-114-72.sslip.io" \
   PARALENS_SITE_HOSTS="paralens.ai www.paralens.ai" SKIP_BUILD=1 scripts/deploy-api.sh
   ```

   Set `PARALENS_PUBLIC_URL=https://api.paralens.ai` in `/opt/paralens/.env` first.

5. Remove the domain and project from Vercel only after steps 3–4 pass.
