"""Xbox Live cloud saves (connected storage) for GTA VI: sign-in, download and a guarded upload.

Protocol as used by XBsync (D3FEKT, GPL-3.0; https://github.com/D3FEKT/XBsync), re-implemented in Python:
  Microsoft OAuth device code (consumers tenant)  ->  user.auth.xboxlive.com (RPS "d=<token>")
  -> xsts.auth.xboxlive.com (RP http://xboxlive.com)  ->  Authorization: XBL3.0 x=<uhs>;<xsts>
  titlehub   GET users/xuid(X)/titles/titlehistory/decoration/scid          contract 2   -> serviceConfigId, pfn
  storage    https://titlestorage.xboxlive.com/connectedstorage/users/xuid(X)/scids/<scid>   contract 107, x-xbl-pfn
     GET  ""                    -> {blobs:[{fileName, displayName, eTag, clientFileTime}], pagingInfo}
     GET  <container>           -> {atoms:{"Save Game Data":"<guid>,<type>", ...}}
     HEAD/GET <atom ref>        -> bytes (ETag)
     upload (XBsync left this disabled as unverified; this is a careful re-implementation):
     POST atoms/<guid>  {"size":n}  If-Match + Signature      -> {blobUri}  (Azure block blob, SAS)
     PUT  <blobUri>&comp=block&blockId=..  (4 MiB blocks)
     POST atoms/<guid>?commit=true {"BlockIds":[..],"Size":n}  If-Match + Signature
  Signature: base64( be32 1 | be64 filetime | ECDSA-P256-SHA256 over
             be32 1 |0| be64 filetime |0| METHOD |0| path+query |0| Authorization value |0| body[:8192] |0 )
Sign-in is done in two parts. Reading uses the plain user token above. Writing uses a token bound to our own key:
  device.auth.xboxlive.com (ProofOfPossession, our public key) -> user.auth with ProofKey -> XSTS with DeviceToken + ProofKey,
  every request signed. The server checks the signature against the key inside the token. The service's published
  signing policy for *.xboxlive.com is ES256 over at most 8192 body bytes.
  Whether a write is then allowed for a third-party app is Xbox's decision; a refusal never changes the cloud save.
"""
from __future__ import annotations

import base64
import gzip
import hashlib
import json
import os
import platform
import re
import struct
import time
import urllib.error
import urllib.parse
import urllib.request
import uuid

from .paths import CONFIG_DIR, DATA

CLIENT_ID = "c36a9fb6-4f2a-41ff-90bd-ae7cc92031eb"      # XBsync's public Microsoft app registration (configurable)
SCOPE = "Xboxlive.signin Xboxlive.offline_access"
LOGIN = "https://login.microsoftonline.com/consumers/oauth2/v2.0"
STORE = os.path.join(CONFIG_DIR, "xbox.json")
LOG = os.path.join(DATA, "Logs", "xbox.log")
BLOCK = 4 * 1024 * 1024
SIGNED_BODY = 8192
GTA6_TITLE_ID = "2035456122"
UA = "gta6-save-tool/0.4"
XERR = {2148916227: "this account is banned from Xbox", 2148916229: "a parent must allow this account to use Xbox services",
        2148916233: "this Microsoft account has no Xbox profile. Create one at xbox.com first",
        2148916235: "Xbox isn't available in this account's country",
        2148916236: "this account must confirm its age", 2148916237: "this account must confirm its age",
        2148916238: "this is a child account that isn't in a family group"}


class XboxError(RuntimeError):
    def __init__(self, msg, status=None):
        super().__init__(msg)
        self.status = status


def _req(method, url, body=None, headers=None, timeout=60):
    data = body if isinstance(body, (bytes, type(None))) else body.encode("utf-8")
    r = urllib.request.Request(url, data=data, method=method, headers={"User-Agent": UA, **(headers or {})})
    try:
        with urllib.request.urlopen(r, timeout=timeout) as resp:
            return resp.status, {k.lower(): v for k, v in resp.headers.items()}, resp.read()
    except urllib.error.HTTPError as e:
        return e.code, {k.lower(): v for k, v in (e.headers or {}).items()}, e.read()
    except (urllib.error.URLError, OSError) as e:
        raise XboxError("network: %s" % getattr(e, "reason", e)) from None


