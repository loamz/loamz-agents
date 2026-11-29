import { useEffect, useState } from "react";

export function usePhone(): boolean {
  const [phone, setPhone] = useState(() => window.matchMedia("(max-width: 899px)").matches);
  useEffect(() => {
    const q = window.matchMedia("(max-width: 899px)");
    const on = () => setPhone(q.matches);
    q.addEventListener("change", on);
    return () => q.removeEventListener("change", on);
  }, []);
  return phone;
}

/** The chat list's measurements on a phone: row height, picture, and the size of the name line. */
export const PHONE_ROW = { h: 68, av: 48, name: "text-base font-medium", line: "text-sm" };
