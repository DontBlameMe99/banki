#!/usr/bin/env python3
"""Warn when a code-changing PR description shows no before/after media.

`.github/workflows/pr-screenshots.yml` writes the PR's changed file list to a
text file and runs

    python3 .github/scripts/check_pr_screenshots.py <changed-files.txt>

with the PR body in `$PR_BODY`. The body counts as illustrated when it shows
or links at least one distinct image, GIF or video that GitHub actually
renders, so media inside comments, code spans, and fenced or indented code
blocks do not count, and the same source listed twice counts once. Missing
media warns on the log and comments on the pull request instead of failing,
because it is a review aid rather than a gate.

Exit codes:
    0  the PR changed no code (check skipped), or it showed or linked media
    2  the wrong number of command-line arguments
"""

import itertools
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

# The Markdown rules below are hard-won: change them only with matching
# before/after evidence, and keep their bodies byte for byte.
HTML_COMMENT = re.compile(r"<!--.*?-->", re.DOTALL)
CODE_SPAN = re.compile(r"(`+)(?!`).*?(?<!`)\1(?!`)", re.DOTALL)
FENCE = re.compile(r"(`{3,}|~{3,})(.*)")
BLOCKQUOTE = re.compile(r"^[ \t]*(?:>[ \t]?)+")
QUOTE_PREFIX = re.compile(r"^([ \t]*(?:>[ \t]?)+)")
LIST_ITEM = re.compile(r"^( *)(?:[-*+]|\d+[.)])[ \t]+")
MARKDOWN_IMAGE = re.compile(
    r"""!\[[^\]]*\]\(\s*(?:<([^>]+)>|([^\s)]+))(?:\s+(?:"[^"]*"|'[^']*'|\([^)]*\)))?\s*\)"""
)
HTML_IMAGE = re.compile(
    r"<img\b[^>]*?(?<![\w-])src\s*=\s*(?:\"([^\"]+)\"|'([^']+)|([^\s>]+))",
    re.IGNORECASE,
)
REFERENCE_IMAGE = re.compile(r"!\[([^\]]*)\]\[([^\]]*)\]")
SHORTCUT_IMAGE = re.compile(r"!\[([^\]]+)\](?![ \t]*\()(?![ \t]*\[)")
LINK_DEFINITION = re.compile(
    r"^[ \t]{0,3}\[([^\]]+)\]:\s*(?:<([^>]+)>|([^\s]+))"
    r"(?:[ \t]+(?:\"[^\"]*\"|'[^']*'|\([^)]*\)))?[ \t]*$",
    re.MULTILINE,
)
URL = re.compile(r"https?://[^\s<>()\[\]\"'`]+")
ATTACHMENT_URL = re.compile(
    r"https://(?:github\.com/user-attachments/assets/"
    r"|user-images\.githubusercontent\.com/)",
    re.IGNORECASE,
)


def first_group(match, skip=0):
    """Return the first non-empty capture group of `match`, after `skip` ones."""
    groups = match.groups()[skip:]
    return next((group for group in groups if group), "").strip()


def rendered_matches(pattern, body):
    """Yield image matches whose exclamation mark is not backslash-escaped."""
    for match in pattern.finditer(body):
        start = match.start()
        if body[start] != "!":
            yield match
            continue
        index = start - 1
        backslashes = 0
        while index >= 0 and body[index] == "\\":
            backslashes += 1
            index -= 1
        if backslashes % 2 == 0:
            yield match


def leading_spaces(text):
    """Width of `text`'s leading spaces; tabs are not counted here."""
    return len(text) - len(text.lstrip(" "))


class Fence:
    """An open fenced code block, tracked per CommonMark's fence rules."""

    def __init__(self):
        self.reset()

    @property
    def is_open(self):
        return bool(self.marker)

    def reset(self):
        self.marker = ""
        self.quote = ""
        self.indent = 0

    def opened(self, marker, quote, indent):
        self.marker = marker
        self.quote = quote
        self.indent = indent

    def interrupted(self, quote, marker_line):
        """True when the block cannot continue: the quote depth or indent fell."""
        return (
            quote.count(">") != self.quote.count(">")
            or leading_spaces(marker_line) < self.indent
        )

    def closed_by(self, marker):
        """True when `marker` closes this block: same character, long enough, bare."""
        return (
            marker is not None
            and marker.group(1)[0] == self.marker[0]
            and len(marker.group(1)) >= len(self.marker)
            and not marker.group(2).strip()
        )


