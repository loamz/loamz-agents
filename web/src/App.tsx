import { lazy, Suspense, type ComponentType } from "react";
import { ConsoleShell } from "@/src/components/ConsoleShell";
import { AuthProvider } from "@/src/lib/auth";
import { Link, normalizePath, usePathname } from "@/src/lib/router";

const HomePage = lazy(() => import("@/src/pages/HomePage"));
const AuthCallbackPage = lazy(() => import("@/src/pages/AuthCallbackPage"));
const NewAgentPage = lazy(() => import("@/src/pages/NewAgentPage"));
const NewWorkflowPage = lazy(() => import("@/src/pages/NewWorkflowPage"));

const ChatWorkspace = lazy(() =>
  import("@/src/components/chat/ChatWorkspace").then((m) => ({ default: m.ChatWorkspace })),
);
const AgentsWorkspace = lazy(() =>
  import("@/src/components/agents/AgentsWorkspace").then((m) => ({ default: m.AgentsWorkspace })),
);
const MarketplaceWorkspace = lazy(() =>
  import("@/src/components/marketplace/MarketplaceWorkspace").then((m) => ({ default: m.MarketplaceWorkspace })),
);
const SkillsWorkspace = lazy(() =>
  import("@/src/components/skills/SkillsWorkspace").then((m) => ({ default: m.SkillsWorkspace })),
);
const KnowledgeWorkspace = lazy(() =>
  import("@/src/components/knowledge/KnowledgeWorkspace").then((m) => ({ default: m.KnowledgeWorkspace })),
);
const ConnectionsWorkspace = lazy(() =>
  import("@/src/components/connections/ConnectionsWorkspace").then((m) => ({ default: m.ConnectionsWorkspace })),
);
const WorkflowsWorkspace = lazy(() =>
  import("@/src/components/workflows/WorkflowsWorkspace").then((m) => ({ default: m.WorkflowsWorkspace })),
);
const WorkflowRunView = lazy(() =>
  import("@/src/components/workflows/WorkflowRunView").then((m) => ({ default: m.WorkflowRunView })),
);
const ApprovalsWorkspace = lazy(() =>
  import("@/src/components/approvals/ApprovalsWorkspace").then((m) => ({ default: m.ApprovalsWorkspace })),
);
const RunsWorkspace = lazy(() =>
  import("@/src/components/runs/RunsWorkspace").then((m) => ({ default: m.RunsWorkspace })),
);
const MembersWorkspace = lazy(() =>
  import("@/src/components/members/MembersWorkspace").then((m) => ({ default: m.MembersWorkspace })),
);
const SettingsWorkspace = lazy(() =>
  import("@/src/components/settings/SettingsWorkspace").then((m) => ({ default: m.SettingsWorkspace })),
);

const ROUTES: Record<string, { component: ComponentType; label: string }> = {
  "/": { component: HomePage, label: "Opening…" },
  "/auth/callback": { component: AuthCallbackPage, label: "Completing sign-in…" },
  "/chat": { component: ChatWorkspace, label: "Loading chat…" },
  "/agents": { component: AgentsWorkspace, label: "Loading agents…" },
  "/agents/new": { component: NewAgentPage, label: "Loading…" },
  "/marketplace": { component: MarketplaceWorkspace, label: "Loading marketplace…" },
  "/skills": { component: SkillsWorkspace, label: "Loading skills…" },
  "/knowledge": { component: KnowledgeWorkspace, label: "Loading knowledge…" },
  "/connections": { component: ConnectionsWorkspace, label: "Loading connections…" },
  "/workflows": { component: WorkflowsWorkspace, label: "Loading workflows…" },
  "/workflows/new": { component: NewWorkflowPage, label: "Loading…" },
  "/workflows/run": { component: WorkflowRunView, label: "Loading run…" },
  "/approvals": { component: ApprovalsWorkspace, label: "Loading…" },
  "/runs": { component: RunsWorkspace, label: "Loading…" },
  "/members": { component: MembersWorkspace, label: "Loading…" },
  "/settings": { component: SettingsWorkspace, label: "Loading…" },
};

function NotFoundScreen() {
  return (
    <div className="flex h-full flex-col items-center justify-center gap-3 p-6 text-center">
      <h1 className="text-lg font-semibold text-foreground">Page not found</h1>
      <p className="text-sm text-muted">There is nothing at this address.</p>
      <Link href="/chat/" className="text-sm font-medium text-accent hover:underline">
        Go to Chat
      </Link>
    </div>
  );
}

function PageContent() {
  const pathname = normalizePath(usePathname());
  const route = ROUTES[pathname];
  if (!route) return <NotFoundScreen />;
  const Component = route.component;
  return (
    <Suspense
      fallback={
        <div className="flex h-full items-center justify-center text-sm text-muted">
          {route.label}
        </div>
      }
    >
      <Component />
    </Suspense>
  );
}

export function App() {
  return (
    <AuthProvider>
      <ConsoleShell>
        <PageContent />
      </ConsoleShell>
    </AuthProvider>
  );
}
