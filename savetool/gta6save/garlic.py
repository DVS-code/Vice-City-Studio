"""GarlicSaves API client (PS5 save container decrypt / encrypt via volunteer workers). Standard library only.

Protocol (read from GarlicTransfer 0.4.14's client source, re-implemented here):
  POST /api/v1/device/code   {"name"}            -> {device_code, user_code, verification_uri, interval, expires_in}
  POST /api/v1/device/token  {"device_code"}     -> 202 {status:"authorization_pending"} | 200 {status:"authorized",
                                                    worker_key, installation_id, username}
  POST /api/v1/jobs  multipart, X-Worker-Key     -> {job_id, job_token}
        decrypt: operation=decrypt, include_sce_sys=true, platform=ps5, files=<sdimg image>
        encrypt: operation=encrypt, account_id=<16 hex, param.sfo order>, platform=ps5, files=workspace.zip
  GET  /api/v1/jobs/<id>          X-Worker-Key, X-Job-Token -> {status: queued|running|done|failed, logs:[{msg}], error}
  GET  /api/v1/jobs/<id>/result   -> decrypt: ZIP of sdimg_<name>/...; encrypt: ZIP with exactly one image file
  429 = rate limited (Retry-After), 401 / JSON 403 = worker key refused.
"""
from __future__ import annotations

import io
import json
import os
import secrets
import struct
import time
import urllib.error
import urllib.request
import zipfile

SERVER = "https://garlicsaves.com"
DEVICE_NAME = "GTA6 Save Tool"
from .paths import CONFIG_DIR
CONFIG = os.path.join(CONFIG_DIR, "garlic.json")
UA = "gta6-save-tool/0.2"
MAX_BODY = 90 * 1024 * 1024


class GarlicError(RuntimeError):
    pass


class NotSignedIn(GarlicError):
    pass


def load_config():
    try:
        with open(CONFIG, encoding="utf-8") as f:
            return json.load(f)
    except (OSError, ValueError):
        return {}


def save_config(cfg):
    os.makedirs(os.path.dirname(CONFIG), exist_ok=True)
    tmp = CONFIG + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(cfg, f, indent=1)
    os.replace(tmp, CONFIG)


def _request(method, url, body=None, headers=None, timeout=120):
    req = urllib.request.Request(url, data=body, method=method, headers={"User-Agent": UA, **(headers or {})})
    try:
        with urllib.request.urlopen(req, timeout=timeout) as r:
            return r.status, dict(r.headers), r.read()
    except urllib.error.HTTPError as e:
        return e.code, dict(e.headers or {}), e.read()
    except (urllib.error.URLError, TimeoutError, OSError) as e:
        raise GarlicError("network: %s" % getattr(e, "reason", e)) from None


def _json(status, headers, body, what):
    try:
        data = json.loads(body or b"{}")
    except ValueError:
        raise GarlicError("%s: unexpected reply (HTTP %d)" % (what, status)) from None
    if status == 429:
        raise GarlicError("%s: rate limited by GarlicSaves, try again in %s s" % (what, headers.get("Retry-After", "a few")))
    if status == 401 or status == 403:
        raise NotSignedIn("%s: GarlicSaves refused the sign-in (HTTP %d) — sign in again" % (what, status))
    if not 200 <= status < 300 and status != 202:
        raise GarlicError("%s: HTTP %d %s" % (what, status, data.get("error", "")))
    return data


def read_account_id(param_sfo: bytes) -> str:
    """ACCOUNT_ID from a PS5 param.sfo, as 16 hex digits in stored byte order (what encrypt expects)."""
    if param_sfo[:4] != b"\0PSF":
        raise GarlicError("not a param.sfo")
    keys, data, count = struct.unpack_from("<III", param_sfo, 8)
    for i in range(count):
        e = 20 + i * 16
        koff, fmt, length, cap, doff = struct.unpack_from("<HHIII", param_sfo, e)
        name = param_sfo[keys + koff:param_sfo.index(b"\0", keys + koff)].decode("latin-1")
        if name == "ACCOUNT_ID":
            if length != 8:
                break
            return param_sfo[data + doff:data + doff + 8].hex()
    raise GarlicError("param.sfo has no ACCOUNT_ID")