def visible_lines(body):
    """Drop comments and code that GitHub does not render into the body."""
    body = HTML_COMMENT.sub("", body)
    fence = Fence()
    paragraph = False
    list_indent = None
    kept = []

    for line in body.splitlines():
        quote_match = QUOTE_PREFIX.match(line)
        quote = quote_match.group(1) if quote_match else ""
        content = BLOCKQUOTE.sub("", line)
        item = LIST_ITEM.match(content)
        marker_line = content[item.end():] if item else content
        marker = FENCE.match(marker_line.lstrip())

        if fence.is_open:
            if fence.interrupted(quote, marker_line):
                # The container ended first: reset and treat this line as
                # ordinary content, exactly as GitHub does.
                fence.reset()
                paragraph = False
                list_indent = None
            elif fence.closed_by(marker):
                fence.reset()
                paragraph = False
                list_indent = None
                continue
            else:
                continue

        if marker:
            fence.opened(marker.group(1), quote, leading_spaces(marker_line))
            paragraph = False
            list_indent = None
            continue
        if item:
            list_indent = item.end()
            paragraph = True
            kept.append(content)
            continue
        if not content.strip():
            paragraph = False
            list_indent = None
            kept.append(content)
            continue
        # One leading tab is worth four spaces, as CommonMark counts it.
        indent = 4 if content.startswith("\t") else leading_spaces(content)
        if list_indent is not None and indent >= list_indent + 4:
            continue
        if indent >= 4 and not paragraph and list_indent is None:
            continue
        kept.append(content)
        paragraph = True

    return CODE_SPAN.sub("", "\n".join(kept))


def normalized_label(label):
    """Fold a reference label the way Markdown does before matching it."""
    return " ".join(label.strip().lower().split())


def unique_sources(candidates):
    """Drop empty and repeated image sources, keeping first-seen order."""
    sources = []
    for candidate in candidates:
        source = candidate.strip()
        if source and source not in sources:
            sources.append(source)
    return sources


def link_definitions(body):
    """Map normalized reference labels to the URL they point at."""
    definitions = {}
    for match in LINK_DEFINITION.finditer(body):
        source = first_group(match, skip=1)
        if source:
            definitions.setdefault(normalized_label(match.group(1)), source)
    return definitions


def referenced_labels(body):
    """Yield the labels of `![alt][label]` and `![label]` images in order."""
    for match in rendered_matches(REFERENCE_IMAGE, body):
        yield match.group(2) or match.group(1)
    for match in rendered_matches(SHORTCUT_IMAGE, body):
        yield match.group(1)


def embedded_images(body):
    """Return the distinct image sources the PR description renders."""
    body = visible_lines(body)
    definitions = link_definitions(body)
    inline = (
        first_group(match)
        for pattern in (MARKDOWN_IMAGE, HTML_IMAGE)
        for match in rendered_matches(pattern, body)
    )
    referenced = (
        definitions.get(normalized_label(label), "")
        for label in referenced_labels(body)
    )
    return unique_sources(itertools.chain(inline, referenced))


def media_links(body):
    """Return the URLs in the description that point at media."""
    links = []
    for match in URL.finditer(visible_lines(body)):
        url = match.group(0).rstrip(".,;:!?")
        try:
            suffix = Path(urlparse(url).path).suffix.lower()
        except ValueError:
            continue
        if ATTACHMENT_URL.match(url) or suffix in MEDIA_SUFFIXES:
            links.append(url)
    return links


def showcase_media(body):
    """Return the distinct images, GIFs and videos the description shows."""
    return unique_sources(itertools.chain(embedded_images(body), media_links(body)))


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

    media = showcase_media(os.environ.get("PR_BODY", ""))
    if media:
        noun = "image, GIF or video" if len(media) == 1 else "images, GIFs or videos"
        print(f"Found {len(media)} {noun} in the PR description.")
        return 0

    report_missing_media(code_files)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
