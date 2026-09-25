import { EmptyState } from "@/features/incentives/components/ui/Card";

// Deliberately says nothing about why: an unknown program, a missing link and
// a revoked key must look identical.
export default function ProgramNotFound() {
  return (
    <div className="content">
      <EmptyState title="This report is not available">
        <p className="empty-body">
          Report links are private. If you were sent one, open it again from the original
          message; a link stops working when it is replaced.
        </p>
      </EmptyState>
    </div>
  );
}
