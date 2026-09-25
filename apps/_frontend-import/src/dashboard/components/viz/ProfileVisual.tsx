import type { TxReport } from "@/dashboard/lib/types/tx-report";
import type { ViewProfile } from "@/dashboard/lib/view-profile";
import { TokenFlow } from "@/dashboard/components/viz/TokenFlow";
import { MovementLanes } from "@/dashboard/components/viz/MovementLanes";
import { DeployCard } from "@/dashboard/components/viz/DeployCard";
import { RevertCard } from "@/dashboard/components/viz/RevertCard";
import { MotifConstellation } from "@/dashboard/components/viz/MotifConstellation";
import { PositionEffects } from "@/dashboard/components/viz/PositionEffects";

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

