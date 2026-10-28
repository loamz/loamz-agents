"use client";

import { useEffect, useMemo, useState } from "react";
import { Camera, Check, Trash2 } from "lucide-react";
import { Avatar } from "../../../../Avatar";
import { AgentPicture } from "../../../AgentPicture";
import { LookIcon, useLooks, type AgentLook } from "../../../look";
import { Button, FilePicker, Popover, PopoverContent, PopoverTrigger, Segmented, cn, toast } from "../../../../design";

const MAX_BYTES = 5 * 1024 * 1024;

/** What is to happen to the picture on Save: a new photo, or the current one removed. */
export type Photo = { file: File } | { remove: true } | null;

/** An agent's or a group's picture, which opens the choice of how it looks: an icon on a colour (from the server's list), or a photo.
 * Nothing is saved here: the page that owns it applies `look` and `photo` when it is saved. `avatar` is the photo already saved. */
export function PicturePicker({ name, avatar, look, onLook, photo, onPhoto, size = 56 }: {
  name: string;
  avatar?: string | null;
  look: AgentLook | null;
  onLook: (look: AgentLook | null) => void;
  photo: Photo;
  onPhoto: (photo: Photo) => void;
  size?: number;
}) {
  const looks = useLooks();
  const [tab, setTab] = useState<"icon" | "photo">(avatar ? "photo" : "icon");
  const chosen = photo && "file" in photo ? photo.file : null;
  const preview = useMemo(() => (chosen ? URL.createObjectURL(chosen) : null), [chosen]);
  useEffect(() => () => { if (preview) URL.revokeObjectURL(preview); }, [preview]);
  // What is shown now: the photo about to be saved, else the saved one unless it is being removed, else the icon, else the letter.
  const keeping = avatar && !photo ? avatar : null;
  const hasPhoto = !!preview || !!keeping;
  const shown = name.trim() || "Your agent";
  const picture = (px: number) => (preview ? <Avatar name={shown} src={preview} look={look} size={px} /> : <AgentPicture name={shown} avatar={keeping} look={look} size={px} />);

  const setLook = (change: Partial<AgentLook>) => {
    const first = looks?.icons[0]?.id, tone = looks?.colors[0]?.id;
    if (first && tone) onLook({ icon: look?.icon ?? first, color: look?.color ?? tone, ...change });
  };
  const choose = (file: File) => {
    if (!/^image\/(png|jpeg|webp)$/.test(file.type)) return toast.error("Choose a PNG, JPEG or WebP picture.");
    if (file.size > MAX_BYTES) return toast.error("That picture is larger than 5 MB.");
    onPhoto({ file });
  };
  const dropPhoto = () => onPhoto(keeping ? { remove: true } : null);

  return (
    <Popover>
      <PopoverTrigger asChild>
        <button type="button" aria-label="Change picture" className="relative shrink-0 cursor-pointer rounded-full focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent" style={{ width: size, height: size }}>
          {picture(size)}
          <span aria-hidden className="absolute -bottom-0.5 -right-0.5 grid size-6 place-items-center rounded-full bg-card text-foreground shadow ring-2 ring-background"><Camera className="icon-free size-3.5" /></span>
        </button>
      </PopoverTrigger>
      <PopoverContent className="w-80 space-y-4 p-4" align="start">
        <div className="flex items-center gap-3">
          {picture(48)}
          <Segmented label="Picture type" value={tab} onChange={setTab} options={[{ value: "icon", label: "Icon" }, { value: "photo", label: "Photo" }]} />
        </div>
        {tab === "icon" ? (
          <>
            <div role="group" aria-label="Icon" className="grid grid-cols-8 gap-1">
              {looks?.icons.map((i) => {
                const on = !hasPhoto && look?.icon === i.id;
                return (
                  <button key={i.id} type="button" aria-label={i.label} aria-pressed={on} title={i.label}
                    onClick={() => { setLook({ icon: i.id }); if (hasPhoto) dropPhoto(); }}
                    className={cn("grid size-8 cursor-pointer place-items-center rounded-md text-muted transition-colors hover:bg-card-hover hover:text-foreground", on && "bg-accent/20 text-foreground")}>
                    <LookIcon svg={i.svg} size={18} />
                  </button>
                );
              })}
            </div>
            <div role="group" aria-label="Colour" className="flex flex-wrap gap-2">
              {looks?.colors.map((c) => (
                <button key={c.id} type="button" aria-label={c.label} aria-pressed={look?.color === c.id} title={c.label} onClick={() => setLook({ color: c.id })}
                  className="grid size-7 cursor-pointer place-items-center rounded-full ring-offset-2 ring-offset-card transition-shadow focus-visible:outline-2 focus-visible:outline-accent aria-pressed:ring-2 aria-pressed:ring-foreground"
                  style={{ background: c.tone }}>
                  {look?.color === c.id && <Check className="icon-free size-4 text-white" strokeWidth={3} />}
                </button>
              ))}
            </div>
            {!looks && <p className="text-xs text-muted">Loading the choices…</p>}
            {look && <Button variant="ghost" size="sm" className="-ml-2 text-muted" onClick={() => onLook(null)}>Use the first letter instead</Button>}
          </>
        ) : (
          <div className="space-y-2">
            <FilePicker multiple={false} accept="image/png,image/jpeg,image/webp" variant="secondary" size="sm" onFiles={([file]) => choose(file)}><Camera /> {hasPhoto ? "Choose another photo" : "Choose a photo"}</FilePicker>
            {hasPhoto && <Button variant="ghost" size="sm" className="ml-1" onClick={dropPhoto}><Trash2 /> Remove photo</Button>}
            <p className="text-xs text-muted">PNG, JPEG or WebP, up to 5 MB. It is saved with the page.</p>
          </div>
        )}
      </PopoverContent>
    </Popover>
  );
}
