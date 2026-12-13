import { describe, expect, it } from "vitest";
import type { Permission, PermissionChoice } from "@/src/lib/api";
import {
  defaultPermissions,
  inMarketTab,
  isBlockedAll,
  isConnected,
  isOffered,
  isSimpleInstall,
  mergePermissionChange,
} from "../components/marketplace/installLogic";

describe("defaultPermissions", () => {
  it("uses each permission group's default choice", () => {
    const permissions: Permission[] = [
      { group: "read", label: "Read issues", default: "allow" },
      { group: "write", label: "Create issues", default: "ask" },
      { group: "delete", label: "Delete issues", default: "block" },
    ];
    expect(defaultPermissions({ permissions })).toEqual({
      read: "allow",
      write: "ask",
      delete: "block",
    });
  });

  it("defaults write and delete to ask and read to allow when default is unspecified", () => {
    const permissions = [
      { group: "read", label: "Read files" },
      { group: "write", label: "Edit files" },
      { group: "delete", label: "Delete files" },
    ] as unknown as Permission[];
    expect(defaultPermissions({ permissions })).toEqual({
      read: "allow",
      write: "ask",
      delete: "ask",
    });
  });

  it("returns an empty map when there are no permissions", () => {
    expect(defaultPermissions({ permissions: [] })).toEqual({});
  });
});

describe("isSimpleInstall", () => {
  it("allows read-only skills and tools with no needs", () => {
    expect(
      isSimpleInstall({
        kind: "skill",
        needs: null,
        permissions: [{ group: "read", label: "Read workspace", default: "allow" }],
      }),
    ).toBe(true);
    expect(
      isSimpleInstall({
        kind: "tool",
        needs: undefined,
        permissions: [],
      }),
    ).toBe(true);
  });

  it("rejects connectors even when read-only", () => {
    expect(
      isSimpleInstall({
        kind: "connector",
        needs: null,
        permissions: [{ group: "read", label: "Read docs", default: "allow" }],
      }),
    ).toBe(false);
  });

  it("rejects items with write or delete permissions", () => {
    expect(
      isSimpleInstall({
        kind: "skill",
        needs: null,
        permissions: [
          { group: "read", label: "Read", default: "allow" },
          { group: "write", label: "Write", default: "ask" },
        ],
      }),
    ).toBe(false);
    expect(
      isSimpleInstall({
        kind: "tool",
        needs: null,
        permissions: [{ group: "delete", label: "Delete", default: "ask" }],
      }),
    ).toBe(false);
  });

  it("rejects items that have needs", () => {
    expect(
      isSimpleInstall({
        kind: "skill",
        needs: "oauth:google",
        permissions: [{ group: "read", label: "Read", default: "allow" }],
      }),
    ).toBe(false);
  });
});

describe("isBlockedAll", () => {
  const perms: Permission[] = [
    { group: "read", label: "Read", default: "allow" },
    { group: "write", label: "Write", default: "ask" },
  ];

  it("returns false when permissions list is empty", () => {
    expect(isBlockedAll({ permissions: [] }, {})).toBe(false);
  });

  it("returns true only when every permission resolves to block", () => {
    expect(isBlockedAll({ permissions: perms }, { read: "block", write: "block" })).toBe(true);
    expect(isBlockedAll({ permissions: perms }, { read: "block", write: "ask" })).toBe(false);
    expect(isBlockedAll({ permissions: perms }, { read: "block" })).toBe(false);
  });

  it("respects default block when override is not present", () => {
    const blockedByDefault: Permission[] = [
      { group: "read", label: "Read", default: "block" },
    ];
    expect(isBlockedAll({ permissions: blockedByDefault }, {})).toBe(true);
  });
});

describe("mergePermissionChange", () => {
  it("returns a new map with the updated group without mutating the input", () => {
    const initial: Record<string, PermissionChoice> = { read: "allow", write: "ask" };
    const next = mergePermissionChange(initial, "write", "allow");
    expect(next).toEqual({ read: "allow", write: "allow" });
    expect(initial).toEqual({ read: "allow", write: "ask" });
  });

  it("adds a new group if not previously present", () => {
    const next = mergePermissionChange({ read: "allow" }, "delete", "block");
    expect(next).toEqual({ read: "allow", delete: "block" });
  });
});

describe("inMarketTab", () => {
  it("routes skills, tools/connectors, and plugins to their respective tabs", () => {
    expect(inMarketTab({ kind: "skill" }, "skills")).toBe(true);
    expect(inMarketTab({ kind: "skill" }, "connectors")).toBe(false);
    expect(inMarketTab({ kind: "skill" }, "plugins")).toBe(false);

    expect(inMarketTab({ kind: "tool" }, "tools")).toBe(true);
    expect(inMarketTab({ kind: "tool" }, "connectors")).toBe(false);
    expect(inMarketTab({ kind: "connector" }, "connectors")).toBe(true);
    expect(inMarketTab({ kind: "tool" }, "skills")).toBe(false);
    expect(inMarketTab({ kind: "connector" }, "plugins")).toBe(false);

    expect(inMarketTab({ kind: "plugin" }, "plugins")).toBe(true);
    expect(inMarketTab({ kind: "plugin" }, "skills")).toBe(false);
    expect(inMarketTab({ kind: "plugin" }, "connectors")).toBe(false);
  });

  it("maps agent templates to the agents tab", () => {
    expect(inMarketTab({ kind: "agent" }, "agents")).toBe(true);
    expect(inMarketTab({ kind: "agent" }, "skills")).toBe(false);
    expect(inMarketTab({ kind: "agent" }, "tools")).toBe(false);
    expect(inMarketTab({ kind: "agent" }, "connectors")).toBe(false);
    expect(inMarketTab({ kind: "agent" }, "plugins")).toBe(false);
  });
});

describe("connectors", () => {
  const exa = { id: "exa", kind: "connector" as const, mcp_url: "https://mcp.exa.ai/mcp" };

  it("offers only those with an address to connect to", () => {
    expect(isOffered(exa)).toBe(true);
    expect(isOffered({ kind: "connector", mcp_url: null })).toBe(false);
    expect(isOffered({ kind: "skill", mcp_url: null })).toBe(true);
  });

  it("knows a connected service by its address, or by its name when the address is not shown", () => {
    expect(isConnected(exa, [])).toBe(false);
    expect(isConnected(exa, [{ name: "search", address: "https://mcp.exa.ai/mcp" }])).toBe(true);
    expect(isConnected(exa, [{ name: "exa", address: null }])).toBe(true);
    expect(isConnected(exa, [{ name: "notion", address: "https://mcp.notion.com/mcp" }])).toBe(false);
  });

  it("treats an address with and without its final slash as one", () => {
    const stripe = { id: "stripe", mcp_url: "https://mcp.stripe.com" };
    expect(isConnected(stripe, [{ name: "pay", address: "https://mcp.stripe.com/" }])).toBe(true);
  });
});
