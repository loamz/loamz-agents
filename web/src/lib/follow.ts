/** The conversation is not there, or not this person's: there is nothing to follow. */
export class GoneError extends Error {}

interface FollowOptions {
  signal: AbortSignal;
  /** Reads the conversation and shows it as it stands; gives the number to go on from. */
  read: () => Promise<number>;
  /** Reads the stream from there until it ends, and calls `heard` for everything that comes. */
  live: (after: number, signal: AbortSignal, heard: () => void) => Promise<void>;
  /** Whether an answer is awaited. */
  busy: () => boolean;
  quietMs?: number;
  pauseMs?: number;
}

const MAX_PAUSE_MS = 15_000;

/**
 * Follows a conversation for as long as it is on screen. Streams end: the network breaks, a sign-in runs out, a server restarts. Each time
 * the conversation is read again and the stream opened behind it, so there is one way to begin and to come back.
 */
export async function follow({ signal, read, live, busy, quietMs = 30_000, pauseMs = 500 }: FollowOptions): Promise<void> {
  let failures = 0;
  while (!signal.aborted) {
    const one = new AbortController();
    const cut = () => one.abort();
    signal.addEventListener("abort", cut);
    // An answer that stays quiet for this long may be going on where this stream does not reach: look again.
    const look = () => {
      if (busy()) cut();
      else quiet = setTimeout(look, quietMs);
    };
    let quiet = setTimeout(look, quietMs);
    try {
      const after = await read();
      await live(after, one.signal, () => {
        failures = 0;
        clearTimeout(quiet);
        quiet = setTimeout(look, quietMs);
      });
    } catch (error) {
      if (error instanceof GoneError) throw error;
      if (!one.signal.aborted) failures += 1;
    } finally {
      clearTimeout(quiet);
      signal.removeEventListener("abort", cut);
    }
    if (signal.aborted) return;
    await new Promise((done) => setTimeout(done, Math.min(pauseMs * 2 ** failures, MAX_PAUSE_MS)));
  }
}