def _form(url, fields):
    st, h, b = _req("POST", url, urllib.parse.urlencode(fields).encode(),
                    {"Content-Type": "application/x-www-form-urlencoded"})
    try:
        return st, json.loads(b or b"{}")
    except ValueError:
        raise XboxError("Microsoft sign-in returned an unexpected reply (HTTP %d)" % st) from None


def _detail(hd, body):
    """Short, safe reason from an Xbox reply (no tokens are ever in these fields)."""
    out = []
    try:
        d = json.loads(body or b"")
        for k in ("code", "errorCode", "XErr", "error", "description", "message", "errorMessage", "Message"):
            v = d.get(k)
            if v not in (None, "") and not isinstance(v, (dict, list)):
                out.append("%s=%s" % (k, v))
    except (ValueError, AttributeError):
        txt = (body or b"")[:200].decode("utf-8", "replace").strip()
        if txt:
            out.append(txt)
    for k in ("x-err", "www-authenticate", "x-xblcorrelationid"):
        if hd.get(k) and hd[k].strip("0-"):
            out.append("%s=%s" % (k, hd[k][:200]))
    return "; ".join(out)[:500]


def _log(method, url, st, hd, body, note=""):
    """Failed Xbox requests go to Documents/GTA6 Save Tool/Logs/xbox.log. No tokens; ids are masked."""
    try:
        p = urllib.parse.urlsplit(url)
        path = re.sub(r"xuid\(\d+\)", "xuid(*)", p.path)
        os.makedirs(os.path.dirname(LOG), exist_ok=True)
        if os.path.exists(LOG) and os.path.getsize(LOG) > 512 * 1024:
            os.replace(LOG, LOG + ".old")
        with open(LOG, "a", encoding="utf-8") as f:
            f.write("%s %s %s%s -> HTTP %s %s %s\n" % (time.strftime("%Y-%m-%d %H:%M:%S"), method, p.netloc, path, st, note,
                                                  _detail(hd, body) or "(no details)"))
    except OSError:
        pass


def _http_error(st, what, hd=None, body=b""):
    why = _detail(hd or {}, body)
    tail = " Xbox said: %s." % why if why else ""
    if what.startswith("upload") and st in (401, 403):
        return XboxError("Xbox refused the write (HTTP %d, %s). Signing in again won't change this; your edited files are still "
                         "saved on this PC.%s" % (st, what, tail), st)
    if st in (401, 403):
        return XboxError("%s: Xbox denied the request (HTTP %d). Sign in with the account that owns the save.%s" % (what, st, tail), st)
    if st in (409, 412, 423):
        return XboxError("%s: the cloud save is in use or changed in the meantime (HTTP %d). Close the game everywhere, "
                         "wait a minute and download again.%s" % (what, st, tail), st)
    if st == 404:
        return XboxError("%s: not found on Xbox (HTTP 404). Download your saves again.%s" % (what, tail), st)
    if st == 429:
        return XboxError("%s: Xbox is throttling requests. Wait a minute." % what, st)
    return XboxError("%s: Xbox storage error (HTTP %d).%s" % (what, st, tail), st)


def _b64u(v):
    return base64.urlsafe_b64encode(v.to_bytes(32, "big")).rstrip(b"=").decode()


