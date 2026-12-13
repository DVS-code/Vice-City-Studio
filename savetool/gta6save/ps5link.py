"""PS5 Data Transfer orchestration: discover, pair, download and upload saves over the home network.

The transfer protocol itself is GarlicTransfer's GPL-3.0 implementation (vendored in gta6save/vendor/poc). This module
replaces GarlicTransfer's Electron main process: it runs those modules as worker processes (the same exe, hidden
`worker` command), relays their key-derivation requests to the GarlicSaves API (ppr_derive jobs), and turns their
JSON-line output into events the UI polls.
"""
from __future__ import annotations

import json
import os
import queue
import re
import shutil
import socket
import socketserver
import subprocess
import sys
import threading
import time

from . import paths
from .garlic import Garlic, GarlicError

NOWIN = 0x08000000 if os.name == "nt" else 0        # CREATE_NO_WINDOW
GTA6_TITLES = ("PPSA01547", "PPSA38500", "PPSA29660")


def worker_cmd(module, *args):
    if paths.FROZEN:
        return [sys.executable, "worker", module, *args]
    return [sys.executable, "-u", "-m", "gta6save", "worker", module, *args]


def worker_cwd():
    return paths.DATA


# ------------------------------------------------------------------ key-derivation relay
class Oracle:
    """127.0.0.1 TCP relay: each connection sends 32 bytes (client+server value) and gets 40 bytes of keys back."""

    def __init__(self, garlic: Garlic, log):
        self.garlic, self.log = garlic, log
        outer = self

        class Handler(socketserver.BaseRequestHandler):
            def handle(self):
                data = b""
                self.request.settimeout(30)
                try:
                    while len(data) < 32:
                        chunk = self.request.recv(32 - len(data))
                        if not chunk:
                            return
                        data += chunk
                    outer.log("Asking GarlicSaves for the transfer keys…")
                    keys = outer.garlic.ppr_derive(data[:16], data[16:32])
                    self.request.sendall(keys)
                except Exception as e:  # noqa: BLE001
                    outer.log("Key request failed: %s" % e)

        class Server(socketserver.ThreadingTCPServer):
            daemon_threads = True
            allow_reuse_address = True

        self.server = Server(("127.0.0.1", 0), Handler)
        self.port = self.server.server_address[1]
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    def close(self):
        self.server.shutdown()
        self.server.server_close()


# ------------------------------------------------------------------ what the PS5 is doing during an upload
class UploadWatch:
    """Follows dt_source's log. A normal upload on a retail PS5 goes:
         0x91 hello, speed test, 0xb0 (the PS5 drops the connection to restart it), 0x93 (it is back), the files, 0xb3 (all
         received), 0x94 (goodbye).
    Only 0xb3 + 0x94 with every file sent is success. 0xb0/0x93 come before any save data."""

    def __init__(self, expected):
        self.expected = expected
        self.reset()
        self.waiting_since = None       # 0xb0 answered, the PS5 not back yet
        self.problem = None
        self.ok = False

    def reset(self):
        self.files, self.sent, self.closed = 0, False, False

    def feed(self, msg):
        """-> status text to show, or None. Sets ok / problem at the end."""
        low = msg.lower()
        if "[cmd] 0x91 " in low:
            self.reset()
            self.waiting_since = None
            return "The PS5 is connecting…"
        if "response complete cmd=0xb0" in low:
            self.waiting_since = time.time()
            return ("The PS5 is restarting the connection. Nothing has been sent yet. Wait for it to come back; this can take a "
                    "few minutes.")
        if "[cmd] 0x93 " in low:
            self.waiting_since = None
            return "The PS5 is back. Sending the saves…"
        if "gfp5 file complete" in low:
            self.files += 1
            return "Sent %d of %d files…" % (self.files, self.expected)
        if "response complete cmd=0xb3" in low:
            self.sent = True
            return "Save data sent. Waiting for the PS5 to finish…"
        if "response complete cmd=0x94" in low:
            self.closed = True
            if self.sent and self.files >= self.expected:
                self.ok = True
            else:
                self.problem = ("The PS5 ended the transfer after %d of %d files. Don't play yet: send again."
                                % (self.files, self.expected))
        elif "[cmd] session ended:" in low and not self.sent:
            return ("The connection dropped (%d of %d files sent). Choose “GTA6 Save Tool” on the PS5 again."
                    % (self.files, self.expected))
        return None


