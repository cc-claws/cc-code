"""CI smoke test: keep ACP stdin open while initialize/session/new complete.

Uses an already-built binary and dummy credentials; no model request is sent.
"""

import json
import os
from pathlib import Path
import queue
import subprocess
import sys
import tempfile
import threading
import time


def main():
    binary = Path(sys.argv[1]).resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="cc-acp-startup-") as directory:
        env = os.environ.copy()
        env.update(
            HOME=directory,
            USERPROFILE=directory,
            MODEL_PROVIDER="openai",
            OPENAI_API_KEY="ci-startup-test-only",
            OPENAI_API_BASE="http://127.0.0.1:9/v1",
            OPENAI_MODEL="startup-test",
            RUST_LOG="debug",
            RUST_LOG_FILE=str(Path(directory) / "cc-acp.log"),
        )
        with tempfile.TemporaryFile() as stderr:
            process = subprocess.Popen(
                [str(binary), "acp"],
                cwd=directory,
                env=env,
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=stderr,
                text=True,
                encoding="utf-8",
            )
            messages = queue.Queue()

            def read_output():
                for line in process.stdout:
                    messages.put(line)
                messages.put(None)

            reader = threading.Thread(target=read_output, daemon=True)
            reader.start()

            def request(request_id, method, params):
                started = time.monotonic()
                process.stdin.write(json.dumps({
                    "jsonrpc": "2.0", "id": request_id,
                    "method": method, "params": params,
                }) + "\n")
                process.stdin.flush()
                deadline = started + 15
                while True:
                    remaining = deadline - time.monotonic()
                    if remaining <= 0:
                        raise TimeoutError(f"{method} timed out")
                    line = messages.get(timeout=remaining)
                    if line is None:
                        raise RuntimeError(f"Agent closed stdout during {method}")
                    message = json.loads(line)
                    if message.get("id") != request_id:
                        continue
                    if "error" in message:
                        raise RuntimeError(f"{method}: {message['error']}")
                    print(f"{method}: OK ({time.monotonic() - started:.2f}s)")
                    return message["result"]

            try:
                request(1, "initialize", {
                    "protocolVersion": 1, "clientCapabilities": {},
                })
                result = request(2, "session/new", {
                    "cwd": directory, "mcpServers": [],
                })
                assert result.get("sessionId"), "Missing sessionId"
                assert not process.stdin.closed, "ACP stdin must stay open"
            except Exception:
                stderr.seek(0)
                print(stderr.read().decode("utf-8", errors="replace"), file=sys.stderr)
                raise
            finally:
                process.kill()
                process.wait(timeout=5)
                process.stdin.close()
                reader.join(timeout=5)
                process.stdout.close()
                log_path = Path(directory) / "cc-acp.log"
                if log_path.exists():
                    print("--- cc-acp debug log ---", file=sys.stderr)
                    print(
                        log_path.read_text(encoding="utf-8", errors="replace"),
                        file=sys.stderr,
                    )


if __name__ == "__main__":
    main()
