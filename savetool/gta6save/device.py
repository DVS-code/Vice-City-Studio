"""This PC's device hash for the licence server.

The launcher and the save tool each carry a byte-identical copy of this file, and must: the server binds a key to the
first hash it sees, so any difference looks like another PC. Changing SALT, the input or the algorithm locks out every
key already in use.
"""
import hashlib
import winreg

SALT = "Xuvo.GTA6SaveEditor.device.v1:"


def device_hash():
    """SHA-256 hex of the Windows machine ID. Raises OSError when Windows has none: never guess or make one up."""
    with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Cryptography", 0,
                        winreg.KEY_READ | winreg.KEY_WOW64_64KEY) as k:     # the same value for 32- and 64-bit apps
        guid = str(winreg.QueryValueEx(k, "MachineGuid")[0]).strip().lower()
    if not guid:
        raise OSError("no machine ID")
    return hashlib.sha256((SALT + guid).encode("utf-8")).hexdigest()