class Signer:
    """P-256 proof key plus Xbox request signing (policy version 1)."""

    def __init__(self, pem=None):
        from cryptography.hazmat.primitives import serialization as ser
        from cryptography.hazmat.primitives.asymmetric import ec
        self.key = ser.load_pem_private_key(pem.encode(), None) if pem else ec.generate_private_key(ec.SECP256R1())
        self.pem = self.key.private_bytes(ser.Encoding.PEM, ser.PrivateFormat.PKCS8, ser.NoEncryption()).decode()
        n = self.key.public_key().public_numbers()
        self.proof = {"use": "sig", "alg": "ES256", "kty": "EC", "crv": "P-256", "x": _b64u(n.x), "y": _b64u(n.y)}

    @staticmethod
    def stream(ft, method, url, authorization, body):
        p = urllib.parse.urlsplit(url)
        pathq = (p.path or "/") + ("?" + p.query if p.query else "")
        return (struct.pack(">IBQB", 1, 0, ft, 0) + ("%s\0%s\0%s\0" % (method.upper(), pathq, authorization)).encode("ascii")
                + body[:SIGNED_BODY] + b"\0")

    def sign(self, method, url, authorization="", body=b"", ft=None):
        from cryptography.hazmat.primitives import hashes
        from cryptography.hazmat.primitives.asymmetric import ec, utils
        ft = ft or int((time.time() + 11644473600) * 10000000)
        der = self.key.sign(self.stream(ft, method, url, authorization, body), ec.ECDSA(hashes.SHA256()))
        r, s = utils.decode_dss_signature(der)
        return base64.b64encode(struct.pack(">IQ", 1, ft) + r.to_bytes(32, "big") + s.to_bytes(32, "big")).decode()


def unpack_atom(data):
    """Xbox may store a file gzip-compressed."""
    if data[:2] == b"\x1f\x8b":
        try:
            return gzip.decompress(data)
        except (OSError, EOFError):
            pass
    return data


def _parse_time(s):
    import calendar
    return calendar.timegm(time.strptime(s[:19], "%Y-%m-%dT%H:%M:%S"))


