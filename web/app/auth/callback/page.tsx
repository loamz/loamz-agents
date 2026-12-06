"use client";

import { useRouter } from "next/navigation";
import { useEffect } from "react";
import { useAuth } from "@/src/lib/auth";

export default function AuthCallbackPage() {
  const router = useRouter();
  const { ready, token } = useAuth();

  useEffect(() => {
    if (ready && token) {
      router.replace("/chat/");
    }
  }, [ready, token, router]);

  return (
    <div className="flex h-full items-center justify-center text-sm text-muted">
      Completing sign-in…
    </div>
  );
}
