"use client";

import { useCallback, useEffect, useRef, useState } from "react";
import { Loader2, Pause, Play, Volume2 } from "lucide-react";
import { cn, toast } from "@/src/design";
import { AGENTS_API_BASE, formatProblem } from "@/src/lib/api";
import { useAuth } from "@/src/lib/auth";

interface AudioPlayerProps {
  /** The assistant message text to synthesize. */
  text: string;
}

type PlayerState = "idle" | "loading" | "playing" | "paused" | "error";

export function AudioPlayer({ text }: AudioPlayerProps) {
  const { token, workspace } = useAuth();
  const [playerState, setPlayerState] = useState<PlayerState>("idle");
  const [hasAudio, setHasAudio] = useState(false);
  const [errorTitle, setErrorTitle] = useState<string | null>(null);

  const audioRef = useRef<HTMLAudioElement | null>(null);
  const blobUrlRef = useRef<string | null>(null);
  const mountedRef = useRef(true);

  const disposeAudio = useCallback(() => {
    const currentAudio = audioRef.current;
    if (currentAudio) {
      currentAudio.pause();
      currentAudio.onended = null;
      currentAudio.onerror = null;
      currentAudio.onpause = null;
      currentAudio.onplay = null;
      currentAudio.src = "";
    }
    audioRef.current = null;

    if (blobUrlRef.current) {
      URL.revokeObjectURL(blobUrlRef.current);
      blobUrlRef.current = null;
    }
  }, []);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      disposeAudio();
    };
  }, [disposeAudio, text]);

  const fetchAndCreateAudio = useCallback(async (): Promise<HTMLAudioElement | null> => {
    if (!token) return null;
    setPlayerState("loading");
    setErrorTitle(null);

    try {
      const res = await fetch(
        `${AGENTS_API_BASE}/api/v1/workspaces/${encodeURIComponent(workspace)}/audio/speech`,
        {
          method: "POST",
          headers: {
            Authorization: `Bearer ${token}`,
            "Content-Type": "application/json",
          },
          body: JSON.stringify({ text: text.slice(0, 4096) }),
        },
      );
      if (!res.ok) {
        const problem = await res.json().catch(() => null);
        throw new Error(formatProblem(problem, `Speech failed (${res.status})`));
      }

      const blob = await res.blob();
      if (!mountedRef.current) return null;

      disposeAudio();
      const url = URL.createObjectURL(blob);
      const audio = new Audio(url);
      blobUrlRef.current = url;
      audioRef.current = audio;

      audio.onended = () => {
        if (mountedRef.current) setPlayerState("idle");
      };
      audio.onpause = () => {
        if (mountedRef.current && !audio.ended) {
          setPlayerState("paused");
        }
      };
      audio.onplay = () => {
        if (mountedRef.current) setPlayerState("playing");
      };
      audio.onerror = () => {
        const msg = "Couldn't play audio";
        if (mountedRef.current) {
          setPlayerState("error");
          setHasAudio(false);
          setErrorTitle(msg);
        }
        toast.error(msg);
        disposeAudio();
      };

      setHasAudio(true);
      return audio;
    } catch (err) {
      const msg = formatProblem(err, "Couldn't read that aloud");
      if (mountedRef.current) {
        setPlayerState("error");
        setHasAudio(false);
        setErrorTitle(msg);
      }
      toast.error(msg);
      return null;
    }
  }, [disposeAudio, text, token, workspace]);

  const handleClick = useCallback(async () => {
    if (playerState === "loading" || !token) return;

    if (playerState === "playing") {
      audioRef.current?.pause();
      setPlayerState("paused");
      return;
    }

    if (playerState === "error") {
      disposeAudio();
    }

    let audio = audioRef.current;
    if (!audio) {
      audio = await fetchAndCreateAudio();
      if (!audio) return;
    } else if (audio.duration > 0 && audio.currentTime >= audio.duration - 0.05) {
      audio.currentTime = 0;
    }

    try {
      await audio.play();
    } catch (err) {
      const msg = formatProblem(err, "Couldn't play audio");
      if (mountedRef.current) {
        setPlayerState("error");
        setHasAudio(false);
        setErrorTitle(msg);
      }
      toast.error(msg);
      disposeAudio();
    }
  }, [disposeAudio, fetchAndCreateAudio, playerState, token]);

  const failed = playerState === "error";
  const label =
    playerState === "playing"
      ? "Pause"
      : playerState === "loading"
        ? "Loading audio…"
        : failed
          ? (errorTitle ?? "Couldn't read that aloud: try again")
          : hasAudio
            ? "Play saved speech"
            : "Listen";

  return (
    <button
      type="button"
      onClick={() => void handleClick()}
      disabled={playerState === "loading" || !token || !text.trim()}
      aria-label={label}
      title={label}
      className={cn(
        "flex h-6 w-6 cursor-pointer items-center justify-center rounded-md transition-colors hover:bg-card-hover disabled:cursor-not-allowed disabled:opacity-40",
        failed ? "text-danger" : "text-muted",
      )}
    >
      {playerState === "loading" ? (
        <Loader2 className="h-3.5 w-3.5 animate-spin" />
      ) : playerState === "playing" ? (
        <Pause className="h-3.5 w-3.5" />
      ) : hasAudio || playerState === "paused" ? (
        <Play className="h-3.5 w-3.5" />
      ) : (
        <Volume2 className="h-3.5 w-3.5" />
      )}
    </button>
  );
}
