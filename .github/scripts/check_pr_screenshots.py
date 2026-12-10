#!/usr/bin/env python3
"""Warn when a code-changing PR description shows no before/after media.

`.github/workflows/pr-screenshots.yml` writes the PR's changed file list to a
text file and runs

    python3 .github/scripts/check_pr_screenshots.py <changed-files.txt>

with the PR body in `$PR_BODY`. The body counts as illustrated when it embeds
an image or links a media file or a GitHub attachment, outside HTML comments,
code spans, and fenced code blocks. This is a warn-only review aid, so the
patterns stay simple: they cover the inline markdown, HTML, and bare links
GitHub uploads normally produce, and a miss only produces a warning comment,
never a failed check.

Exit codes:
    0  the PR changed no code (check skipped), or it showed or linked media
    2  the wrong number of command-line arguments
"""

import os
import re
import sys
from pathlib import Path
from urllib.parse import urlparse

# A link to a media file counts even when the description does not embed it,
# because GitHub renders attachment links as inline players.
MEDIA_SUFFIXES = {
    ".avif", ".gif", ".jpeg", ".jpg", ".m4v", ".mov", ".mp4", ".ogv",
    ".png", ".svg", ".webm", ".webp",
}

# A changed file counts as code when its suffix is below or its bare name is in
# CODE_NAMES. Everything else -- Markdown, TOML, JSON, images, the committed
# helper binary -- is documentation or data, and those PRs are exempt.
CODE_SUFFIXES = {
    ".c", ".cc", ".cpp", ".cs", ".css", ".go", ".h", ".hpp", ".html",
    ".java", ".js", ".jsx", ".kt", ".lua", ".luau", ".nix", ".php", ".py",
    ".rb", ".rs", ".scala", ".sh", ".sql", ".svelte", ".swift", ".ts",
    ".tsx", ".vue", ".yaml", ".yml", ".zig",
}
CODE_NAMES = {"Dockerfile", "Justfile", "Makefile"}

HTML_COMMENT = re.compile(r"<!--.*?-->", re.DOTALL)
CODE_SPAN = re.compile(r"(`+)(?!`).*?(?<!`)\1(?!`)", re.DOTALL)
FENCE_BLOCK = re.compile(
    r"^[ \t]{0,3}([`~])(\1{2,})[^\n]*\n.*?(?:^[ \t]{0,3}\1\2\1*[ \t]*$|\Z)",
    re.DOTALL | re.MULTILINE,
)
MARKDOWN_IMAGE = re.compile(r"!\[[^\]]*\]\(\s*(?:<([^>]+)>|([^\s)]+))")
HTML_IMAGE = re.compile(
    r"<img\b[^>]*?(?<![\w-])src\s*=\s*(?:\"([^\"]+)\"|'([^']+)|([^\s>]+))",
    re.IGNORECASE,
)
URL = re.compile(r"https?://[^\s<>()\[\]\"'`]+")
ATTACHMENT_URL = re.compile(
    r"https://(?:github\.com/user-attachments/assets/"
    r"|user-images\.githubusercontent\.com/)",
    re.IGNORECASE,
)


def has_media(body):
    """True when the description shows or links media GitHub renders."""
    body = HTML_COMMENT.sub("", body)
    body = FENCE_BLOCK.sub("", body)
    body = CODE_SPAN.sub("", body)
    if MARKDOWN_IMAGE.search(body) or HTML_IMAGE.search(body):
        return True
    for match in URL.finditer(body):
        url = match.group(0).rstrip(".,;:!?")
        try:
            suffix = Path(urlparse(url).path).suffix.lower()
        except ValueError:
            continue
        if ATTACHMENT_URL.match(url) or suffix in MEDIA_SUFFIXES:
            return True
    return False


def is_code_path(name):
    """True when a changed file is code, per CODE_SUFFIXES and CODE_NAMES."""
    path = Path(name)
    return path.suffix.lower() in CODE_SUFFIXES or path.name in CODE_NAMES


def changed_code_files(listing_path):
    """Return the code files listed in the changed-files file GitHub wrote."""
    text = Path(listing_path).read_text(encoding="utf-8")
    names = map(str.strip, text.splitlines())
    return [name for name in names if name and is_code_path(name)]


def report_missing_media(code_files):
    """Warn on the log and tell the workflow to comment on the pull request."""
    print("::warning::No before/after showcase found in the PR description.")
    print("There are no before/after images, GIFs or videos in this PR.")
    print("If there is any user-facing change, include them in the description.")
    print("Source files changed:")
    for name in code_files:
        print(f"  {name}")
    output = os.environ.get("GITHUB_OUTPUT")
    if output:
        with open(output, "a", encoding="utf-8") as stream:
            stream.write("missing=true\n")


def main(argv):
    if len(argv) != 2:
        print("usage: check_pr_screenshots.py <changed-files.txt>", file=sys.stderr)
        return 2

    code_files = changed_code_files(argv[1])
    if not code_files:
        print("No source files changed; screenshot check skipped.")
        return 0

    if has_media(os.environ.get("PR_BODY", "")):
        print("Found a showcase in the PR description.")
        return 0

    report_missing_media(code_files)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