def busy_ports(ports):
    """Ports another program holds. The transfer code binds with SO_REUSEADDR, which on Windows also succeeds on a port in
    use, and the PS5 then talks to the other program."""
    bad = []
    for port, kind in ports:
        s = socket.socket(socket.AF_INET, kind)
        try:
            if hasattr(socket, "SO_EXCLUSIVEADDRUSE"):
                s.setsockopt(socket.SOL_SOCKET, socket.SO_EXCLUSIVEADDRUSE, 1)
            s.bind(("0.0.0.0", port))
        except OSError:
            bad.append(port)
        finally:
            s.close()
    return bad


UPLOAD_PORTS = ((1004, socket.SOCK_STREAM), (1005, socket.SOCK_STREAM), (1006, socket.SOCK_DGRAM))
RECONNECT_HINT = 300                    # seconds after 0xb0 before saying what to do


# ------------------------------------------------------------------ worker job with an event stream
class Job:
    def __init__(self, kind):
        self.kind = kind
        self.events = []
        self.lock = threading.Lock()
        self.proc = None
        self.done = False
        self.error = None
        self.result = None
        self.cancelled = False

    def emit(self, type_, **kw):
        with self.lock:
            self.events.append({"seq": len(self.events), "type": type_, **kw})

    def since(self, n):
        with self.lock:
            return self.events[n:]

    def run_worker(self, module, args=(), stdin_line=None, env=None, on_line=None, keep_stdin=False):
        e = dict(os.environ)
        e.update(env or {})
        e["PYTHONUNBUFFERED"] = "1"
        self.proc = subprocess.Popen(worker_cmd(module, *args), cwd=worker_cwd(), env=e, stdin=subprocess.PIPE,
                                     stdout=subprocess.PIPE, stderr=subprocess.STDOUT, creationflags=NOWIN,
                                     text=True, encoding="utf-8", errors="replace", bufsize=1)
        if stdin_line is not None:
            self.proc.stdin.write(stdin_line + "\n")
            self.proc.stdin.flush()
            if not keep_stdin:
                self.proc.stdin.close()
        for line in self.proc.stdout:
            line = line.rstrip("\n")
            if not line:
                continue
            try:
                ev = json.loads(line)
                if not isinstance(ev, dict) or "type" not in ev:
                    raise ValueError
            except ValueError:
                ev = {"type": "log", "message": line}
            if on_line:
                on_line(ev)
            else:
                self.emit(ev.pop("type"), **ev)
        return self.proc.wait()

    def send(self, obj):
        if self.proc and self.proc.stdin and not self.proc.stdin.closed:
            self.proc.stdin.write(json.dumps(obj) + "\n")
            self.proc.stdin.flush()

    def stop(self):
        if self.proc and self.proc.poll() is None:
            try:
                if self.proc.stdin and not self.proc.stdin.closed:
                    self.proc.stdin.close()
            except OSError:
                pass
            # The packaged exe is two processes (unpacker + program). Ending only the first leaves the second holding the ports.
            try:
                import psutil
                p = psutil.Process(self.proc.pid)
                for c in p.children(recursive=True):
                    c.kill()
            except Exception:  # noqa: BLE001
                pass
            self.proc.terminate()


# ------------------------------------------------------------------ discovery
def local_routes():
    routes = []
    try:
        import psutil
        for addrs in psutil.net_if_addrs().values():
            for a in addrs:
                if a.family == socket.AF_INET and a.address and not a.address.startswith(("127.", "169.254.")):
                    ip = a.address
                    bcast = a.broadcast
                    if not bcast and a.netmask:
                        ipn = int.from_bytes(socket.inet_aton(ip), "big")
                        m = int.from_bytes(socket.inet_aton(a.netmask), "big")
                        bcast = socket.inet_ntoa(((ipn & m) | (~m & 0xFFFFFFFF)).to_bytes(4, "big"))
                    if bcast and bcast != ip:
                        routes.append((ip, bcast))
                    routes.append((ip, "255.255.255.255"))
    except Exception:  # noqa: BLE001
        pass
    return routes or [("", "255.255.255.255")]


def discover(target_ip=None, timeout=2.5):
    sys.path.insert(0, paths.VENDOR) if paths.VENDOR not in sys.path else None
    from poc.dt_discovery import discover_routes
    routes = [("", target_ip)] if target_ip else local_routes()
    found = discover_routes(routes, timeout)
    out = []
    for c in found:
        if str(c.get("type", "")).upper().startswith("PS5"):
            fw = str(c.get("firmware", ""))
            pretty = "%d.%02d" % (int(fw[:2]), int(fw[2:4])) if len(fw) >= 4 and fw[:4].isdigit() else fw
            out.append({**c, "firmwarePretty": pretty})
    return out


