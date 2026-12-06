"use client";

import { useRouter } from "next/navigation";
import { useEffect } from "react";

export default function HomePage() {
  const router = useRouter();
  useEffect(() => {
    router.replace("/chat/");
  }, [router]);

  return (
    <div className="flex h-full items-center justify-center text-sm text-muted">
      Opening Chat…
    </div>
  );
}
