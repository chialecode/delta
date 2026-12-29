"""Back up main and private research. Git, Python 3.12 and GnuPG 2.2+ are required."""

import argparse
import getpass
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parents[1]


def git(*args):
    return subprocess.check_output(["git", "-C", ROOT, *args], encoding="utf-8").strip()


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def crypt(source, target, passphrase, *, decrypt=False):
    program = shutil.which("gpg")
    if not program and os.name == "nt":
        program = str(Path(os.environ["ProgramFiles"]) / "Git/usr/bin/gpg.exe")
    if not program:
        raise ValueError("GnuPG is required")
    mode = ["--decrypt"] if decrypt else ["--compress-algo", "none", "--symmetric"]
    subprocess.run(
        [program, "--batch", "--pinentry-mode", "loopback", "--no-symkey-cache", "--passphrase-fd", "0",
         "--output", str(target), *mode, str(source)],
        input=passphrase.encode("utf-8") + b"\n", check=True,
    )


def create(dest, private, password):
    if dest.exists():
        raise ValueError("Choose a new backup directory")
    if git("status", "--porcelain") or git("branch", "--show-current") != "main":
        raise ValueError("Commit or separately save outstanding work and switch to main")
    dest.parent.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(dir=dest.parent) as tmp:
        temp = Path(tmp)
        out = temp / "snapshot"
        out.mkdir()
        revision = git("rev-parse", "HEAD")
        git("bundle", "create", str(out / "repository.bundle"), "refs/heads/main")
        git("bundle", "verify", str(out / "repository.bundle"))
        archive = temp / "private.tar"
        with tarfile.open(archive, "w") as tar:
            for name in ("research", "preferences"):
                folder = private / name
                if folder.is_dir():
                    tar.add(folder, arcname=name)
        crypt(archive, out / "private.gpg", password)
        if git("rev-parse", "main") != revision:
            raise ValueError("main changed during backup")
        files = {item.name: digest(item) for item in out.iterdir()}
        manifest = {"main": revision, "files": files}
        (out / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
        out.rename(dest)


def verify(dest):
    manifest = json.loads((dest / "manifest.json").read_text(encoding="utf-8"))
    for name in ("repository.bundle", "private.gpg"):
        if digest(dest / name) != manifest["files"][name]:
            raise ValueError(f"Checksum mismatch for {name}")
    bundle = str(dest / "repository.bundle")
    git("bundle", "verify", bundle)
    if git("bundle", "list-heads", bundle) != manifest["main"] + " refs/heads/main":
        raise ValueError("Unexpected main revision")
    return manifest["main"]


def restore(dest, private, password):
    revision = verify(dest)
    git("merge-base", "--is-ancestor", revision, "main")
    if any((private / name).exists() for name in ("research", "preferences")):
        raise ValueError("Existing research or preferences found. Restore into a fresh clone")
    private.mkdir(exist_ok=True)
    with TemporaryDirectory(dir=private) as tmp:
        archive = Path(tmp) / "private.tar"
        crypt(dest / "private.gpg", archive, password, decrypt=True)
        unpacked = Path(tmp) / "unpacked"
        with tarfile.open(archive) as tar:
            tar.extractall(unpacked, filter="data")
        moved = []
        try:
            for name in ("research", "preferences"):
                if (unpacked / name).is_dir():
                    (unpacked / name).rename(private / name)
                    moved.append(name)
        except OSError:
            for name in moved:
                (private / name).rename(unpacked / name)
            raise


def main():
    parser = argparse.ArgumentParser(description=__doc__, epilog=(
        "Create a snapshot outside the repo. Recover with git clone -b main <directory>/repository.bundle "
        "then run restore in the clone. Save runtime data, signing keys and other untracked files separately."
    ))
    parser.add_argument("action", choices=["create", "verify", "restore"])
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    dest = args.directory.resolve()
    common = Path(git("rev-parse", "--path-format=absolute", "--git-common-dir"))
    if dest.is_relative_to(ROOT) or dest.is_relative_to(common):
        parser.error("Use an external directory")
    if args.action == "verify":
        print(verify(dest))
        return
    password = getpass.getpass("Private backup passphrase: ")
    if not password:
        parser.error("Passphrase required")
    if args.action == "create":
        if password != getpass.getpass("Repeat passphrase: "):
            parser.error("Passphrases differ")
        create(dest, common / "local", password)
    else:
        restore(dest, common / "local", password)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, subprocess.CalledProcessError, tarfile.TarError) as exc:
        sys.exit(str(exc))