class Garlic:
    def __init__(self, server=SERVER):
        self.server = server.rstrip("/")
        self.cfg = load_config()

    # ---------------------------------------------------------------- sign-in
    @property
    def signed_in(self):
        return bool(self.cfg.get("worker_key"))

    @property
    def user(self):
        return self.cfg.get("username", "")

    def start_signin(self):
        st, h, b = _request("POST", self.server + "/api/v1/device/code", json.dumps({"name": DEVICE_NAME}).encode(),
                            {"Content-Type": "application/json", "Accept": "application/json"})
        d = _json(st, h, b, "sign-in")
        if not all(d.get(k) for k in ("device_code", "user_code", "verification_uri")):
            raise GarlicError("sign-in: incomplete reply")
        if not d["verification_uri"].startswith(("https://", "http://")):
            raise GarlicError("sign-in: unsafe verification URL")
        self._pending = {"device_code": d["device_code"], "interval": max(3, int(d.get("interval") or 3)),
                         "expires": time.time() + int(d.get("expires_in") or 600)}
        return {"user_code": d["user_code"], "verification_uri": d["verification_uri"], "expires_in": d.get("expires_in")}

    def poll_signin(self):
        """One check. Returns 'pending' or 'authorized'."""
        p = getattr(self, "_pending", None)
        if not p:
            raise GarlicError("no sign-in in progress")
        if time.time() > p["expires"]:
            self._pending = None
            raise GarlicError("the sign-in code expired, start again")
        st, h, b = _request("POST", self.server + "/api/v1/device/token", json.dumps({"device_code": p["device_code"]}).encode(),
                            {"Content-Type": "application/json", "Accept": "application/json"})
        if st == 429 or (st == 202):
            return "pending"
        d = _json(st, h, b, "sign-in")
        if d.get("status") == "authorization_pending":
            return "pending"
        if d.get("status") != "authorized" or not d.get("worker_key"):
            raise GarlicError("sign-in: %s" % (d.get("error") or "not authorized"))
        self.cfg.update(worker_key=d["worker_key"], installation_id=d.get("installation_id", ""), username=d.get("username", ""))
        save_config(self.cfg)
        self._pending = None
        return "authorized"

    def sign_out(self):
        self.cfg = {}
        save_config(self.cfg)

    # ---------------------------------------------------------------- jobs
    def _key(self):
        k = self.cfg.get("worker_key")
        if not k:
            raise NotSignedIn("not signed in to GarlicSaves")
        return k

    def _submit(self, fields, filename=None, data: bytes = b""):
        if len(data) > MAX_BODY:
            raise GarlicError("file too large for a single upload")
        boundary = "----gta6tool" + secrets.token_hex(16)
        out = io.BytesIO()
        for k, v in fields.items():
            out.write(("--%s\r\nContent-Disposition: form-data; name=\"%s\"\r\n\r\n%s\r\n" % (boundary, k, v)).encode())
        if filename is not None:
            safe = filename.replace('"', "_").replace("\r", "_").replace("\n", "_")
            out.write(("--%s\r\nContent-Disposition: form-data; name=\"files\"; filename=\"%s\"\r\n"
                       "Content-Type: application/octet-stream\r\n\r\n" % (boundary, safe)).encode())
            out.write(data)
            out.write(b"\r\n")
        out.write(("--%s--\r\n" % boundary).encode())
        last = None
        for attempt in range(3):   # Cloudflare 5xx: retry; refusals are not retried
            st, h, b = _request("POST", self.server + "/api/v1/jobs", out.getvalue(),
                                {"Content-Type": "multipart/form-data; boundary=" + boundary, "X-Worker-Key": self._key()},
                                timeout=600)
            if 500 <= st < 600:
                last = GarlicError("GarlicSaves server error (HTTP %d)" % st)
                time.sleep(3 + 3 * attempt)
                continue
            d = _json(st, h, b, "submit")
            if not d.get("job_id"):
                raise GarlicError("submit: no job id (%s)" % d.get("error", ""))
            return d["job_id"], d.get("job_token", "")
        raise last

    def _wait(self, job, token, on_status=None, timeout=3600):
        t0, seen, last = time.time(), 0, None
        hdr = {"X-Worker-Key": self._key(), "X-Job-Token": token}
        while time.time() - t0 < timeout:
            d = _json(*_request("GET", "%s/api/v1/jobs/%s" % (self.server, job), headers=hdr, timeout=60), what="job")
            logs = d.get("logs") or []
            for e in logs[seen:]:
                if on_status and e.get("msg"):
                    on_status("worker: " + e["msg"])
            seen = len(logs)
            if d.get("status") != last and on_status:
                on_status(d.get("status"))
            last = d.get("status")
            if last == "done":
                return
            if last == "failed":
                raise GarlicError(d.get("error") or "the volunteer worker failed")
            if last not in ("queued", "running"):
                raise GarlicError("unexpected job status %r" % last)
            time.sleep(1.5)
        raise GarlicError("job timed out")

    def _result(self, job, token):
        st, h, b = _request("GET", "%s/api/v1/jobs/%s/result" % (self.server, job),
                            headers={"X-Worker-Key": self._key(), "X-Job-Token": token}, timeout=600)
        if not 200 <= st < 300:
            _json(st, h, b, "result")
            raise GarlicError("result: HTTP %d" % st)
        if not b:
            raise GarlicError("empty result")
        return b

    def decrypt(self, image: bytes, filename: str, on_status=None) -> bytes:
        """Encrypted sdimg_* image -> decrypted ZIP bytes (sdimg_<name>/{game file, chives.*, sce_sys/})."""
        job, tok = self._submit({"operation": "decrypt", "include_sce_sys": "true", "platform": "ps5"}, filename, image)
        if on_status:
            on_status("submitted decrypt job")
        self._wait(job, tok, on_status)
        z = self._result(job, tok)
        if z[:2] != b"PK":
            raise GarlicError("decrypt result is not a ZIP")
        with zipfile.ZipFile(io.BytesIO(z)) as zf:
            for n in zf.namelist():
                p = n.replace("\\", "/")
                if p.startswith("/") or ".." in p.split("/") or ":" in p:
                    raise GarlicError("unsafe path in result")
        return z

    def encrypt(self, workspace_zip: bytes, account_id: str, on_status=None):
        """Decrypted workspace ZIP -> (image name, encrypted sdimg_* bytes)."""
        if len(account_id) != 16 or any(c not in "0123456789abcdefABCDEF" for c in account_id):
            raise GarlicError("account id must be 16 hex digits")
        job, tok = self._submit({"operation": "encrypt", "account_id": account_id.lower(), "platform": "ps5"},
                                "workspace.zip", workspace_zip)
        if on_status:
            on_status("submitted encrypt job")
        self._wait(job, tok, on_status)
        z = self._result(job, tok)
        with zipfile.ZipFile(io.BytesIO(z)) as zf:
            files = [i for i in zf.infolist() if not i.is_dir()]
            if len(files) != 1:
                raise GarlicError("unexpected encrypt result (%d files)" % len(files))
            data = zf.read(files[0])
            name = files[0].filename.replace("\\", "/").rsplit("/", 1)[-1]
        if len(data) < 0x1000 or data[:2] == b"PK":
            raise GarlicError("encrypt result is not a save image")
        return name, data

    # ---------------------------------------------------------------- PS5 Data Transfer key derivation
    def ppr_derive(self, client_value: bytes, server_value: bytes, on_status=None) -> bytes:
        """The PS5 Data Transfer channel keys for one handshake (what a jailbroken console computes):
        16+16 random bytes in -> key1(16) key2(16) nonce1(4) nonce2(4) = 40 bytes."""
        job, tok = self._submit({"operation": "ppr_derive", "client_value": client_value.hex(),
                                 "server_value": server_value.hex()})
        self._wait(job, tok, on_status, timeout=120)
        st, h, b = _request("GET", "%s/api/v1/jobs/%s/result" % (self.server, job),
                            headers={"X-Worker-Key": self._key(), "X-Job-Token": tok}, timeout=60)
        d = _json(st, h, b, "key derivation")
        out = b""
        for name, n in (("key1", 16), ("key2", 16), ("nonce1", 4), ("nonce2", 4)):
            v = d.get(name)
            if not isinstance(v, str) or len(v) != n * 2:
                raise GarlicError("worker returned an invalid %s" % name)
            out += bytes.fromhex(v)
        return out
