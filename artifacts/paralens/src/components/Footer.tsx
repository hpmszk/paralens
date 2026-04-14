export function Footer() {
  return (
    <footer className="w-full py-8 border-t border-border bg-background z-30 relative">
      <div className="max-w-7xl mx-auto px-6 flex flex-col md:flex-row items-center justify-between text-xs font-mono text-muted-foreground">
        <div>paralens.ai</div>
        <div>&copy; {new Date().getFullYear()} Paralens. All rights reserved.</div>
      </div>
    </footer>
  );
}
