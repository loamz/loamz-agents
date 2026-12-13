import { Input } from "@/src/design";

/** A secret that is typed once and never shown again. */
export function SecretField({
  label,
  hint,
  value,
  onChange,
}: {
  label: string;
  hint: string;
  value: string;
  onChange: (value: string) => void;
}) {
  return (
    <div className="space-y-1.5">
      <label className="block space-y-1.5">
        <span className="block text-xs font-medium text-foreground">{label}</span>
        <Input type="password" autoComplete="off" value={value} onChange={(e) => onChange(e.target.value)} />
      </label>
      <p className="text-2xs text-muted">{hint} Stored encrypted on the server and never shown again.</p>
    </div>
  );
}