# ------------------------------------------------------------------ main object
class PS5Link:
    def __init__(self, garlic: Garlic):
        self.garlic = garlic
        self.job = None
        self.oracle = None
        self.console = None
        paths.ensure()
        self.import_pairings()

    # -- pairing storage
    @staticmethod
    def pairing_path(console):
        return os.path.join(paths.PAIRINGS, "%s-%s" % (console["hostId"].upper(), str(console["firmware"]).upper()),
                            "pairing-prefix.bin")

    def is_paired(self, console):
        p = self.pairing_path(console)
        return os.path.isfile(p) and os.path.getsize(p) == 32

    @staticmethod
    def import_pairings():
        """Reuse pairings made earlier with GarlicTransfer (same file format)."""
        src = os.path.join(os.environ.get("APPDATA", ""), "garlic-transfer", "pairings")
        if not os.path.isdir(src):
            return
        for name in os.listdir(src):
            f = os.path.join(src, name, "pairing-prefix.bin")
            d = os.path.join(paths.PAIRINGS, name, "pairing-prefix.bin")
            if os.path.isfile(f) and os.path.getsize(f) == 32 and not os.path.exists(d):
                os.makedirs(os.path.dirname(d), exist_ok=True)
                shutil.copyfile(f, d)

    def library(self, console):
        return os.path.join(paths.LIBRARY, console["hostId"].upper())

    # -- helpers
    def _busy(self):
        if self.job and not self.job.done:
            raise RuntimeError("Another PS5 task is still running. Wait for it or cancel it first.")

    def _ensure_oracle(self, job):
        if not self.garlic.signed_in:
            raise GarlicError("Sign in to GarlicSaves first (step 1).")
        if self.oracle is None:
            self.oracle = Oracle(self.garlic, lambda m: job.emit("log", message=m))
        else:
            self.oracle.log = lambda m: job.emit("log", message=m)
        return self.oracle.port

    def _thread(self, job, fn):
        def run():
            try:
                fn()
            except Exception as e:  # noqa: BLE001
                job.error = str(e)
                job.emit("error", message=str(e))
            finally:
                job.done = True
                job.emit("finished", ok=job.error is None)
        threading.Thread(target=run, daemon=True).start()
        return job

    def cancel(self):
        if self.job and not self.job.done:
            self.job.cancelled = True
            self.job.emit("status", message="Cancelling…")
            self.job.stop()

    # -- pair
    def pair(self, console):
        self._busy()
        job = self.job = Job("pair")
        prefix = self.pairing_path(console)
        os.makedirs(os.path.dirname(prefix), exist_ok=True)

        def go():
            port = self._ensure_oracle(job)
            job.emit("status", message="Waiting for your PS5. Open Settings › System › System Software › Data Transfer "
                                       "› Continue, then pick “GarlicTransfer Pairing”.")
            opts = {"ps5Ip": console["host"], "hostId": console["hostId"], "systemVersion": console["firmware"],
                    "oracleHost": "127.0.0.1", "oraclePort": port, "prefixPath": prefix, "duration": 300}
            code = job.run_worker("poc.dt_pair", ["-"], stdin_line=json.dumps(opts))
            if code != 0 or not self.is_paired(console):
                raise RuntimeError(job.error or "Pairing did not finish. Try again.")
            job.result = {"paired": True}
            job.emit("status", message="Paired. The PS5 may sit on “Preparing to transfer” — back out with Circle.")
        return self._thread(job, go)

    # -- download
    def browse(self, console):
        """Open a Data Transfer session and list the console's saves. Then call download(ids) / finish()."""
        self._busy()
        if not self.is_paired(console):
            raise RuntimeError("Pair this PS5 first.")
        job = self.job = Job("download")
        out = self.library(console)
        os.makedirs(out, exist_ok=True)

        def on(ev):
            t = ev.pop("type")
            if t == "entries":
                ev["entries"] = [x for x in ev.get("entries", []) if x.get("kind") == "save"]
                for x in ev["entries"]:
                    x["gta6"] = x.get("title") in GTA6_TITLES
            job.emit(t, **ev)

        def go():
            port = self._ensure_oracle(job)
            opts = {"clientHost": console["host"], "hostId": console["hostId"], "systemVersion": console["firmware"],
                    "oracleHost": "127.0.0.1", "oraclePort": port, "output": out, "interface": "",
                    "approvalPrefixPath": self.pairing_path(console), "accountId": "", "waitForSelection": True,
                    "preferIpv6": True, "hardware": 0}
            code = job.run_worker("poc.dt_backend", ["download", "-"], stdin_line=json.dumps(opts), on_line=on,
                                  keep_stdin=True)
            if code != 0 and not any(e["type"] == "done" for e in job.since(0)):
                raise RuntimeError("The PS5 closed the transfer (exit %s)." % code)
        return self._thread(job, go)

    def download(self, entry_ids):
        if not self.job or self.job.kind != "download" or self.job.done:
            raise RuntimeError("Browse the PS5 first.")
        self.job.send({"entryIds": [int(x) for x in entry_ids]})

    def finish(self):
        if self.job and self.job.kind == "download" and not self.job.done:
            self.job.send({"action": "finish"})

    # -- upload
    @staticmethod
    def _file_count(manifest, entry_id):
        with open(manifest, encoding="utf-8") as f:
            m = json.load(f)
        n = len((m.get(str(entry_id)) or {}).get("files") or [])
        if not n:
            raise RuntimeError("There are no save files to send for this entry. Download from the PS5 again.")
        return n

    def upload(self, console, entry_id, user_id, user_name="user"):
        """Send a library entry (with its replaced, encrypted save files) back to the PS5."""
        self._busy()
        if not self.is_paired(console):
            raise RuntimeError("Pair this PS5 first.")
        bad = busy_ports(UPLOAD_PORTS)
        if bad:
            raise RuntimeError("Another program is using the PS5 transfer ports (%s). Close GarlicTransfer, Save Garage and any other "
                               "copy of this app, or restart the PC, then try again." % ", ".join(map(str, bad)))
        job = self.job = Job("upload")
        root = self.library(console)
        meta_dir = os.path.join(root, "Transfer-Metadata")
        src_meta = os.path.join(meta_dir, "metadata.db")
        if not os.path.isfile(src_meta):
            raise RuntimeError("Download from this PS5 first so its transfer metadata is known.")
        gen_meta = os.path.join(meta_dir, "generated-metadata.db")
        gen_man = os.path.join(meta_dir, "generated-upload-manifest.json")

        def on(ev):
            msg = str(ev.get("message", ""))
            job.emit("log", message=msg)
            w = job.watch
            text = w.feed(msg)
            if text:
                job.emit("status", message=text)
            if w.ok and not job.result:
                job.result = {"uploaded": True}
                job.emit("done", message="Upload complete: all %d files. The PS5 may restart to finish." % w.files)
            if w.ok or w.problem:
                job.stop()

        def hint():
            while not job.done:
                time.sleep(5)
                t = job.watch.waiting_since
                if t and time.time() - t > RECONNECT_HINT:
                    job.watch.waiting_since = None
                    job.emit("status", message="The PS5 hasn't come back. If it shows an error, press Cancel here, restart the PS5 "
                                               "and send again. Nothing was sent.")

        def go():
            job.emit("status", message="Preparing the transfer…")
            code = job.run_worker("poc.dt_metadata", [
                "--output", gen_meta, "--user-id", user_id, "--assets", root, "--user-name", user_name,
                "--manifest-output", gen_man, "--source", src_meta, "--entry-id", str(entry_id)])
            if code != 0:
                raise RuntimeError("Could not prepare the transfer metadata.")
            job.watch = UploadWatch(self._file_count(gen_man, entry_id))
            threading.Thread(target=hint, daemon=True).start()
            log = os.path.join(meta_dir, "dt-source-%s.log" % time.strftime("%Y%m%d-%H%M%S"))
            for old in sorted(f for f in os.listdir(meta_dir) if re.fullmatch(r"dt-source-\d{8}-\d{6}\.log", f))[:-9]:
                os.remove(os.path.join(meta_dir, old))
            port = self._ensure_oracle(job)
            env = {"DT_METADATA": gen_meta, "DT_ASSETS": root, "DT_MANIFEST": gen_man, "DT_UPLOAD_KIND": "save",
                   "DT_LOG": log, "DT_PAIRING_PREFIX": self.pairing_path(console),
                   "DT_EXPECTED_HOST_ID": console["hostId"], "DT_EXIT_ON_EOF": "1", "DT_AUTO_POWER": "1",
                   "DT_PORT": "1004", "DT_DATA_PORT": "1005", "DT_DISCOVERY_PORT": "1006",
                   "DT_HOST_NAME": "GTA6 Save Tool", "DT_ORACLE_HOST": "127.0.0.1", "DT_ORACLE_PORT": str(port),
                   "DT_SYSTEM_VERSION": console["firmware"]}
            job.emit("status", message="Ready. On the PS5 open Settings › System › System Software › Data Transfer "
                                       "› Continue and choose “GTA6 Save Tool”.")
            job.run_worker("poc.dt_source", [], env=env, on_line=on)
            if not job.result:
                raise RuntimeError("Cancelled." if job.cancelled else job.watch.problem or
                                   "The transfer stopped before the save was sent. Try Data Transfer again.")
        return self._thread(job, go)
