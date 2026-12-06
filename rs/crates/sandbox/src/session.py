"""The only program run by gVisor. It speaks newline-delimited JSON over its original pipes."""

import json
import os
import sys
import threading
import traceback

LIMIT = int(sys.argv[1])
requests = os.fdopen(os.dup(0), "rb")
replies = os.fdopen(os.dup(1), "wb")
with open(os.devnull, "rb") as empty:
    os.dup2(empty.fileno(), 0)

# A notebook namespace belongs to this process and this session alone.
variables = {"__name__": "__main__"}


class Capture:
    def __init__(self, destination, budget):
        self.destination = destination
        self.original = os.dup(destination)
        self.reader, writer = os.pipe()
        os.dup2(writer, destination)
        os.close(writer)
        self.budget = budget
        self.output = bytearray()
        self.truncated = False
        self.thread = threading.Thread(target=self.drain, daemon=True)
        self.thread.start()

    def drain(self):
        with os.fdopen(self.reader, "rb", buffering=0) as pipe:
            while chunk := pipe.read(8192):
                keep = self.budget - len(self.output)
                self.output.extend(chunk[:keep])
                self.truncated |= len(chunk) > keep

    def restore(self):
        os.dup2(self.original, self.destination)
        os.close(self.original)

    def result(self):
        # A child that holds the write end open keeps the call active and is
        # subject to the host deadline, just like a Python loop.
        self.thread.join()
        return self.output.decode("utf-8", errors="replace")


def reply(message):
    replies.write(json.dumps(message, ensure_ascii=True).encode("ascii") + b"\n")
    replies.flush()


reply({"ready": True})
for raw in requests:
    code = json.loads(raw)["code"]
    stdout = Capture(1, LIMIT // 2)
    stderr = Capture(2, LIMIT // 2)
    ok = True
    try:
        exec(compile(code, "<session>", "exec"), variables)
    except BaseException:  # sys.exit() ends the call, not the interpreter
        ok = False
        traceback.print_exc(file=sys.__stderr__)
    finally:
        sys.__stdout__.flush()
        sys.__stderr__.flush()
        stdout.restore()
        stderr.restore()
    out = stdout.result()
    err = stderr.result()
    reply(
        {"ok": ok, "stdout": out, "stderr": err, "truncated": stdout.truncated or stderr.truncated}
    )
