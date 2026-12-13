"""Licence check for the packaged app: every start asks the Xuvo server whether this PC's key is valid.

The launcher stores the key encrypted with Windows DPAPI, which only the same Windows account on the same PC can
decrypt. A copy of the exe on another PC therefore has no key to send, and the server decides about the rest.
"""
from __future__ import annotations

import ctypes
import http.client
import json
import os
import ssl
import sys
import urllib.error
import urllib.request
from ctypes import wintypes

from .device import device_hash

URL = "https://xuvo.dev/api/gta6/validate"
AGENT = "XuvoSaveEditor/1.0"
ENTROPY = b"Xuvo.GTA6SaveEditor.licence.v1"          # same value in the launcher
TITLE = "GTA 6 Save Editor"
MSG_NO_KEY = "This copy isn't unlocked on this PC.\n\nOpen the Xuvo launcher and enter your licence key."
MSG_INVALID = "Your licence key isn't valid.\n\nOpen the Xuvo launcher and enter the key from your email."
MSG_OFFLINE = "Can't reach the server — check your connection.\n\nThe editor needs the internet to check your licence."
MSG_DEVICE = "This key is already active on another PC. If you replaced your PC, contact Xuvo support."
MSG_NO_ID = "Windows didn't provide this PC's ID, so the licence can't be checked. Contact Xuvo support."
MSG_BUSY = "Too many licence checks. Wait about 10 minutes, then try again."
MSG_SERVER = "The licence server had a problem. Try again in a moment."


class Refused(Exception):
    def __init__(self, msg, retry=False):
        super().__init__(msg)
        self.retry = retry


class _Blob(ctypes.Structure):
    _fields_ = [("n", wintypes.DWORD), ("p", ctypes.c_void_p)]


def _blob(b):
    buf = ctypes.create_string_buffer(b, len(b))
    return _Blob(len(b), ctypes.cast(buf, ctypes.c_void_p)), buf


def unprotect(data):
    """DPAPI decrypt. None when this account on this PC didn't make it."""
    src, _a = _blob(data)
    ent, _b = _blob(ENTROPY)
    out = _Blob()
    if not ctypes.windll.crypt32.CryptUnprotectData(ctypes.byref(src), None, ctypes.byref(ent), None, None, 1,
                                                    ctypes.byref(out)):
        return None
    try:
        return ctypes.string_at(out.p, out.n)
    finally:
        ctypes.windll.kernel32.LocalFree(ctypes.c_void_p(out.p))


def path():
    return os.path.join(os.environ.get("LOCALAPPDATA", ""), "Xuvo", "GTA6SaveEditor", "licence.dat")


class _NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *a):
        return None


def _context():
    ctx = ssl.create_default_context()               # normal certificate and host name checks
    import certifi
    ctx.load_verify_locations(certifi.where())       # a fresh Windows may not have the root yet
    return ctx


def check():
    """Return quietly when the server accepts this PC's key, else raise Refused."""
    try:
        with open(path(), "rb") as f:
            key = unprotect(f.read(65536))
    except OSError:
        key = None
    if not key:
        raise Refused(MSG_NO_KEY)
    try:
        sent = {"key": key.decode("utf-8", "replace"), "device": device_hash()}
    except OSError:
        raise Refused(MSG_NO_ID) from None
    req = urllib.request.Request(URL, json.dumps(sent).encode(),
                                 {"User-Agent": AGENT, "Content-Type": "application/json"})
    opener = urllib.request.build_opener(_NoRedirect, urllib.request.HTTPSHandler(context=_context()))
    try:
        with opener.open(req, timeout=20) as r:
            body = json.loads(r.read(65536))
    except urllib.error.HTTPError as e:
        e.close()
        raise Refused(MSG_BUSY if e.code == 429 else MSG_SERVER, True) from None
    except ValueError:
        raise Refused(MSG_SERVER, True) from None
    except (urllib.error.URLError, http.client.HTTPException, OSError):
        raise Refused(MSG_OFFLINE, True) from None
    if not isinstance(body, dict) or body.get("valid") is not True:
        limited = isinstance(body, dict) and body.get("reason") == "device_limit"
        raise Refused(MSG_DEVICE if limited else MSG_INVALID)


def require():
    while True:
        try:
            return check()
        except Refused as e:
            # 0x10 error icon, 0x5 Retry/Cancel, 0x10000 foreground; 4 = Retry was pressed
            style = 0x10 | 0x10000 | (0x5 if e.retry else 0)
            if ctypes.windll.user32.MessageBoxW(None, str(e), TITLE, style) != 4:
                sys.exit(3)
