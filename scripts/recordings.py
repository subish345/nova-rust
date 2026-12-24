"""Rebuild Nova's Musopen index from Commons metadata. No audio downloads."""
import json
import re
import time
from pathlib import Path
from urllib.parse import urlencode, urlparse
from urllib.request import Request, urlopen

ROOT = Path(__file__).resolve().parents[1]
SOURCES = ["Musopen Kickstarter Project", "Set Chopin Free"]
FEATURED = [155121287, 155173375, 155111447, 155111269, 155093445, 155111694,
            155174180, 155121280, 155118789, 155171954, 155091857, 155111770]


def pages(category):
    params = dict(format="json", action="query", generator="categorymembers",
                  gcmtitle="Category:" + category, gcmtype="file", gcmlimit=40,
                  prop="imageinfo|videoinfo", iiprop="extmetadata|mime",
                  viprop="derivatives|size")
    while True:
        request = Request("https://commons.wikimedia.org/w/api.php?" + urlencode(params),
                          headers={"User-Agent": "NovaMusic/0.3.1 (https://github.com/subish345/nova-rust)"})
        with urlopen(request, timeout=40) as response:
            result = json.load(response)
        yield from result["query"]["pages"].values()
        if "continue" not in result:
            break
        params.update(result["continue"])
        time.sleep(1)


def recording(page):
    info = page["imageinfo"][0]
    license_data = info["extmetadata"]
    if (info["mime"] != "audio/flac" or
            any(license_data.get(key, {}).get("value") != value for key, value in
                [("Copyrighted", "False"), ("License", "pd"), ("LicenseShortName", "Public domain")])):
        return
    media = page["videoinfo"][0]
    url = next((a["src"] for a in media["derivatives"] if a["type"] == "audio/mpeg"), "")
    link = urlparse(url)
    if (link.scheme != "https" or link.netloc != "upload.wikimedia.org" or
            not link.path.startswith("/wikipedia/commons/transcoded/") or
            not link.path.endswith(".flac.mp3") or link.query or link.fragment):
        return
    name = re.fullmatch(r"File:(.+?) - (.+) \(([^()]+)\)\.flac", page["title"])
    if not name:
        raise ValueError(page["title"])
    composer, work, player = name.groups()
    composer = composer.replace("Bach, J S", "J. S. Bach").replace("Rimsky Korsakov", "Rimsky-Korsakov")
    album, _, movement = work.partition(" - ")
    if not movement:
        album = "Set Chopin Free" if composer == "Chopin" else "Musopen Classics"
    title = work.replace(" - ", " · ")
    if composer == "Grieg" or composer == "Smetana":
        title = re.sub(r"^[IV]+\. ", "", movement) or work
    return dict(page=page["pageid"], title=title, artist=composer+" · "+player,
                album=album, duration=round(media["duration"]), src=url)


def write_index(rows):
    index = {track["page"]: track for row in rows if (track := recording(row))}
    ordered = [index.pop(key) for key in FEATURED]
    ordered.extend(sorted(index.values(), key=lambda track: (track["artist"], track["title"])))
    text = ",\n".join(json.dumps(item, ensure_ascii=False) for item in ordered)
    (ROOT / "apps/ui/recordings.json").write_text("[\n" + text + "\n]\n", encoding="utf-8")
    print(f"{len(ordered)} recordings indexed. Review sources before publishing.")


if __name__ == "__main__":
    write_index(row for category in SOURCES for row in pages(category))
