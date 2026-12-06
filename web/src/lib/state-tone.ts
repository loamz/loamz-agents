export function stateTone(state: string): "success" | "danger" | "warning" | "neutral" {
  if (state === "succeeded") return "success";
  if (state === "failed" || state === "cancelled") return "danger";
  if (state === "running" || state === "awaiting_approval") return "warning";
  return "neutral";
}
