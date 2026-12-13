"""macOS: python3 scripts/measure-cpu.py target/release/docker-stack 5000 4 4

Arguments: binary, total containers, running containers, measured polls.
Output: binary, total, running, elapsed seconds, warmup CPU seconds,
CPU percent (one core = 100), final RSS KiB, requests before/during,
then seconds from baseline to the last request of each measured poll.
"""

import hashlib
import json
import os
import re
import socketserver
import subprocess
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler

binary, size, running, polls = sys.argv[1:]
size, running, polls = int(size), int(running), int(polls)
if not 0 < running <= size or polls < 1:
    sys.exit("Expected 0 < running <= total and polls >= 1")
rows = [
    dict(
        Id=hashlib.sha256(str(i).encode()).hexdigest(),
        Names=[f"/service-{i}"],
        Image="alpine:3.20",
        State="running" if i < running else "exited",
        Status="Up" if i < running else "Exited (0)",
    )
    for i in range(size)
]
responses = {
    "/containers/json": rows,
    "/version": dict(ApiVersion="1.47", Version="27.0"),
    "/info": dict(NCPU=8, MemTotal=8 << 30),
    "/volumes": dict(Volumes=[]),
    "/system/df": {},
    "/images/json": [],
    "/networks": [],
}
samples = []
stop = threading.Event()


class Server(socketserver.ThreadingMixIn, socketserver.UnixStreamServer):
    daemon_threads = True
    request_queue_size = 64


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *args):
        pass

    def do_GET(self):
        path = re.sub(r"^/v[0-9.]+/", "/", self.path.split("?")[0])
        data = responses.get(path)
        if path.endswith("/stats"):
            samples.append(time.monotonic())
            n = len(samples)
            data = dict(
                cpu_stats=dict(
                    cpu_usage=dict(total_usage=n * 1000), system_cpu_usage=n * 100000
                ),
                memory_stats=dict(usage=(32 + n % 7) << 20),
            )
        if path == "/events":
            self.send_response(200)
            self.send_header("Transfer-Encoding", "chunked")
            self.end_headers()
            stop.wait()
            self.close_connection = True
            return
        if data is None:
            raise ValueError(path)
        body = json.dumps(data).encode() + b"\n"
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


with tempfile.TemporaryDirectory(dir="/tmp") as home:
    path = home + "/engine.sock"
    server = Server(path, Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    env = dict(
        os.environ,
        HOME=home,
        XDG_CONFIG_HOME=home,
        DOCKER_CONFIG=home,
        DOCKER_HOST="unix://" + path,
    )
    env.pop("DOCKER_CONTEXT", None)
    with subprocess.Popen([binary], env=env) as p:
        try:

            def read():
                cpu, rss = subprocess.check_output(
                    ["ps", "-p", str(p.pid), "-o", "time=,rss="]
                ).split()
                m, s = cpu.split(b":")
                return int(m) * 60 + float(s), int(rss)

            def wait_for(count):
                deadline = time.monotonic() + 15
                while len(samples) < count:
                    if p.poll() is not None or time.monotonic() > deadline:
                        raise RuntimeError("Incomplete stats poll")
                    time.sleep(0.01)
                time.sleep(0.8)  # Include patch dispatch and redraw on both boundaries.
                if len(samples) != count:
                    raise RuntimeError("Overlapping polls")

            wait_for(3 * running)
            start, _ = read()
            t = time.monotonic()
            count = len(samples)
            for i in range(1, polls + 1):
                wait_for(count + i * running)
            end, rss = read()
            elapsed = time.monotonic() - t
            print(
                binary,
                size,
                running,
                round(elapsed, 3),
                round(start, 2),
                round(100 * (end - start) / elapsed, 3),
                rss,
                count,
                len(samples) - count,
                [round(x - t, 3) for x in samples[count + running - 1 :: running]],
                flush=True,
            )
        finally:
            p.terminate()
            stop.set()
