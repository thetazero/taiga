#!/usr/bin/env python3
"""Has Claude review a PR, and prints the comment to post on it: `tools/claude-review.py <PR> [commit]`.

.github/workflows/claude-review.yml runs it. Run by hand, it posts nothing. What to look for is in claude-review.md.

Claude gets the PR as files in a folder of its own, can only read there, and takes no settings or CLAUDE.md from it.
So whatever a PR says, it can't get at the token, or run or post anything.
"""

import json
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SCHEMA = {
    "type": "object",
    "properties": {
        "summary": {"type": "string"},
        "findings": {
            "type": "array",
            "items": {
                "type": "object",
                "properties": {
                    "title": {"type": "string"},
                    "detail": {"type": "string"},
                    "path": {"type": "string"},
                    "line": {"type": "integer"},
                },
                "required": ["title", "detail"],
            },
        },
    },
    "required": ["summary", "findings"],
}


def run(*args, **options):
    return subprocess.run(args, cwd=ROOT, check=True, stdout=subprocess.PIPE, **options).stdout


def gh(*args):
    return json.loads(run("gh", *args))


def comments(of):
    """Those of the user, tabs (which post as the user) and earlier reviews. The repo is public: others don't count."""
    return "\n\n".join(
        f"## {c['author']['login']}\n\n{c['body']}"
        for c in of["comments"]
        if c["authorAssociation"] == "OWNER" or c["author"]["login"] == "github-actions"
    )


def gather(folder, pr, commit):
    """Puts all that Claude is to read into `folder`."""
    text = f"# {pr['title']}\n\n{pr['body']}"
    issues = []
    for number in sorted({int(n) for n in re.findall(r"#(\d+)\b", text)} - {pr["number"]}):
        try:
            issue = gh("issue", "view", str(number), "--json", "title,body,comments")
        except subprocess.CalledProcessError:
            continue  # Not every number is an issue.
        issues.append(f"# #{number}: {issue['title']}\n\n{issue['body']}\n\n{comments(issue)}")

    base = f"origin/{pr['baseRefName']}"
    run("git", "fetch", "--quiet", "origin", pr["baseRefName"], commit)
    (folder / "pr.md").write_text(text)
    (folder / "issues.md").write_text("\n\n".join(issues) or "It names no issue.")
    (folder / "comments.md").write_text(comments(pr) or "Nothing yet.")
    (folder / "diff.patch").write_bytes(run("git", "diff", f"{base}...{commit}"))
    (folder / "tree").mkdir()
    run("tar", "x", "-C", str(folder / "tree"), input=run("git", "archive", commit))
    (folder / "rules").mkdir()
    for rules in ["CLAUDE.md", "docs/design.md"]:
        (folder / "rules" / Path(rules).name).write_bytes(run("git", "show", f"origin/main:{rules}"))


def review(folder):
    out = subprocess.run(
        ["claude", "-p", "Review the pull request in this folder.", "--model", "opus"]
        + ["--append-system-prompt", (ROOT / "tools/claude-review.md").read_text()]
        # No settings, CLAUDE.md, skills or hooks, no files outside the folder, and nothing that runs or writes.
        + ["--safe-mode", "--restricted", "--strict-mcp-config", "--tools", "Read,Grep,Glob"]
        + ["--output-format", "json", "--json-schema", json.dumps(SCHEMA)],
        cwd=folder,
        env={k: v for k, v in os.environ.items() if k != "GH_TOKEN"},
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        text=True,
    )
    try:
        found = json.loads(out.stdout).get("structured_output")
    except json.JSONDecodeError:
        found = None
    if out.returncode or not found:
        sys.exit(f"Claude ended without a verdict:\n{out.stdout}")
    return found


def comment(found, repo, commit):
    """The last line is for vibrant, and has to stay as it is."""
    findings = found["findings"]
    parts = ["**Claude's review found problems.**" if findings else "**Claude's review found nothing to fix.**"]
    for i, f in enumerate(findings, 1):
        where = ""
        if f.get("path"):
            line = f.get("line")
            at = f"{f['path']}:{line}" if line else f["path"]
            where = f"\n\n[`{at}`](https://github.com/{repo}/blob/{commit}/{f['path']}" + (f"#L{line})" if line else ")")
        parts.append(f"### {i}. {f['title']}{where}\n\n{f['detail']}")
    parts.append(found["summary"])
    parts.append(f"<!-- vibrant:claude-review {'problems' if findings else 'passed'} {commit} -->")
    return "\n\n".join(parts)


def main():
    pr = gh("pr", "view", sys.argv[1], "--json", "number,title,body,comments,baseRefName,headRefOid")
    commit = sys.argv[2] if len(sys.argv) > 2 else pr["headRefOid"]
    repo = gh("repo", "view", "--json", "nameWithOwner")["nameWithOwner"]
    with tempfile.TemporaryDirectory() as folder:
        gather(Path(folder), pr, commit)
        found = review(folder)
    print(comment(found, repo, commit))


if __name__ == "__main__":
    main()
