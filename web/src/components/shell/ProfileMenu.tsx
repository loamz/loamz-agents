import { useState } from "react";
import {
  Building2,
  Check,
  ChevronsUpDown,
  Copy,
  Laptop,
  LogOut,
  Moon,
  Plus,
  Sun,
  type LucideIcon,
} from "lucide-react";
import {
  Menu,
  MenuContent,
  MenuItem,
  MenuSeparator,
  MenuSub,
  MenuSubContent,
  MenuSubTrigger,
  MenuTrigger,
  cn,
  toast,
  useSidebarCollapsed,
} from "@/src/design";
import { useAuth } from "@/src/lib/auth";
import { setThemePreference, themePreference, type ThemePreference } from "@/src/lib/theme";

/** Two letters for the person: of their first and last name, or the first two of the only name. */
export function initials(name: string): string {
  const words = name.split(/[\s@._-]+/).filter(Boolean);
  const letters =
    words.length > 1
      ? [words[0], words[words.length - 1]].map((word) => word?.charAt(0)).join("")
      : (words[0] ?? "?").slice(0, 2);
  return letters.toUpperCase();
}

/** The person at the foot of the sidebar, as in Loamz Data: who they are and where, and the menu for both. */
export function ProfileMenu({ onCreate }: { onCreate: () => void }) {
  const { serverMe, me, workspaces, workspace, signOut } = useAuth();
  const collapsed = useSidebarCollapsed();
  const name = serverMe?.name || me?.name || me?.email || "Account";
  const subject = serverMe?.subject || me?.user || "";
  const here = workspaces.find((w) => w.id === workspace)?.name;
  return (
    <Menu>
      <MenuTrigger asChild>
        <button
          type="button"
          aria-label={here ? `${name}, workspace ${here}` : name}
          title={collapsed ? name : undefined}
          className={cn(
            "flex w-full cursor-pointer items-center gap-2.5 rounded-md text-left transition-colors hover:bg-card-hover data-[state=open]:bg-card-hover focus-visible:outline-2 focus-visible:outline-accent",
            collapsed ? "h-control-md justify-center" : "h-12 px-2",
          )}
        >
          <Avatar name={name} small={collapsed} />
          {!collapsed && (
            <>
              <span className="min-w-0 flex-1">
                <span className="block truncate text-sm font-medium text-foreground">{name}</span>
                {here && <span className="block truncate text-xs text-muted">{here}</span>}
              </span>
              <ChevronsUpDown className="shrink-0 text-muted" aria-hidden />
            </>
          )}
        </button>
      </MenuTrigger>
      <MenuContent side="top" align="start" sideOffset={8} className="w-56">
        <div className="px-2.5 py-1.5">
          <p className="truncate text-sm font-semibold text-foreground">{name}</p>
          {me?.email && <p className="truncate text-xs text-muted">{me.email}</p>}
        </div>
        <MenuSeparator />
        <WorkspaceChoice onCreate={onCreate} />
        <ThemeChoice />
        <MenuSeparator />
        {subject && (
          <MenuItem
            onSelect={() => {
              void navigator.clipboard?.writeText(subject);
              toast.success("Copied subject ID");
            }}
          >
            <Copy /> Copy subject ID
          </MenuItem>
        )}
        <MenuItem onSelect={signOut}>
          <LogOut /> Sign out
        </MenuItem>
      </MenuContent>
    </Menu>
  );
}

function Avatar({ name, small }: { name: string; small: boolean }) {
  return (
    <span
      aria-hidden
      className={cn(
        "flex shrink-0 items-center justify-center rounded-full bg-accent/20 font-semibold text-accent",
        small ? "size-7 text-2xs" : "size-8 text-xs",
      )}
    >
      {initials(name)}
    </span>
  );
}

/** The workspaces the person is in, and a new one for those who may make it. */
function WorkspaceChoice({ onCreate }: { onCreate: () => void }) {
  const { serverMe, workspaces, workspace, setWorkspace } = useAuth();
  const mayCreate = serverMe?.may_create_workspaces ?? false;
  if (!workspaces.length && !mayCreate) return null;
  return (
    <MenuSub>
      <MenuSubTrigger>
        <span className="flex items-center gap-2">
          <Building2 className="text-muted" /> Workspace
        </span>
      </MenuSubTrigger>
      <MenuSubContent className="max-h-80 overflow-y-auto">
        {workspaces.map((w) => (
          <MenuItem key={w.id} onSelect={() => setWorkspace(w.id)}>
            <Check className={cn(w.id !== workspace && "invisible")} />
            <span className="truncate">{w.name}</span>
          </MenuItem>
        ))}
        {mayCreate && (
          <>
            {workspaces.length > 0 && <MenuSeparator />}
            <MenuItem onSelect={onCreate}>
              <Plus /> New workspace
            </MenuItem>
          </>
        )}
      </MenuSubContent>
    </MenuSub>
  );
}

const THEMES: readonly { value: ThemePreference; label: string; icon: LucideIcon }[] = [
  { value: "light", label: "Light", icon: Sun },
  { value: "dark", label: "Dark", icon: Moon },
  { value: "system", label: "Same as this device", icon: Laptop },
];

function ThemeChoice() {
  const [chosen, setChosen] = useState(themePreference);
  return (
    <div
      role="radiogroup"
      aria-label="Theme"
      className="mx-1.5 my-1 flex gap-0.5 rounded-md border border-border bg-background/50 p-0.5"
    >
      {THEMES.map(({ value, label, icon: Icon }) => (
        <button
          key={value}
          type="button"
          role="radio"
          aria-checked={chosen === value}
          aria-label={label}
          title={label}
          onClick={() => {
            setThemePreference(value);
            setChosen(value);
          }}
          className={cn(
            "flex h-7 flex-1 cursor-pointer items-center justify-center rounded transition-colors focus-visible:outline-2 focus-visible:outline-accent",
            chosen === value ? "bg-accent text-accent-foreground" : "text-muted hover:text-foreground",
          )}
        >
          <Icon />
        </button>
      ))}
    </div>
  );
}
