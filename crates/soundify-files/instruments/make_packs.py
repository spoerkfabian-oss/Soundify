"""Makes the .pack files of the built-in instruments. Run it in this folder."""

import concurrent.futures
import re
import subprocess
import tempfile
import urllib.parse
from pathlib import Path

LIBRARY = (
    "https://raw.githubusercontent.com/sgossner/VCSL/"
    "dfcf4a4918771eee884b96ad4493de82ef84daf6/"
)
INSTRUMENTS = {
    "xylophone": "Idiophones/Struck Idiophones/Xylophone - Medium Mallets",
    "balafon": "Idiophones/Struck Idiophones/Balafon - Traditional Mallet",
    "darbuka": "Membranophones/Struck Membranophones/Darbuka",
}


def fetch(path: str) -> bytes:
    url = LIBRARY + urllib.parse.quote(path)
    return subprocess.run(["curl", "-sSfL", url], check=True, capture_output=True).stdout


def ogg(path: str) -> bytes:
    with tempfile.TemporaryDirectory() as folder:
        source, target = Path(folder, "a.wav"), Path(folder, "a.ogg")
        source.write_bytes(fetch(path))
        command = ["ffmpeg", "-v", "error", "-i", source, "-map_metadata", "-1", "-t", "6"]
        subprocess.run([*command, "-c:a", "libvorbis", "-q:a", "5", target], check=True)
        return target.read_bytes()


for name, source in INSTRUMENTS.items():
    folder = source.rsplit("/", 1)[0]
    text = fetch(source + ".sfz").decode().replace("\r", "")
    samples = sorted(set(re.findall(r"^sample=(.*)$", text, re.M)))
    with concurrent.futures.ThreadPoolExecutor(6) as pool:
        sounds = list(pool.map(lambda s: ogg(f"{folder}/{s}"), samples))
    files = {}
    for number, (sample, sound) in enumerate(zip(samples, sounds)):
        files[f"{number}.ogg"] = sound
        text = text.replace(f"sample={sample}\n", f"sample={number}.ogg\n")
    files["instrument.sfz"] = text.encode()
    with open(f"{name}.pack", "wb") as pack:
        for file, content in files.items():
            pack.write(f"{len(content)} {file}\n".encode() + content)
    print(name, sum(map(len, files.values())))
