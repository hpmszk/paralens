import { ExternalLink } from "lucide-react";
import { etherscanAddressUrl, shortAddress } from "@/features/txn/lib/format";

export function AddressLink({
  address,
  head = 6,
  tail = 4,
  className = "",
}: {
  address?: string;
  head?: number;
  tail?: number;
  className?: string;
}) {
  if (!address) return <span className={className}>unknown</span>;

  return (
    <a
      href={etherscanAddressUrl(address)}
      target="_blank"
      rel="noreferrer"
      className={`inline-flex items-center gap-1 underline decoration-white/15 underline-offset-4 transition hover:text-pl-lime hover:decoration-pl-lime/70 ${className}`}
    >
      {shortAddress(address, head, tail)}
      <ExternalLink size={12} aria-hidden="true" />
    </a>
  );
}

