# Workspace

## Overview

pnpm workspace monorepo using TypeScript. Each package manages its own dependencies.

## Stack

- **Monorepo tool**: pnpm workspaces
- **Node.js version**: 24
- **Package manager**: pnpm
- **TypeScript version**: 5.9
- **API framework**: Express 5
- **Database**: PostgreSQL + Drizzle ORM
- **Validation**: Zod (`zod/v4`), `drizzle-zod`
- **API codegen**: Orval (from OpenAPI spec)
- **Build**: esbuild (CJS bundle)

## Key Commands

- `pnpm run typecheck` — full typecheck across all packages
- `pnpm run build` — typecheck + build all packages
- `pnpm --filter @workspace/api-spec run codegen` — regenerate API hooks and Zod schemas from OpenAPI spec
- `pnpm --filter @workspace/db run push` — push DB schema changes (dev only)
- `pnpm --filter @workspace/api-server run dev` — run API server locally

## Artifacts

### Paralens Landing Page (`artifacts/paralens`)
- **Type**: React + Vite, frontend-only, no backend
- **Preview path**: `/`
- **Purpose**: High-end infrastructure-grade landing page for Paralens onchain data intelligence product
- **Key dependencies**: three.js (WebGL wave animation), gsap + ScrollTrigger (GSAP magnetic transitions), Inter font (Google Fonts)
- **Design**: Strictly black/white/grayscale, Inter font, zero gradients/glow/glassmorphism
- **Sections**: Nav, Hero (Three.js wave), Capabilities (GSAP step scroll), Technical, API, CTA, Footer
- **Notes**: WebGL animation requires GPU; gracefully degrades to clean black background in no-GPU environments

See the `pnpm-workspace` skill for workspace structure, TypeScript setup, and package details.
