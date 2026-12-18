#!/usr/bin/env python3
"""Makes a published example book from a booklet made by `story book`.

One-off, for the two books in examples/. Takes each picture out of the booklet,
makes it a JPEG at most 1200 pixels wide and about 150 KB with `sips` (macOS),
then removes every metadata segment, so that nothing but the pixels is kept.
The words come from the booklet's own text, or, for a booklet made without
words, from the story's text file, cut at its [1], [2]... marks.

    python3 scripts/extract_example.py BOOKLET.html examples/NAME \
        --title "A title" --about "One paragraph." [--text STORY.txt]

Writes examples/NAME/book.toml and examples/NAME/NN.jpg. Needs only Python's
standard library and `sips`.
"""

import argparse
import base64
import html
import os
import re
import subprocess
import sys
import tempfile

WIDTH = 1200
TARGET = 150_000
QUALITIES = [72, 66, 60, 55, 50, 45]


def pictures(booklet):
    found = re.findall(
        r'<img alt="Picture (\d+)" src="data:image/[a-z+]+;base64,([A-Za-z0-9+/=]+)"', booklet
    )
    numbers = [int(n) for n, _ in found]
    if numbers != list(range(1, len(numbers) + 1)):
        sys.exit(f"pictures are not numbered 1 to {len(numbers)}: {numbers}")
    return [base64.b64decode(data) for _, data in found]


def words_from_booklet(booklet):
    """The words of each picture, back in the marks that `domain::words` reads."""
    sections = re.findall(r"<section class=\"(?:told|alone)\">(.*?)</section>", booklet, re.S)
    texts = []
    for section in sections:
        div = re.search(r'<div class="words">(.*?)</div>', section, re.S)
        texts.append(marks(div.group(1)) if div else "")
    return texts


def marks(fragment):
    blocks = []
    for kind, inner in re.findall(r"<(p|blockquote)>(.*?)</\1>", fragment, re.S):
        inner = re.sub(r"</?em>", "*", inner)
        if kind == "p":
            blocks.append(html.unescape(inner.replace("<br>", "\n")))
        else:
            lines = html.unescape(inner).split("<br>")
            blocks.append("\n".join("> " + line for line in lines))
    if re.search(r"<(?!/?(p|em|blockquote|br)\b)", fragment):
        sys.exit(f"unexpected markup in: {fragment[:200]}")
    return "\n\n".join(blocks)


def words_from_text(path):
    text = open(path, encoding="utf-8").read()
    parts = re.split(r"^\[(\d+)\]\s*$", text, flags=re.M)
    numbers = [int(n) for n in parts[1::2]]
    if numbers != list(range(1, len(numbers) + 1)):
        sys.exit(f"parts are not numbered 1 to {len(numbers)}: {numbers}")
    return [part.strip() for part in parts[2::2]]


def small_jpeg(original, scratch):
    source = os.path.join(scratch, "in")
    with open(source, "wb") as f:
        f.write(original)
    for quality in QUALITIES:
        out = os.path.join(scratch, f"out-{quality}.jpg")
        subprocess.run(
            ["sips", "-s", "format", "jpeg", "-s", "formatOptions", str(quality),
             "--resampleWidth", str(WIDTH), source, "--out", out],
            check=True, capture_output=True,
        )
        data = without_metadata(open(out, "rb").read())
        if len(data) <= TARGET:
            break
    return data


def without_metadata(jpeg):
    """Keeps the image data and drops every APPn segment but the JFIF one, and
    every comment: no EXIF, no XMP, no ICC profile, no content credentials."""
    if jpeg[:2] != b"\xff\xd8":
        sys.exit("not a JPEG")
    out, i = bytearray(jpeg[:2]), 2
    while i < len(jpeg):
        if jpeg[i] != 0xFF:
            sys.exit("broken JPEG")
        marker = jpeg[i + 1]
        if marker == 0xDA:  # start of scan: the rest is image data
            out += jpeg[i:]
            break
        length = int.from_bytes(jpeg[i + 2 : i + 4], "big")
        segment = jpeg[i : i + 2 + length]
        is_app = 0xE0 <= marker <= 0xEF
        keep = (not is_app and marker != 0xFE) or (marker == 0xE0 and segment[4:9] == b"JFIF\0")
        if keep:
            out += segment
        i += 2 + length
    return bytes(out)


def toml_text(text):
    return '"""\n' + text.replace("\\", "\\\\").replace('"""', '\\"""') + '"""'


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("booklet")
    parser.add_argument("out")
    parser.add_argument("--title", required=True)
    parser.add_argument("--about", required=True)
    parser.add_argument("--text")
    args = parser.parse_args()

    booklet = open(args.booklet, encoding="utf-8").read()
    images = pictures(booklet)
    texts = words_from_text(args.text) if args.text else words_from_booklet(booklet)
    if len(texts) != len(images):
        sys.exit(f"{len(images)} pictures but {len(texts)} texts")

    os.makedirs(args.out, exist_ok=True)
    lines = [
        "# Made by scripts/extract_example.py. Each page is one picture and the",
        "# words read while it is shown.",
        'title = "' + args.title.replace("\\", "\\\\").replace('"', '\\"') + '"',
        f"about = {toml_text(args.about)}",
    ]
    with tempfile.TemporaryDirectory() as scratch:
        for number, (image, text) in enumerate(zip(images, texts), start=1):
            name = f"{number:02}.jpg"
            with open(os.path.join(args.out, name), "wb") as f:
                f.write(small_jpeg(image, scratch))
            lines += ["", "[[pages]]", f'picture = "{name}"', f"text = {toml_text(text)}"]
    with open(os.path.join(args.out, "book.toml"), "w", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")
    print(f"{args.out}: {len(images)} pictures")


if __name__ == "__main__":
    main()
