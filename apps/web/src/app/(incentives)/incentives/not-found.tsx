import Link from "next/link";
import { TopBar } from "@/features/incentives/components/shell/TopBar";
import { EmptyState, PageHeader } from "@/features/incentives/components/ui/Card";

export default function NotFound() {
  return (
    <>
      <TopBar crumbs={[{ label: "Not found" }]} />
      <div className="content">
        <PageHeader title="Nothing here" />
        <EmptyState title="That reading is not in the store">
          <p className="empty-body">
            Run ids are content ids of a run&rsquo;s pinned inputs, so they change
            whenever the inputs do. A link to an earlier reading stops resolving
            once the store is cleared.
          </p>
          <p className="empty-body">
            <Link href="/incentives" style={{ color: "var(--data)" }}>
              Back to overview →
            </Link>
          </p>
        </EmptyState>
      </div>
    </>
  );
}
