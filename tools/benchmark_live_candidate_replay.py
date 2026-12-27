"""Evaluate host-bound Live on archived layouts or public Windows screenshots."""
import argparse
import hashlib
import io
import json
import math
import os
from pathlib import Path

from PIL import Image, ImageDraw

from benchmark_bound_grounding import encode_observation, extents, inventory, overlap, sha_image, strict_live
from benchmark_live_vision import BOXES, CASES, HEIGHT, WIDTH, render, score


def archived_diagnostic(directory):
    series = {}
    for filename in ("persistent.jsonl", "jpeg-persistent.jsonl", "jpeg-cold.jsonl", "candidates.jsonl"):
        rows = []
        for case, line in zip(CASES, (directory / filename).read_text(encoding="utf-8-sig").splitlines(), strict=True):
            row = json.loads(line)
            proposal = row.get("proposal")
            diagnostic = score(case, {**(proposal or {}), "frame": case[0]})
            box = proposal.get("box") if proposal else None
            rows.append({"case": case[0], "strict": row["correct"], "frame_match": row["frame_match"],
                         "raw_proposal": proposal, "post_send_ms": row.get("first_proposal_ms"),
                         "diagnostic_center": diagnostic["center_hit"],
                         "diagnostic_abstention": diagnostic["correct"] if case[-1] is None else None,
                         "outside_pixels": bool(box and (min(box) < 0 or box[2] > WIDTH or box[3] > HEIGHT)),
                         "spoken_transcript": row.get("output_transcript")})
        series[filename] = rows
    return series


PUBLIC_CASES = (
    "autocad_windows_17", "blender_windows_48", "eviews_windows_28",
    "fruitloops_windows_24", "illustrator_windows_11", "inventor_windows_60",
)


def archive_cases():
    for frame, heading, labels, query, target in CASES:
        image = Image.open(io.BytesIO(render(heading, "", labels)))
        expected = "target" if target is not None else "ambiguous" if frame == "f13" else "not_found"
        yield frame, query, image, expected, BOXES[target] if target is not None else None, {
            "source": "synthetic_archive_layout_without_frame_text",
            "discovery_reference_boxes": BOXES,
        }


def public_cases(directory):
    source = directory / "hosted-data"
    manifest = json.loads((source / "manifest.json").read_text(encoding="utf-8-sig"))
    entries = {item["id"]: item for item in manifest["cases"]}
    for ident in PUBLIC_CASES:
        item = entries[ident]
        data = (source / item["image_file"]).read_bytes()
        if hashlib.sha256(data).hexdigest() != item["sha256"]:
            raise ValueError("Public screenshot checksum mismatch")
        original = Image.open(io.BytesIO(data)).convert("RGB")
        w, h = original.size
        if [w, h] != item["img_size"]:
            raise ValueError("Public screenshot dimensions differ from the manifest")
        scale = min(1, math.sqrt(1920*1080/(w*h)))
        image = original.resize((max(1, int(w*scale)), max(1, int(h*scale))), Image.Resampling.LANCZOS)
        while len(encode_observation(image)) > 260_000:
            image = original.resize((max(1, int(image.width*.8)), max(1, int(image.height*.8))),
                                    Image.Resampling.LANCZOS)
        target = [coordinate*(image.height/h if index%2 else image.width/w)
                  for index, coordinate in enumerate(item["bbox"])]
        yield ident, item["instruction"], image, "target", target, {
            "source": "screenspot_pro_windows_pilot", "dataset_revision": manifest["revision"],
            "source_file_sha256": item["sha256"], "original_size": [w, h],
            "target_type": item["ui_type"], "application": item["application"],
        }


def annotate_candidates(image, candidates):
    image = image.copy()
    draw = ImageDraw.Draw(image)
    bounds = [extents(item["region"]) for item in candidates]
    labels = []
    named = []
    for item, (left, top, right, bottom) in zip(candidates, bounds, strict=True):
        draw.rectangle((left, top, right-1, bottom-1), outline="#facc54", width=1)
        label = item["id"]
        a, b, c, d = draw.textbbox((0, 0), label)
        width, height = c-a+4, d-b+4
        options = ((left, top-height), (right, top), (left, bottom), (left-width, top))
        for x, y in options:
            rect = (x, y, x+width, y+height)
            if x>=0 and y>=0 and rect[2]<=image.width and rect[3]<=image.height and not any(
                    overlap(rect, area)>0 for area in bounds + labels):
                labels.append(rect)
                named.append(item)
                draw.rectangle(rect, fill="#101010")
                draw.text((x+2-a,y+2-b), label, fill="white")
                break
    buffer = io.BytesIO()
    image.save(buffer,format="PNG",optimize=True)
    return buffer.getvalue(), named


def experiment(binary, key, output, public_pilot):
    cases = public_cases(public_pilot) if public_pilot else archive_cases()
    with output.open("x", encoding="utf-8", newline="\n") as handle:
        for identifier, query, image, expected, target_box, provenance in cases:
            png = encode_observation(image)
            detected = inventory(binary, png, image.size)
            candidates = detected["candidates"]
            boxes = [extents(item["region"]) for item in candidates]
            references = provenance.get("discovery_reference_boxes", [target_box] if target_box else [])
            eligible = [max((overlap(reference, box) for box in boxes), default=0) for reference in references]
            marked, named = annotate_candidates(image, candidates)
            if len(marked) > 327681:
                datum = {"strictly_bound": False, "rejection": "image_transfer_budget", "image_transmissions": 0}
            else:
                datum = strict_live(key, marked, f"Find {query}. Report only a "
                                    "uniquely matching marked candidate. If the visible target has no marker, "
                                    "report uncertain.", named)
            proposal = datum.get("proposal", {})
            iou = overlap(proposal["box"], target_box) if proposal.get("box") and target_box else None
            correct_status = datum["strictly_bound"] and proposal["status"] == expected
            correct = correct_status and (target_box is None or (iou is not None and iou >= .5))
            row = {"case": identifier, "query": query, **provenance, "source_digest": sha_image(png),
                   "inventory": detected, "discovery_reference_iou": eligible, "visible_marker_ids": [item["id"] for item in named],
                   "expected_status": expected, "target_box": target_box, "selected_iou": iou,
                   "correct": correct, "review_only": True, "live": datum}
            handle.write(json.dumps(row) + "\n")
            handle.flush()
            print(identifier, expected, len(candidates), len(named), proposal, correct, flush=True)
            if "429" in datum.get("error", "") or datum.get("provider_close_code") in (1008, 1013):
                break


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--confirmed-free-project", action="store_true", required=True)
    parser.add_argument("--public-pilot", type=Path, help="Directory of the prepared Windows ScreenSpot-Pro pilot")
    args = parser.parse_args()
    key = os.environ.get("GEMINI_API_KEY")
    if not key:
        parser.error("missing existing Gemini credential")
    historical = Path(__file__).resolve().parents[1] / "evidence" / "g45-live-multimodal-5b2158b"
    if args.public_pilot is None:
        audit = args.output.with_suffix(".historical-diagnostic.json")
        with audit.open("x", encoding="utf-8", newline="\n") as handle:
            json.dump(archived_diagnostic(historical), handle, indent=2)
            handle.write("\n")
    experiment(args.binary, key, args.output, args.public_pilot)


if __name__ == "__main__":
    main()
