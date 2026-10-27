import { createContext, useContext, useMemo, type ReactNode } from "react";
import type { Me } from "../../../api";
import type { AuthUser } from "../types";

/** Who is signed in, from the chat app's own session (the console used to ask its own server). */
type AuthContextType = {
  user: AuthUser | null; isAuthenticated: boolean; isAdmin: boolean; isLoading: boolean; spotifyAuth: boolean; workspaceAuth: boolean;
  login: (organization?: string) => void; loginWithSpotify: () => void; loginWithWorkspace: () => void; logout: () => Promise<void>; checkAuth: () => Promise<void>;
};
const AuthContext = createContext<AuthContextType | undefined>(undefined);

export function AuthProvider({ me, onSignOut, children }: { me: Me; onSignOut: () => void; children: ReactNode }) {
  const value = useMemo<AuthContextType>(() => ({
    user: { email: me.email ?? undefined, name: me.name ?? undefined, isAdmin: !!me.admin },
    isAuthenticated: true, isAdmin: !!me.admin, isLoading: false, spotifyAuth: false, workspaceAuth: false,
    login: () => undefined, loginWithSpotify: () => undefined, loginWithWorkspace: () => undefined,
    logout: async () => onSignOut(), checkAuth: async () => undefined,
  }), [me, onSignOut]);
  return <AuthContext.Provider value={value}>{children}</AuthContext.Provider>;
}

export function useAuth() {
  const context = useContext(AuthContext);
  if (!context) throw new Error("useAuth must be used within an AuthProvider");
  return context;
}
