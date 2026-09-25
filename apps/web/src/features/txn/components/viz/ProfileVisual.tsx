import type { TxReport } from "@/features/txn/lib/types/tx-report";
import type { ViewProfile } from "@/features/txn/lib/view-profile";
import { TokenFlow } from "@/features/txn/components/viz/TokenFlow";
import { MovementLanes } from "@/features/txn/components/viz/MovementLanes";
import { DeployCard } from "@/features/txn/components/viz/DeployCard";
import { RevertCard } from "@/features/txn/components/viz/RevertCard";
import { MotifConstellation } from "@/features/txn/components/viz/MotifConstellation";
import { PositionEffects } from "@/features/txn/components/viz/PositionEffects";

export function ProfileVisual({ report, profile }: { report: TxReport; profile: ViewProfile }) {
  switch (profile.primaryViz) {
    case "token-flow":
      return <TokenFlow report={report} />;
    case "movement-lanes":
    case "approval-split":
      return <MovementLanes report={report} profile={profile} />;
    case "deploy-card":
      return <DeployCard report={report} />;
    case "revert-card":
      return <RevertCard report={report} />;
    case "position-effects":
      return <PositionEffects report={report} profile={profile} />;
    default:
      return <MotifConstellation report={report} profile={profile} />;
  }
}

