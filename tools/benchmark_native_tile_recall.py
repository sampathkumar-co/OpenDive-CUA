"""Measure native-scale candidate recall without sending screenshots or target hints."""
import argparse
import hashlib
import io
import json
from pathlib import Path

from PIL import Image

from benchmark_bound_grounding import encode_observation, extents, inventory, overlap
from benchmark_live_candidate_replay import PUBLIC_CASES


def starts(length, size, overlap_pixels):
    if length <= size:
        return [0]
    return sorted({*range(0, length-size, size-overlap_pixels), length-size})


def native_inventory(binary, image):
    tile_width, tile_height, padding = 512, 384, 64
    width, height = image.size
    found = set()
    tiles = 0
    errors = 0
    for y in starts(height, tile_height, padding):
        for x in starts(width, tile_width, padding):
            tile = image.crop((x, y, min(width, x+tile_width), min(height, y+tile_height)))
            tiles += 1
            png = encode_observation(tile)
            if len(png) > 320_000:
                errors += 1
                continue
            observed = inventory(binary, png, tile.size)
            for item in observed["candidates"]:
                left, top, right, bottom = extents(item["region"])
                found.add((x+left, y+top, x+right, y+bottom))
    return sorted(found), tiles, errors


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("pilot_directory", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    source = args.pilot_directory / "hosted-data"
    manifest = json.loads((source/"manifest.json").read_text(encoding="utf-8-sig"))
    cases = {item["id"]: item for item in manifest["cases"]}
    with args.output.open("x", encoding="utf-8", newline="\n") as report:
        for identifier in PUBLIC_CASES:
            item = cases[identifier]
            data = (source/item["image_file"]).read_bytes()
            if hashlib.sha256(data).hexdigest() != item["sha256"]:
                raise ValueError("Public screenshot checksum mismatch")
            image = Image.open(io.BytesIO(data)).convert("RGB")
            if list(image.size) != item["img_size"]:
                raise ValueError("Public screenshot dimensions differ from the manifest")
            candidates, tiles, errors = native_inventory(args.binary, image)
            reference = item["bbox"]
            best_iou = max((overlap(reference, box) for box in candidates), default=0)
            row = {"case": identifier, "target_type": item["ui_type"], "size": image.size,
                   "source_sha256": item["sha256"], "target_box": reference,
                   "tiles": tiles, "over_budget_tiles": errors, "best_iou": best_iou,
                   "candidates": candidates, "network_calls": 0}
            report.write(json.dumps(row) + "\n")
            report.flush()
            print(identifier, "tiles", tiles, "over budget", errors, "candidates", len(candidates), "IoU", best_iou, flush=True)


if __name__ == "__main__":
    main()
