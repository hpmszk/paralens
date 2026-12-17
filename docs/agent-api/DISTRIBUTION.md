# Distribution: where agents find ParaLens

Checked 2026-12-17. **Nothing has been submitted yet.** Every listing is public and is submitted only with the owner's approval. Most need `api.paralens.ai` live over HTTPS first.

| Channel | Real and active? | How listing works | Prepared | Status | Blocked on |
| --- | --- | --- | --- | --- | --- |
| CDP x402 Bazaar / Agentic Market | Yes | Automatic: a public 402 route with `extensions.bazaar`, then one paid call settled through the **CDP facilitator on Base mainnet** | 402 bodies carry `extensions.bazaar` (`x402::bazaar`) | Not listed | Mainnet: `payTo` + CDP API key, and DNS |
| Official MCP Registry | Yes (preview, API v0.1) | `mcp-publisher login` then `publish`; remote-only `server.json` | `integrations/mcp/server.json` (namespace `ai.paralens/*`, which needs domain proof for paralens.ai) | Not published | DNS (domain proof), owner's login |
| mcp.so | Yes | Web form at https://mcp.so/submit, reviewed | Server URL and repo | Not submitted | Owner approval, DNS |
| Glama | Yes | "Add Server" on https://glama.ai/mcp/servers; requirements not visible without an account | | Not submitted | Owner account |
| Smithery | Site live (now part of Arcade); its MCP proxy shut down 2026-10-31 | No publishing path found | | Skipped | |
| PulseMCP | Live, **submissions paused**; it points to the Official MCP Registry | | | Skipped | |
| x402.org ecosystem page | `/ecosystem` returns 404 | Unknown | | Not possible yet | |
| Agent Skills | Spec live (agentskills.io); no public directory found | Ship the skill in the repo; validate with `skills-ref validate` | `integrations/skill/paralens/SKILL.md` | In repo, not pushed | Owner push |
| GitHub | Yes | Public repository docs | `docs/agent-api/`, `integrations/` | Local branch `feat/agent-api` | Owner push |

## Framework compatibility (documentation-level, not separate integrations)

- **Any MCP client** (Claude, Claude Code, OpenAI Agents SDK, LangChain/LlamaIndex MCP adapters) can connect to `https://api.paralens.ai/mcp`. This is implemented and tested in-process, not yet against each framework.
- **Any x402 v2 client** (`@x402/fetch`, `@x402/axios`, the Python `x402` package, Coinbase AgentKit) can pay the REST routes. This is implemented to the v2 spec; the next step is an end-to-end test with a real client on Base Sepolia.
- No framework-specific packages (an ElizaOS plugin, CrewAI tools) are built yet. They would be thin wrappers over the REST routes; build one only when someone asks.
