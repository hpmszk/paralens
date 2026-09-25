import type { DisplayMoney, InventoryDeltaRow } from "@/features/txn/lib/types/tx-report";

export function shortAddress(value?: string, head = 6, tail = 4) {
  if (!value) return "unknown";
  if (value.length <= head + tail + 3) return value;
  return `${value.slice(0, head)}...${value.slice(-tail)}`;
}

export function etherscanAddressUrl(address: string) {
  return `https://etherscan.io/address/${address}`;
}

export function formatBlock(block: number) {
  return new Intl.NumberFormat("en-US").format(block);
}

export function moneyText(value?: DisplayMoney) {
  if (!value) return "-";
  if (value.available) return value.text;
  if (value.reason === "unpriced") return "Unpriced";
  return value.reason ? `Unavailable (${value.reason})` : "Unavailable";
}

export function signedMoneyText(value?: DisplayMoney, sign?: "positive" | "negative" | "auto") {
  if (!value?.available) return moneyText(value);
  const normalized = normalizeMoneySign(value.text);
  if (sign === "positive") return `+${stripMoneySign(normalized)}`;
  if (sign === "negative") return `-${stripMoneySign(normalized)}`;
  const parsed = parseUsd(value);
  if (parsed === null || parsed === 0) return stripMoneySign(normalized);
  return parsed > 0 ? `+${stripMoneySign(normalized)}` : `-${stripMoneySign(normalized)}`;
}

export function moneyTone(value?: DisplayMoney) {
  const parsed = parseUsd(value);
  if (parsed === null || parsed === 0) return "text-white";
  return parsed > 0 ? "text-pl-lime" : "text-pl-danger";
}

export function signedQuantity(quantity: string, direction: string) {
  const prefix = direction === "Inflow" ? "+" : direction === "Outflow" ? "-" : "";
  return `${prefix}${quantity.replace(/^[+-]/, "")}`;
}

export function parseUsd(value?: DisplayMoney) {
  if (!value?.available) return null;
  const normalized = value.text.replace(/[$,]/g, "").trim();
  if (normalized === "" || normalized === "—") return null;
  const parsed = Number(normalized);
  return Number.isFinite(parsed) ? parsed : null;
}

export function compactTokenList(value: string, max = 3) {
  if (!value) return "None detected";
  const tokens = value.split(",").map((item) => item.trim()).filter(Boolean);
  if (tokens.length <= max) return value;
  return `${tokens.slice(0, max).join(", ")} +${tokens.length - max} more`;
}

export function groupDeltasByAsset(rows: InventoryDeltaRow[]) {
  const map = new Map<string, InventoryDeltaRow[]>();
  for (const row of rows) {
    const key = `${row.asset_label}:${row.direction}`;
    const existing = map.get(key) ?? [];
    existing.push(row);
    map.set(key, existing);
  }
  return Array.from(map.entries()).map(([key, grouped]) => {
    const [assetLabel, direction] = key.split(":");
    const usd = grouped.reduce((sum, row) => sum + (parseUsd(row.usd) ?? 0), 0);
    return { assetLabel, direction, rows: grouped, usd };
  });
}

export function txHashPath(hash: string) {
  return `/tx/${encodeURIComponent(hash.trim())}`;
}

function normalizeMoneySign(text: string) {
  if (text.startsWith("$-")) return `-$${text.slice(2)}`;
  if (text.startsWith("$+")) return `+$${text.slice(2)}`;
  return text;
}

function stripMoneySign(text: string) {
  return text.replace(/^[+-]/, "").replace(/^\$[+-]/, "$");
}

