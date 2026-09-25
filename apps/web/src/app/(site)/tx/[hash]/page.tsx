import TxnReportScreen from "@/features/txn/screens/TxnReportScreen";

type TxPageProps = {
  params: Promise<{ hash: string }>;
};

export default async function TxHashPage({ params }: TxPageProps) {
  const { hash } = await params;
  return <TxnReportScreen hash={hash} />;
}

