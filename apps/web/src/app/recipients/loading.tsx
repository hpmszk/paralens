import { PageSkeleton } from "@/components/ui/Loading";

export default function Loading() {
  return <PageSkeleton metrics={4} cards={2} />;
}
