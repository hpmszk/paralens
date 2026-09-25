import Link from "next/link";
import { Logo } from "@/components/Logo";

export default function NotFoundScreen() {
  return (
    <div className="flex min-h-screen flex-col items-center justify-center gap-6 bg-background px-6 text-center text-foreground">
      <Logo size={32} />
      <div>
        <p className="text-label mb-3">404</p>
        <h1 className="font-heading text-3xl">This page could not be found.</h1>
      </div>
      <Link href="/" className="btn btn-secondary btn-sm">
        Back to paralens.ai
      </Link>
    </div>
  );
}
