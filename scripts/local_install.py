"""delta 的 Windows 本机交付入口。默认只检查。依赖 Python 3.12 和 Git。"""

import argparse
import hashlib
import json
import msvcrt
import os
import re
import subprocess
import sys
import winreg
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DATA = Path(os.environ["LOCALAPPDATA"])
CHANNEL = "delta"
PROGRAM = DATA / "Programs" / CHANNEL
RECEIPT = ROOT / ".local/reports/install.json"


def require(ok, message):
    if not ok:
        raise ValueError(message)


def git(*args):
    result = subprocess.run(["git", "-C", ROOT, *args], capture_output=True, encoding="utf-8", check=False)
    if result.returncode:
        raise ValueError(result.stderr.strip() or f"git {args[0]} 失败")
    return result.stdout.strip()


def revision(ref):
    return git("rev-parse", "--verify", "--end-of-options", ref + "^{commit}")


def read_json(path):
    return json.loads(path.read_text(encoding="utf-8-sig"))


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def installed_version():
    key = r"Software\Microsoft\Windows\CurrentVersion\Uninstall"
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER, key + "\\app.desktop." + CHANNEL.lower()) as entry:
        folder = Path(winreg.QueryValueEx(entry, "InstallLocation")[0])
        require(folder == PROGRAM, "安装目录已变更，请先核对通道和资料目录")
        return winreg.QueryValueEx(entry, "DisplayVersion")[0]


def installed_files():
    require(
        not os.environ.get("DELTA_DATA_DIR") and not (PROGRAM / ".delta-portable").exists(),
        "检测到数据重定向或便携模式，请核对实际使用的资料库",
    )
    exe = PROGRAM / "delta.exe"
    require(exe.is_file(), "已安装的程序文件缺失")
    return {"channel": CHANNEL, "version": installed_version(), "sha256": digest(exe)}


def verified_install(head, *, initial=False):
    state = installed_files()
    version = state["version"]
    require(re.fullmatch(r"0[.]1[.][1-9][0-9]*", version), "仅接收本产品正式版")
    receipt = read_json(RECEIPT)
    require(receipt.get("installed") is True and receipt.get("skipped") is False, "本次安装失败或已跳过")
    require(
        not receipt.get("error") and not receipt.get("dirty") and not receipt.get("testIdentity"),
        "需要目标通道的干净回执",
    )
    require(receipt.get("relaunched") is True, "回执未确认已装程序启动")
    require(
        receipt["identity"] == state["channel"].lower() and receipt["newVersion"] == version, "回执通道或版本不一致"
    )
    commit = receipt.get("gitHeadSha") or receipt.get("gitCommit")
    require(re.fullmatch(r"[a-f0-9]{7,40}", commit or ""), "安装回执缺少提交")
    sha = revision(commit)
    meta = read_json(PROGRAM / "build-info.json")
    require(meta["version"] == version and revision(meta["git_commit"]) == sha, "DELTA 安装元数据与回执不一致")
    if not initial:
        require(version == (ROOT / "VERSION").read_text(encoding="utf-8").strip(), "回执版本与 VERSION 不符")
        require(sha == head, "安装回执不是本次提交")
    return dict(state, commit=sha)


def check(state, candidate):
    previous = state["commit"]
    require(re.fullmatch(r"[0-9a-f]{40}", previous), "安装基线缺少完整提交号")
    result = subprocess.run(["git", "-C", ROOT, "merge-base", "--is-ancestor", previous, candidate], check=False)
    require(result.returncode == 0, "没有包含已装提交 " + previous[:10])
    return "仅核对安装来源，当前外壳未接管旧库"


def clean_local(head):
    require(git("branch", "--show-current") == "main" and revision("HEAD") == head, "请先整合到 main 并复核提交")
    require(not git("status", "--porcelain"), "工作树有未提交变更")


def install(old, head):
    require(old["commit"] != head, "此提交已安装")
    version = (ROOT / "VERSION").read_text(encoding="utf-8").strip()
    require(re.fullmatch(r"0[.]1[.][1-9][0-9]*", version), "VERSION 应为 0.1.N 的正式版号")
    require(tuple(map(int, version.split("."))) > tuple(map(int, old["version"].split("."))), "本机交付请先递增 VERSION")
    flags = subprocess.CREATE_NO_WINDOW | subprocess.BELOW_NORMAL_PRIORITY_CLASS
    cli = ["cargo", "run", "-p", "delta-cli", "--"]
    output = ROOT / ".local/reports/release" / head
    package = output / f"delta-{version}" / f"delta-setup-{version}-x64.exe"
    if not package.exists():
        subprocess.run(
            [*cli, "release-build", "--version", version, "--out-dir", str(output)],
            cwd=ROOT, check=True, creationflags=flags,
        )
    command = [*cli, "install-release", "--package", str(package)]
    clean_local(head)
    require(all(old.get(key) == value for key, value in installed_files().items()), "构建期间已装副本发生变化")
    check(old, head)
    previous_receipt = digest(RECEIPT) if RECEIPT.is_file() else None
    subprocess.run(command, cwd=ROOT, check=True, creationflags=flags)
    clean_local(head)
    require(digest(RECEIPT) != previous_receipt, "安装命令没有生成新回执")
    return verified_install(head)


def read_baseline(target):
    require(target.is_file(), "找不到安装基线。已装版本请先核对安装来源再执行 init")
    state = read_json(target)
    require(
        all(state.get(k) == v for k, v in installed_files().items()),
        "安装已变化，请复核现场与成功回执后用 sync 同步基线",
    )
    return state


def process(action, ref):
    head = revision(ref)
    common = Path(git("rev-parse", "--path-format=absolute", "--git-common-dir"))
    target = common / "local/install/baseline.json"
    if action == "check":
        state = read_baseline(target)
        schemas = check(state, head)
    else:
        target.parent.mkdir(parents=True, exist_ok=True)
        with (target.parent / "install.lock").open("a+b") as lock:
            try:
                msvcrt.locking(lock.fileno(), msvcrt.LK_NBLCK, 1)
            except OSError as exc:
                raise ValueError("同一项目的交付锁不可用，请核实并发安装") from exc
            clean_local(head)
            if action == "init":
                require(not target.exists(), "已建立基线")
                state = verified_install(head, initial=True)
            elif action == "sync":
                previous = read_json(target)
                check(previous, head)
                state = verified_install(head)
                require(
                    state["sha256"] != previous["sha256"] or state["version"] != previous["version"],
                    "安装文件和版本与已记录的基线相同",
                )
            else:
                old = read_baseline(target)
                check(old, head)
                state = install(old, head)
            schemas = check(state, head)
            clean_local(head)
            temp = target.with_suffix(".tmp")
            temp.write_text(json.dumps(state, indent=2) + "\n", encoding="utf-8")
            temp.replace(target)
    print(f"{CHANNEL}  {state['version']}  回执 {state['commit'][:10]} -> {ref} {head[:10]}  {schemas}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["check", "init", "install", "sync"], nargs="?", default="check")
    parser.add_argument("--ref", default="HEAD", help="只读比较另一个本地提交或分支")
    args = parser.parse_args()
    if args.action != "check" and args.ref != "HEAD":
        parser.error("初始化、同步和交付须从 main 的 HEAD 执行")
    try:
        process(args.action, args.ref)
    except (ValueError, KeyError, TypeError, OSError, subprocess.CalledProcessError) as exc:
        print(f"{CHANNEL}  停止  {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    if not sys.stdout.isatty():
        sys.stdout.reconfigure(encoding="utf-8")
        sys.stderr.reconfigure(encoding="utf-8")
    sys.exit(main())
