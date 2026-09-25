# ParaLens documentation — agent instructions

## About this project

- Documentation for the **ParaLens** Ethereum transaction intelligence API
- Hosted at `https://paralens.ai/docs`
- API base URL: `https://api.paralens.ai`
- Pages are MDX with YAML frontmatter; configuration is in `docs.json`
- Built with [Mintlify](https://mintlify.com) and proxied through the Next.js frontend

## Terminology

- **ParaLens** — product name (capital P, capital L)
- **TxReport** — the structured JSON response from `POST /analyze`
- **intent_kind** — machine-readable classification enum
- **intent_label** — human-readable classification label
- **actor** — elected economic beneficiary (may differ from `tx.signer`)

## Style preferences

- Use active voice and second person ("you")
- Keep sentences concise
- Use sentence case for headings
- Bold UI elements: Click **Analyze**
- Code formatting for endpoints, fields, paths, and commands
- Always use `https://api.paralens.ai` for API URLs (not legacy hosts)

## Content boundaries

- Document the public API and integration patterns only
- Ethereum mainnet, single-transaction scope
- Do not document internal pipeline implementation details unless exposed in the API schema

## Local preview

```bash
npm run dev   # http://localhost:3000/docs
# or from docs/
mint dev
```
