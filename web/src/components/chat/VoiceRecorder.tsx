"use client";

import { useCallback, useEffect, useRef, useState } from "react";
import { Loader2, Mic, MicOff } from "lucide-react";
import { cn, toast } from "@/src/design";
import { AGENTS_API_BASE, formatProblem, type Transcript } from "@/src/lib/api";
import { useAuth } from "@/src/lib/auth";

interface VoiceRecorderProps {
  /** Called with the final transcript text. */
  onTranscript: (text: string) => void;
  /** Disable the button while the chat is sending a message. */
  disabled?: boolean;
  /** Optional class name to override styling. */
  className?: string;
}

type RecordingState = "idle" | "recording" | "transcribing";

// Maximum recording duration (ms) — auto-stops to prevent forgotten sessions.
const MAX_RECORD_MS = 60_000;
// Maximum audio payload size accepted by the transcription endpoint (25 MiB).
const MAX_AUDIO_BYTES = 25 * 1024 * 1024;

function filenameForMimeType(mimeType: string): string {
  if (mimeType.includes("mp4")) return "recording.mp4";
  if (mimeType.includes("ogg")) return "recording.ogg";
  return "recording.webm";
}

export function VoiceRecorder({ onTranscript, disabled, className }: VoiceRecorderProps) {
  const { token, workspace } = useAuth();
  const [state, setState] = useState<RecordingState>("idle");
  const [error, setError] = useState<string | null>(null);

  const mediaRecorderRef = useRef<MediaRecorder | null>(null);
  const chunksRef = useRef<Blob[]>([]);
  const autoStopTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const streamRef = useRef<MediaStream | null>(null);

  const stopRecording = useCallback(() => {
    if (autoStopTimerRef.current) {
      clearTimeout(autoStopTimerRef.current);
      autoStopTimerRef.current = null;
    }
    if (mediaRecorderRef.current && mediaRecorderRef.current.state !== "inactive") {
      mediaRecorderRef.current.stop();
    }
    streamRef.current?.getTracks().forEach((t) => t.stop());
    streamRef.current = null;
  }, []);

  // Clean up on unmount.
  useEffect(() => {
    return () => {
      stopRecording();
    };
  }, [stopRecording]);

  const startRecording = useCallback(async () => {
    if (!token) return;
    setError(null);
    chunksRef.current = [];

    if (typeof MediaRecorder === "undefined" || !navigator.mediaDevices?.getUserMedia) {
      const msg = "Voice recording is not supported in this browser";
      setError(msg);
      toast.error(msg);
      return;
    }

    let stream: MediaStream;
    try {
      stream = await navigator.mediaDevices.getUserMedia({ audio: true });
    } catch {
      const msg = "Microphone access denied";
      setError(msg);
      toast.error(msg);
      return;
    }
    streamRef.current = stream;

    const mimeType =
      ["audio/webm;codecs=opus", "audio/webm", "audio/ogg;codecs=opus", "audio/mp4"].find((m) =>
        MediaRecorder.isTypeSupported(m),
      ) ?? "";

    const recorder = new MediaRecorder(stream, mimeType ? { mimeType } : undefined);
    mediaRecorderRef.current = recorder;

    recorder.ondataavailable = (e) => {
      if (e.data.size > 0) chunksRef.current.push(e.data);
    };

    recorder.onstop = async () => {
      streamRef.current?.getTracks().forEach((t) => t.stop());
      streamRef.current = null;

      if (chunksRef.current.length === 0) {
        setState("idle");
        return;
      }

      const contentType = mimeType || "audio/webm";
      const blob = new Blob(chunksRef.current, { type: contentType });
      chunksRef.current = [];

      if (blob.size > MAX_AUDIO_BYTES) {
        const msg = "Recording exceeds the 25 MiB limit";
        setError(msg);
        toast.error(msg);
        setState("idle");
        return;
      }

      setState("transcribing");
      try {
        const filename = filenameForMimeType(contentType);
        const res = await fetch(
          `${AGENTS_API_BASE}/api/v1/workspaces/${encodeURIComponent(workspace)}/audio/transcriptions?filename=${encodeURIComponent(filename)}`,
          {
            method: "POST",
            headers: {
              Authorization: `Bearer ${token}`,
              "Content-Type": contentType,
            },
            body: blob,
          },
        );
        if (!res.ok) {
          const problem = await res.json().catch(() => null);
          throw new Error(formatProblem(problem, `Transcription failed (${res.status})`));
        }
        const result = (await res.json()) as Transcript;
        if (result.text) {
          onTranscript(result.text);
        }
      } catch (err) {
        const msg = formatProblem(err, "Transcription failed. Please try again.");
        setError(msg);
        toast.error(msg);
      } finally {
        setState("idle");
      }
    };

    recorder.start(250);
    setState("recording");

    autoStopTimerRef.current = setTimeout(() => {
      if (mediaRecorderRef.current?.state === "recording") {
        stopRecording();
      }
    }, MAX_RECORD_MS);
  }, [onTranscript, stopRecording, token, workspace]);

  const handleClick = useCallback(() => {
    if (state === "idle") {
      void startRecording();
    } else if (state === "recording") {
      stopRecording();
    }
  }, [state, startRecording, stopRecording]);

  const isDisabled = disabled || !token || state === "transcribing";
  const label =
    state === "idle"
      ? "Start voice recording"
      : state === "recording"
        ? "Stop recording"
        : "Transcribing…";

  return (
    <div className="relative inline-flex items-center">
      <button
        type="button"
        onClick={handleClick}
        disabled={isDisabled}
        aria-label={label}
        title={error ?? label}
        className={cn(
          "relative flex size-9 shrink-0 cursor-pointer items-center justify-center rounded-full transition-colors hover:bg-card-hover disabled:cursor-not-allowed disabled:opacity-40",
          className,
        )}
        style={{
          color:
            state === "recording"
              ? "var(--accent)"
              : error
                ? "var(--danger)"
                : "var(--muted)",
          background:
            state === "recording"
              ? "color-mix(in srgb, var(--accent) 15%, transparent)"
              : "transparent",
        }}
      >
        {state === "transcribing" ? (
          <Loader2 className="size-4 animate-spin" />
        ) : state === "recording" ? (
          <MicOff className="size-4" />
        ) : (
          <Mic className="size-4" />
        )}

        {state === "recording" && (
          <span
            className="pointer-events-none absolute inset-0 animate-ping rounded-full opacity-30"
            style={{ background: "var(--accent)" }}
          />
        )}
      </button>
    </div>
  );
}
