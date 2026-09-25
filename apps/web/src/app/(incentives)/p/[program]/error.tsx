"use client";

import { EmptyState } from "@/features/incentives/components/ui/Card";

export default function ProgramError({ reset }: { error: Error; reset: () => void }) {
  return (
    <div className="content">
      <EmptyState title="The report could not be loaded just now">
        <p className="empty-body">
          The measurement service did not answer. Nothing is wrong with your link.{" "}
          <button type="button" className="control" onClick={reset}>
            Try again
          </button>
        </p>
      </EmptyState>
    </div>
  );
}
