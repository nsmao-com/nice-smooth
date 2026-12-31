"""Refresh the offline index from Unicode Emoji 15.1 and CLDR 45. Not run by Cargo."""
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import json
import urllib.request

HERE = Path(__file__).resolve().parent
CLDR = "https://raw.githubusercontent.com/unicode-org/cldr-json/45.0.0/"
LOCALES = ["en"] + sorted(p.stem for p in (HERE.parent / "lang").glob("*.txt") if p.stem != "en")


def read(url):
    with urllib.request.urlopen(url, timeout=45) as response:
        return response.read().decode("utf-8")


def annotations(code):
    lang = {"zh-cn": "zh", "zh-tw": "zh-Hant"}.get(code, code)
    words = {}
    for package, field in [("annotations", "annotations"), ("annotations-derived", "annotationsDerived")]:
        url = f"{CLDR}cldr-json/cldr-{package}-full/{field}/{lang}/annotations.json"
        data = json.loads(read(url))[field]["annotations"]
        for glyph, value in data.items():
            name = value["tts"][0]
            tags = [word for word in value.get("default", []) if word != name]
            words[glyph.replace("\ufe0f", "")] = "|".join([name, *tags])
    return words


def main():
    license_text = read(CLDR + "LICENSE")
    listing = read("https://www.unicode.org/Public/emoji/15.1/emoji-test.txt")
    with ThreadPoolExecutor(max_workers=4) as pool:
        languages = list(pool.map(annotations, LOCALES))
    groups = []
    rows = [["group", "glyph", *LOCALES]]
    for line in listing.splitlines():
        if line.startswith("# group: "):
            group = line.removeprefix("# group: ")
            if group != "Component":
                groups.append(group)
        if "; fully-qualified" not in line or group == "Component":
            continue
        glyph = "".join(chr(int(v, 16)) for v in line.split(";")[0].split())
        # Keep one base form, not a row of near-identical skin-tone variants.
        if any(0x1F3FB <= ord(ch) <= 0x1F3FF for ch in glyph):
            continue
        key = glyph.replace("\ufe0f", "")
        words = [language.get(key, "") for language in languages]
        if not words[0]:
            words[0] = line.split("# ", 1)[1].split(" ", 2)[2]
        rows.append([str(len(groups) + 1), glyph, *(word or words[0] for word in words)])
    assert len(groups) == 9 and len(rows) > 1800
    assert all(not any(c in field for c in "\t\r\n") for row in rows for field in row)
    (HERE / "LICENSE").write_text(license_text, encoding="utf-8", newline="\n")
    (HERE / "catalog.tsv").write_text("".join("\t".join(row) + "\n" for row in rows), encoding="utf-8", newline="\n")
    print(len(rows) - 1, "emoji;", len(LOCALES), "languages;", groups)


if __name__ == "__main__":
    main()
