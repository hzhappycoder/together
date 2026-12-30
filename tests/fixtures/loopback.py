"""Platform details for opt-in CLI tests using a local provider."""
import os
from pathlib import Path
import shutil
import subprocess
import sys

BINARY = "together.exe" if os.name == "nt" else "together"


def isolated(env):
    if os.name == "nt":
        home = Path(env["HOME"])
        for key in ("SystemRoot", "WINDIR", "ComSpec", "PATHEXT", "SystemDrive", "ProgramFiles"):
            if key in os.environ:
                env[key] = os.environ[key]
        env.update(USERPROFILE=str(home), APPDATA=str(home / "AppData/Roaming"),
                   LOCALAPPDATA=str(home / "AppData/Local"), TEMP=str(home), TMP=str(home))
    return env


def program(name):
    if os.name != "nt":
        return name
    path = shutil.which(name)
    if not path:
        raise FileNotFoundError(name)
    return path


def probe(name):
    args = [program(name), *sys.argv[1:]]
    if os.name == "nt":
        sys.exit(subprocess.call(args))
    os.execvp(name, args)
