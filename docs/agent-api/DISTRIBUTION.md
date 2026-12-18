# Distribution: where agents find ParaLens

Updated 2026-12-18. Every listing is public and goes out only with the owner's approval (given 2026-12-18: "list this everywhere").

| Channel | How listing works | Status | What it waits on |
| --- | --- | --- | --- |
| Self-discovery on our own hosts | `api.paralens.ai`: `/`, `/llms.txt`, `/AGENTS.md`, `/openapi.json`, `/.well-known/x402`, `/v1/capabilities`, `/v1/pricing`, MCP at `/mcp`. `paralens.ai`: `robots.txt` (allow all), `sitemap.xml`, `llms.txt` pointing at the API | **Live** | |
| Official MCP Registry (feeds PulseMCP and other aggregators) | `scripts/publish-mcp-registry.sh`: DNS-authenticated (`ai.paralens/*`, TXT `v=MCPv1; k=ed25519; …` on the apex, key in `~/.config/paralens/mcp-registry.key.hex`) | Domain proof **verified** (`mcp-publisher login dns` succeeded); `server.json` validates against the registry | Payments live (the listing says "paid per call via x402") |
| CDP x402 Bazaar / Agentic Market | Automatic: the first payment the CDP facilitator settles for a route indexes it. 402 bodies carry `extensions.bazaar` | Ready | Payments live, then **one real paid call per route**, made by the owner (Claude does not move funds): `integrations/examples/x402-client` |
| mcp.so | Web form at https://mcp.so/submit, reviewed | Not submitted | Owner's account (sign-in required) |
| Glama | "Add Server" on https://glama.ai/mcp/servers | Not submitted | Owner's account |
| Smithery | Its MCP proxy shut down 2026-10-31; no publishing path found | Skipped | |
| PulseMCP | Submissions paused; it ingests the Official MCP Registry | Covered by the registry | |
| x402.org ecosystem page | `/ecosystem` returns 404 | Not possible yet | |
| Agent Skills | `integrations/skill/paralens/SKILL.md`; no public directory found | In repo | Push of `feat/agent-api` |
| GitHub | `docs/agent-api/`, `integrations/` | Local branch | Owner push |

Traffic from every channel shows on https://analytics.paralens.ai (client family per request, MCP tool use, x402 funnel and revenue).

## Framework compatibility (documentation-level, not separate integrations)

- **Any MCP client** (Claude, Claude Code, OpenAI Agents SDK, LangChain/LlamaIndex MCP adapters) can connect to `https://api.paralens.ai/mcp`. This is implemented and tested in-process, not yet against each framework.
- **Any x402 v2 client** (`@x402/fetch`, `@x402/axios`, the Python `x402` package, Coinbase AgentKit) can pay the REST routes. This is implemented to the v2 spec; the next step is an end-to-end test with a real client on Base Sepolia.
- No framework-specific packages (an ElizaOS plugin, CrewAI tools) are built yet. They would be thin wrappers over the REST routes; build one only when someone asks.
