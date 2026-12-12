import { useEffect } from "react";
import { useAuth } from "@/src/lib/auth";
import { takeReturnPath } from "@/src/lib/oidc";
import { useRouter } from "@/src/lib/router";

export default function AuthCallbackPage() {
  const router = useRouter();
  const { ready, token } = useAuth();

  useEffect(() => {
    if (ready && token) {
      router.replace(takeReturnPath());
    }
  }, [ready, token, router]);

  return (
    <div className="flex h-full items-center justify-center text-sm text-muted">
      Completing sign-in…
    </div>
  );
}
