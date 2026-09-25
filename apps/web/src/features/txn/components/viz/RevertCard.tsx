import { AlertTriangle } from "lucide-react";
import type { TxReport } from "@/features/txn/lib/types/tx-report";
import { moneyText } from "@/features/txn/lib/format";

export function RevertCard({ report }: { report: TxReport }) {
  return (
    <section data-report-section className="card border-pl-danger/35 bg-pl-danger/5 p-6">
      <div className="flex items-start gap-4">
        <AlertTriangle className="text-pl-danger" />
        <div>
          <div className="text-xs uppercase font-mono tracking-[0.04em] text-pl-danger">Reverted</div>
          <h2 className="mt-2 text-2xl font-semibold tracking-tight">Execution failed but gas was spent</h2>
          <p className="mt-3 text-sm text-pl-muted">Gas used: {report.execution.gas_used}. Gas cost: {moneyText(report.execution.gas_cost_usd)}.</p>
        </div>
      </div>
    </section>
  );
}

