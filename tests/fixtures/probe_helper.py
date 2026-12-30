#!/usr/bin/env python3
"""A version probe can exit while a helper still owns resources or stdout."""
import pathlib
import socket
import subprocess
import sys
import time

script = pathlib.Path(__file__)
port = script.with_suffix(".port")
if "helper" in sys.argv:
    with socket.socket() as listener:
        listener.bind(("127.0.0.1", 0))
        listener.listen()
        port.write_text(str(listener.getsockname()[1]))
        time.sleep(8)
        script.with_suffix(".timeout").touch()
elif script.stem == "oversized":
    sys.stdout.write("x" * (16 * 1024 * 1024 + 1))
    sys.stdout.flush()
    time.sleep(8)
else:
    output = None if script.stem == "inherit" else subprocess.DEVNULL
    helper = subprocess.Popen(
        [sys.executable, str(script), "helper"],
        stdin=subprocess.DEVNULL, stdout=output, stderr=output,
    )
    for _ in range(500):
        if port.exists() and port.stat().st_size:
            break
        assert helper.poll() is None
        time.sleep(0.01)
    else:
        raise TimeoutError("helper did not bind")
    print("x" * 131072, file=sys.stderr)
    print("1.2.3", flush=True)