class XboxLive:
    def __init__(self, client_id=None):
        self.client_id = client_id or CLIENT_ID
        self.state = self._load()
        self.session = None          # {"xsts", "uhs", "xuid", "gamertag", "expires"}
        self._pending = None
        self._msa = None             # (access token, expires): in memory only
        self._bound = None           # key-bound session, made when a write needs it

    # ---------------------------------------------------------------- persistence
    @staticmethod
    def _load():
        try:
            with open(STORE, encoding="utf-8") as f:
                return json.load(f)
        except (OSError, ValueError):
            return {}

    def _save(self):
        os.makedirs(os.path.dirname(STORE), exist_ok=True)
        with open(STORE + ".tmp", "w", encoding="utf-8") as f:
            json.dump(self.state, f)
        os.replace(STORE + ".tmp", STORE)

    @property
    def signed_in(self):
        return bool(self.session and self.session["expires"] > time.time() + 60) or bool(self.state.get("refresh_token"))

    @property
    def gamertag(self):
        return (self.session or {}).get("gamertag") or self.state.get("gamertag", "")

    def sign_out(self):
        self.state, self.session, self._pending, self._msa, self._bound = {}, None, None, None, None
        self._save()

    # ---------------------------------------------------------------- sign-in
    def start_signin(self):
        st, d = _form(LOGIN + "/devicecode", {"client_id": self.client_id, "scope": SCOPE})
        if d.get("error") or not d.get("device_code"):
            raise XboxError("Microsoft sign-in could not start: %s" % (d.get("error_description") or d.get("error") or st))
        uri = d.get("verification_uri", "")
        if urllib.parse.urlparse(uri).hostname not in ("microsoft.com", "www.microsoft.com", "login.live.com",
                                                       "login.microsoftonline.com", "aka.ms"):
            raise XboxError("unexpected sign-in address")
        self._pending = {"device_code": d["device_code"], "expires": time.time() + int(d.get("expires_in", 900)),
                         "interval": max(3, int(d.get("interval", 5)))}
        return {"user_code": d["user_code"], "verification_uri": uri, "interval": self._pending["interval"]}

    def poll_signin(self):
        p = self._pending
        if not p:
            raise XboxError("no sign-in in progress")
        if time.time() > p["expires"]:
            self._pending = None
            raise XboxError("the sign-in code expired, start again")
        try:
            st, d = _form(LOGIN + "/token", {"client_id": self.client_id, "device_code": p["device_code"],
                                             "grant_type": "urn:ietf:params:oauth:grant-type:device_code"})
        except XboxError:
            return "pending"                          # a dropped connection must not lose the code
        if d.get("error") in ("authorization_pending", "slow_down") or (st >= 500 and not d.get("access_token")):
            return "pending"
        if d.get("error") or not d.get("access_token"):
            self._pending = None
            raise XboxError("Microsoft sign-in failed: %s" % (d.get("error_description") or d.get("error")))
        self._finish(d)
        self._pending = None
        return "authorized"

    def _finish(self, tok):
        if tok.get("refresh_token"):
            self.state["refresh_token"] = tok["refresh_token"]
        self._msa = (tok["access_token"], time.time() + int(tok.get("expires_in", 3600)))
        self._bound = None
        self.session = self._exchange(tok["access_token"])
        self.state.update(xuid=self.session["xuid"], gamertag=self.session["gamertag"])
        self._save()

    def _auth_post(self, url, props, rp, what, signer=None):
        body = json.dumps({"RelyingParty": rp, "TokenType": "JWT", "Properties": props}).encode()
        h = {"Content-Type": "application/json", "Accept": "application/json", "x-xbl-contract-version": "1"}
        if signer:
            h["Signature"] = signer.sign("POST", url, "", body)
        st, hd, b = _req("POST", url, body, h)
        if st != 200:
            _log("POST", url, st, hd, b)
            try:
                x = XERR.get(int(json.loads(b).get("XErr", 0)))
            except (ValueError, AttributeError, TypeError):
                x = None
            why = x or _detail(hd, b)
            raise XboxError("%s failed (HTTP %d)%s" % (what, st, ": " + why if why else ""), st)
        return json.loads(b)

    def _exchange(self, access_token, signer=None, device=None):
        """Microsoft token -> Xbox session. With signer + device the result is bound to our proof key."""
        uprops = {"AuthMethod": "RPS", "SiteName": "user.auth.xboxlive.com", "RpsTicket": "d=" + access_token}
        xprops = {"SandboxId": "RETAIL"}
        if signer:
            uprops["ProofKey"] = signer.proof
            xprops.update(DeviceToken=device, ProofKey=signer.proof)
        user = self._auth_post("https://user.auth.xboxlive.com/user/authenticate", uprops, "http://auth.xboxlive.com",
                               "Xbox user sign-in", signer)["Token"]
        xprops["UserTokens"] = [user]
        d = self._auth_post("https://xsts.auth.xboxlive.com/xsts/authorize", xprops, "http://xboxlive.com",
                            "Xbox authorization", signer)
        xui = (d.get("DisplayClaims") or {}).get("xui") or []
        if len(xui) != 1 or not xui[0].get("xid") or not xui[0].get("uhs"):
            raise XboxError("Xbox returned no single identity")
        return {"xsts": d["Token"], "uhs": xui[0]["uhs"], "xuid": xui[0]["xid"],
                "gamertag": xui[0].get("gtg") or xui[0].get("mgt") or "Xbox profile", "expires": _parse_time(d["NotAfter"])}

    def _refresh(self):
        rt = self.state.get("refresh_token")
        if not rt:
            raise XboxError("Sign in to Xbox first.")
        st, d = _form(LOGIN + "/token", {"client_id": self.client_id, "scope": SCOPE, "grant_type": "refresh_token",
                                         "refresh_token": rt})
        if d.get("error") in ("invalid_grant", "interaction_required", "consent_required"):
            self.state.pop("refresh_token", None)
            self.session = self._msa = self._bound = None
            self._save()
            raise XboxError("Your Xbox sign-in expired. Sign in again.")
        if d.get("error") or not d.get("access_token"):
            raise XboxError("Microsoft sign-in is unavailable right now (%s). Try again shortly." % (d.get("error") or "HTTP %d" % st))
        self._finish(d)

    def ensure(self):
        if not (self.session and self.session["expires"] > time.time() + 120):
            self._refresh()
        return self.session

    def _auth(self):
        s = self.ensure()
        return "XBL3.0 x=%s;%s" % (s["uhs"], s["xsts"])

    # ---------------------------------------------------------------- key-bound session (writes)
    def bound(self):
        """Session whose token carries our public key, so signed writes can be verified by Xbox."""
        if self._bound and self._bound["expires"] > time.time() + 120:
            return self._bound
        s = self.ensure()
        if not (self._msa and self._msa[1] > time.time() + 120):
            self._refresh()
            s = self.session
        signer = Signer()                             # new key per run: nothing secret is written to disk
        ver = platform.version() if os.name == "nt" else "10.0.19045"
        dev = self._auth_post("https://device.auth.xboxlive.com/device/authenticate",
                              {"AuthMethod": "ProofOfPossession", "Id": "{%s}" % uuid.uuid4(), "DeviceType": "Win32",
                               "Version": ver, "ProofKey": signer.proof}, "http://auth.xboxlive.com",
                              "Xbox device sign-in", signer)["Token"]
        b = self._exchange(self._msa[0], signer, dev)
        if b["xuid"] != s["xuid"]:
            raise XboxError("Xbox returned a different account for the upload sign-in; stopping.")
        b["signer"] = signer
        self._bound = b
        return b

    # ---------------------------------------------------------------- title lookup
    def find_gta6(self):
        s = self.ensure()
        url = "https://titlehub.xboxlive.com/users/xuid(%s)/titles/titlehistory/decoration/scid,detail?maxItems=1000" % s["xuid"]
        st, h, b = _req("GET", url, headers={"Authorization": self._auth(), "x-xbl-contract-version": "2",
                                             "Accept": "application/json", "Accept-Language": "en-US"})
        if st != 200:
            _log("GET", url, st, h, b)
            raise _http_error(st, "game list", h, b)
        titles = json.loads(b).get("titles") or []
        hits = [t for t in titles if t.get("serviceConfigId") and (
            str(t.get("titleId") or "") == GTA6_TITLE_ID or
            re.search(r"\b(grand theft auto|gta) (vi|6)\b", (t.get("name") or "").lower()))]     # not "... Vice City"
        hits.sort(key=lambda t: str(t.get("titleId") or "") != GTA6_TITLE_ID)
        if not hits:
            raise XboxError("GTA VI isn't in this account's Xbox game history (or it has no cloud saves yet).")
        t = hits[0]
        return {"name": t.get("name"), "titleId": t.get("titleId"), "scid": t["serviceConfigId"],
                "pfn": t.get("pfn") or ""}

    # ---------------------------------------------------------------- storage
    def _root(self, game):
        return "https://titlestorage.xboxlive.com/connectedstorage/users/xuid(%s)/scids/%s" % (
            self.ensure()["xuid"], urllib.parse.quote(game["scid"]))

    def _call(self, game, method, suffix="", body=None, etag=None, accept="application/json", what="storage", write=False):
        url = self._root(game) + (suffix if (not suffix or suffix.startswith("?")) else "/" + suffix)
        h = {"x-xbl-contract-version": "107", "Accept": accept}
        if game.get("pfn"):
            h["x-xbl-pfn"] = game["pfn"]
        if etag:
            h["If-Match"] = etag
        data = body.encode("utf-8") if isinstance(body, str) else body
        if data is not None:
            h["Content-Type"] = "application/json; charset=utf-8"
        if write:
            b = self.bound()
            h["Authorization"] = "XBL3.0 x=%s;%s" % (b["uhs"], b["xsts"])
            h["Signature"] = b["signer"].sign(method, url, h["Authorization"], data or b"")
        else:
            h["Authorization"] = self._auth()
        st, hd, b = _req(method, url, data, h, timeout=120)
        if not 200 <= st < 300:
            _log(method, url, st, hd, b, "[signed]" if write else "")
            raise _http_error(st, what, hd, b)
        return hd, b

    def containers(self, game):
        out, cont, seen = [], None, set()
        while True:
            _, b = self._call(game, "GET", "" if cont is None else "?continuationToken=" + urllib.parse.quote(cont),
                              what="save list")
            d = json.loads(b)
            for x in d.get("blobs") or []:
                out.append({"path": x["fileName"], "name": x.get("displayName") or x["fileName"], "etag": x.get("eTag"),
                            "time": x.get("clientFileTime")})
            cont = (d.get("pagingInfo") or {}).get("continuationToken")
            if not cont or cont in seen or len(seen) > 200:
                return out
            seen.add(cont)

    def atoms(self, game, container_path):
        enc = "/".join(urllib.parse.quote(p, safe="") for p in container_path.split("/"))
        _, b = self._call(game, "GET", enc, what="save container")
        atoms = json.loads(b).get("atoms") or {}
        for ref in atoms.values():
            uuid.UUID(ref.split(",")[0])          # validate
        return atoms

    def head_atom(self, game, ref):
        return self.read_atom(game, ref)[1]           # the ETag comes with the file; saves are under 1 MB

    def read_raw(self, game, ref):
        hd, b = self._call(game, "GET", urllib.parse.quote(ref, safe=""), accept="application/octet-stream", what="save file")
        return b, hd.get("etag")

    def read_atom(self, game, ref):
        b, etag = self.read_raw(game, ref)
        return unpack_atom(b), etag

    def download_all(self, game, slot_filter=None):
        """{container name: {atom name: bytes}} plus a manifest with atom refs and ETags."""
        files, manifest = {}, {}
        for c in self.containers(game):
            if slot_filter and c["name"] not in slot_filter:
                continue
            if c["name"] in files:
                raise XboxError("two cloud saves are both called %s; stopping so neither is mixed up." % c["name"])
            for name, ref in self.atoms(game, c["path"]).items():
                data, etag = self.read_atom(game, ref)
                files.setdefault(c["name"], {})[name] = data
                manifest.setdefault(c["name"], {"path": c["path"], "etag": c["etag"], "atoms": {}})["atoms"][name] = {
                    "ref": ref, "etag": etag, "sha256": hashlib.sha256(data).hexdigest(), "size": len(data)}
        return files, manifest

    # ---------------------------------------------------------------- guarded replace
    def _replace_atom(self, game, ref, data, etag, log):
        atom_id = str(uuid.UUID(ref.split(",")[0]))
        _, b = self._call(game, "POST", "atoms/" + atom_id, json.dumps({"size": len(data)}, separators=(",", ":")), etag,
                          what="upload start", write=True)
        blob = json.loads(b).get("blobUri", "")
        u = urllib.parse.urlsplit(blob)
        if u.scheme != "https" or not u.query or not (u.hostname or "").endswith((".blob.core.windows.net",
                                                                                  ".blob.storage.azure.net")):
            raise XboxError("Xbox returned an unexpected upload address; nothing was committed.")
        ids, first = [], int.from_bytes(os.urandom(4), "big") % (2 ** 31 - 1024)
        for off in range(0, len(data), BLOCK):
            bid = base64.b64encode(struct.pack("<i", first + len(ids))).decode()
            url = "%s://%s%s?comp=block&blockId=%s&%s" % (u.scheme, u.netloc, u.path, urllib.parse.quote(bid, safe=""), u.query)
            st, _, _ = _req("PUT", url, data[off:off + BLOCK], {"x-ms-blob-type": "BlockBlob",
                                                                "Content-Type": "application/octet-stream"}, timeout=300)
            if not 200 <= st < 300:
                raise XboxError("upload block failed (HTTP %d); nothing was committed." % st)
            ids.append(bid)
        log("committing %d bytes…" % len(data))
        self._call(game, "POST", "atoms/%s?commit=true" % atom_id,
                   json.dumps({"BlockIds": ids, "Size": len(data)}, separators=(",", ":")), etag, what="upload commit",
                   write=True)
        back, new_etag = self.read_raw(game, ref)
        if back != data:
            raise XboxError("the cloud file doesn't match what was uploaded")
        return new_etag

    def upload_slot(self, game, slot_name, new_files, backup_dir, log=print, expect=None):
        """Replace the atoms of one save container (e.g. SARC0002: Save Game Data + Save Game Header).
        Guards: fresh listing; every atom exclusive to this container; strong ETags; full backup of the cloud copy;
        verify-after-write by re-download; on any failure every file that changed is put back from the backup.
        expect: {file: [sha256, ...]} the cloud copy must still match (the download the edit was based on)."""
        conts = self.containers(game)
        c = next((x for x in conts if x["name"] == slot_name), None)
        if not c:
            raise XboxError("%s isn't in this account's cloud saves." % slot_name)
        atoms = self.atoms(game, c["path"])
        if set(new_files) - set(atoms):
            raise XboxError("the cloud container doesn't have %s" % ", ".join(sorted(set(new_files) - set(atoms))))
        mine = {str(uuid.UUID(atoms[n].split(",")[0])) for n in new_files}
        for other in conts:
            if other["path"] == c["path"]:
                continue
            for ref in self.atoms(game, other["path"]).values():
                if str(uuid.UUID(ref.split(",")[0])) in mine:
                    raise XboxError("a file is shared with another save container; refusing to change it.")
        os.makedirs(backup_dir, exist_ok=True)
        orig = {}
        for n in new_files:
            data, etag = self.read_raw(game, atoms[n])
            if expect and hashlib.sha256(unpack_atom(data)).hexdigest() not in expect.get(n, ()):
                raise XboxError("%s in the cloud is different from the one you downloaded and edited (you may have played "
                                "since). Download again and redo the edit. Nothing was changed." % slot_name)
            if not etag or etag.startswith("W/"):
                raise XboxError("Xbox gave no strong version tag for %s; refusing to overwrite." % n)
            with open(os.path.join(backup_dir, "%s - %s" % (slot_name, n)), "wb") as f:
                f.write(unpack_atom(data))
            orig[n] = (data, etag)
        blobs = {n: gzip.compress(new_files[n]) if unpack_atom(orig[n][0]) != orig[n][0] else new_files[n] for n in new_files}
        log("cloud copy of %s backed up to %s" % (slot_name, backup_dir))
        log("preparing a signed upload session…")
        self.bound()                                  # fails here, before anything is touched, if Xbox won't issue it
        done = []
        order = sorted(new_files, key=lambda n: 0 if "Data" in n else 1)       # data first, header last
        tried = []
        try:
            for n in order:
                log("uploading %s / %s (%d bytes)…" % (slot_name, n, len(blobs[n])))
                tried.append(n)
                self._replace_atom(game, atoms[n], blobs[n], orig[n][1], log)
                done.append(n)
        except Exception as err:
            for n in reversed(tried):                 # includes the file whose commit may or may not have landed
                try:
                    cur, et = self.read_raw(game, atoms[n])
                    if cur == orig[n][0]:
                        continue
                    if cur != blobs[n]:
                        raise XboxError("the cloud copy was changed by something else; left alone")
                    log("rolling back %s…" % n)
                    self._replace_atom(game, atoms[n], orig[n][0], et, log)
                except Exception as e:  # noqa: BLE001
                    log("ROLLBACK FAILED for %s (%s). The backup is in %s" % (n, e, backup_dir))
                    raise XboxError("%s  ROLLBACK FAILED for %s: the original is in %s" % (err, n, backup_dir)) from err
            raise XboxError("%s Your cloud save is unchanged (checked)." % err, getattr(err, "status", None)) from err
        if self.atoms(game, c["path"]) != atoms:
            log("note: the container's file list changed during upload; check the save in game")
        return {"slot": slot_name, "files": done, "backup": backup_dir}
