"""Query this repository's private research catalog. Requires Python 3.12 and Git."""

import argparse
import re
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def git(*args, cwd=ROOT):
    return subprocess.check_output(["git", "-C", cwd, *args], encoding="utf-8", errors="replace").strip()


def research_root():
    common = git("rev-parse", "--path-format=absolute", "--git-common-dir")
    return Path(common) / "local" / "research"


def entries(directory):
    catalog = directory / "catalog.toml"
    if not catalog.is_file():
        print("本机尚未恢复研究索引，可继续开发。", file=sys.stderr)
        return []
    with catalog.open("rb") as stream:
        return tomllib.load(stream).get("sources", [])


def audit(directory, records):
    # Never print a matched private name or the contents of a matching file.
    names = {entry["id"] for entry in records}
    excluded = directory / "exclude.txt"
    if excluded.is_file():
        names.update(line.strip() for line in excluded.read_text(encoding="utf-8").splitlines() if line.strip())
    if not names:
        print("本地未配置私有名称检查表。")
        return 0
    pattern = re.compile("|".join(re.escape(name) for name in sorted(names)), re.IGNORECASE)
    count = 0
    for label, value in [
        ("提交记录", git("log", "--format=%an %ae %cn %ce %B", "HEAD")),
        ("暂存路径", git("ls-files")),
    ]:
        if pattern.search(value):
            print(label, "含待核对的私有标识")
            count += 1
    for scope in ([], ["--cached"]):
        result = subprocess.run(
            ["git", "grep", "-I", "-i", "-l", "-F", *scope, "-f", "-", "--"],
            cwd=ROOT, input="\n".join(sorted(names)) + "\n", text=True, encoding="utf-8", capture_output=True,
        )
        if result.returncode not in (0, 1):
            raise ValueError("无法完成公开内容检查")
        count += len(result.stdout.splitlines())
    print(f"待核对项 {count}")
    return int(count > 0)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["list", "find", "check", "audit"], nargs="?", default="list")
    parser.add_argument("query", nargs="?")
    args = parser.parse_args()
    if args.action == "find" and not args.query:
        parser.error("find 需要功能领域或关键词")
    directory = research_root()
    records = entries(directory)
    if args.action == "audit":
        return audit(directory, records)
    problems = 0
    found = 0
    for item in records:
        path = (directory / item["path"]).resolve()
        if not path.is_relative_to(directory.resolve()):
            raise ValueError("资料路径超出本工程研究目录")
        if args.action == "check":
            if not path.exists() or (item.get("commit") and (
                not (path / ".git").is_dir() or git("rev-parse", "HEAD", cwd=path) != item["commit"]
            )):
                print("资料缺失或版本已变化", item["id"])
                problems += 1
        elif args.action == "list" or args.query.casefold() in str(item).casefold():
            print(item["id"], item.get("topics", []), path)
            found += 1
    if args.action == "check":
        print(f"研究资料 {len(records)} 条，待核对 {problems} 条")
        return int(bool(problems) or not (directory / "catalog.toml").exists())
    if not found:
        print("没有匹配的参考条目。")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (KeyError, OSError, ValueError, subprocess.CalledProcessError) as exc:
        sys.exit(str(exc))
