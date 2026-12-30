# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali
"""Verify committed site artwork, or render it explicitly for artist updates."""
from __future__ import annotations

import hashlib
import io
import json

from PIL import Image

from common import ROOT, read_bytes
from social_manifest import file_record

ARTWORK_DIR = "tools/website/static"
MANIFEST = ARTWORK_DIR + "/artwork.json"
SIZES = {
    "apple-touch-icon.png": (180, 180),
    "assets/icon-192.png": (192, 192),
    "assets/icon-512.png": (512, 512),
    "assets/og/scene.dark.png": (1200, 630),
    "assets/og/scene.light.png": (1200, 630),
    "favicon-32.png": (32, 32),
    "favicon.ico": (32, 32),
}
ART_SOURCES = (
    "tools/website/og.py",
    "tools/website/assets.py",
    "tools/website/fonts/jetbrains-mono-400.woff2",
    "tools/website/fonts/jetbrains-mono-500.woff2",
)


class ArtworkStale(ValueError):
    def __init__(self, reason: str) -> None:
        super().__init__(f"site artwork stale: run tools/website/site_artwork.py ({reason})")


def input_digests(scene: dict) -> dict[str, str]:
    geometry = json.dumps(scene, sort_keys=True, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
    return {"scene_geometry": hashlib.sha256(geometry).hexdigest(),
            **{name: hashlib.sha256(read_bytes(name)).hexdigest() for name in ART_SOURCES}}


def validate_image(name: str, data: bytes) -> None:
    image_format = "ICO" if name.endswith(".ico") else "PNG"
    with Image.open(io.BytesIO(data), formats=(image_format,)) as image:
        if image.size != SIZES[name]:
            raise ArtworkStale(f"{name}: expected {image_format} dimensions {SIZES[name]}, found {image.size}")
        if image_format == "ICO":
            if image.info.get("sizes") != {(16, 16), (32, 32)}:
                raise ArtworkStale(f"{name}: expected 16px and 32px ICO images")
            image.ico.getimage((16, 16)).load()
        image.load()


def load_artwork(scene: dict) -> dict[str, bytes]:
    """Validate committed inputs and output bytes without running a renderer."""
    try:
        manifest = json.loads(read_bytes(MANIFEST))
        if not isinstance(manifest, dict) or set(manifest) != {"inputs", "files"}:
            raise ArtworkStale("manifest needs inputs and files")
        if manifest["inputs"] != input_digests(scene):
            raise ArtworkStale("renderer, font or scene input digest differs")
        records = manifest["files"]
        if not isinstance(records, dict) or set(records) != set(SIZES):
            raise ArtworkStale("manifest must cover each site artwork file exactly")
        result = {}
        for name in SIZES:
            data = read_bytes(f"{ARTWORK_DIR}/{name}")
            if records[name] != file_record(name, data):
                raise ArtworkStale(f"{name}: file sha256 or byte size differs")
            validate_image(name, data)
            result["/" + name] = data
        return result
    except (OSError, SyntaxError, ValueError) as error:
        if isinstance(error, ArtworkStale):
            raise
        raise ArtworkStale(f"cannot read or decode the manifest artwork: {error}") from error


def regenerate() -> None:
    from assets import favicon_ico
    from og import scene_geometry, site_images

    scene = scene_geometry()
    files = {path.lstrip("/"): data for path, data in site_images(scene).items()}
    files["favicon.ico"] = favicon_ico(files["favicon-32.png"])
    if files.keys() != SIZES.keys():
        raise ArtworkStale("renderer output does not match the site artwork file list")
    inputs = input_digests(scene)
    for name in SIZES:
        validate_image(name, files[name])
    for name, data in files.items():
        path = ROOT / ARTWORK_DIR / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
    manifest = {"inputs": inputs, "files": {name: file_record(name, data) for name, data in files.items()}}
    (ROOT / MANIFEST).write_text(json.dumps(manifest, indent=1, sort_keys=True) + "\n", encoding="utf-8")
    print(f"site artwork: wrote {len(files)} images and {MANIFEST}")


if __name__ == "__main__":
    regenerate()
