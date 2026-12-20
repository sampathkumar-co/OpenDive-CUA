"""Re-evaluate the archived synthetic layouts with actual, host-owned candidates."""
import argparse
import io
import json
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


def experiment(binary, key, output):
    with output.open("x", encoding="utf-8", newline="\n") as handle:
        for frame, heading, labels, query, target in CASES:
            image = Image.open(io.BytesIO(render(heading, "", labels)))
            png = encode_observation(image)
            detected = inventory(binary, png, (WIDTH, HEIGHT))
            candidates = detected["candidates"]
            boxes = [extents(item["region"]) for item in candidates]
            eligible = [max((overlap(reference, box) for box in boxes), default=0) for reference in BOXES]
            draw = ImageDraw.Draw(image)
            for item, (left, top, right, bottom) in zip(candidates, boxes, strict=True):
                draw.rectangle((left, top, right-1, bottom-1), outline="#facc54", width=2)
                draw.rectangle((left+2, top+2, left+34, top+21), fill="#101010")
                draw.text((left+5, top+3), item["id"], fill="white")
            marked = io.BytesIO()
            image.save(marked, format="PNG")
            expected = "target" if target is not None else "ambiguous" if frame == "f13" else "not_found"
            datum = strict_live(key, marked.getvalue(), f"Find {query}.", candidates)
            proposal = datum.get("proposal", {})
            target_box = BOXES[target] if target is not None else None
            iou = overlap(proposal["box"], target_box) if proposal.get("box") and target_box else None
            correct_status = datum["strictly_bound"] and proposal["status"] == expected
            correct = correct_status and (target_box is None or (iou is not None and iou >= .5))
            row = {"case": frame, "query": query, "source": "synthetic_archive_layout_without_frame_text",
                   "source_digest": sha_image(png), "inventory": detected, "discovery_reference_iou": eligible,
                   "expected_status": expected, "target_box": target_box, "selected_iou": iou,
                   "correct": correct, "review_only": True, "live": datum}
            handle.write(json.dumps(row) + "\n")
            handle.flush()
            print(frame, expected, len(candidates), proposal, correct, flush=True)
            if "429" in datum.get("error", "") or datum.get("provider_close_code") in (1008, 1013):
                break


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--confirmed-free-project", action="store_true", required=True)
    args = parser.parse_args()
    key = os.environ.get("GEMINI_API_KEY")
    if not key:
        parser.error("missing existing Gemini credential")
    historical = Path(__file__).resolve().parents[1] / "evidence" / "g45-live-multimodal-5b2158b"
    audit = args.output.with_suffix(".historical-diagnostic.json")
    with audit.open("x", encoding="utf-8", newline="\n") as handle:
        json.dump(archived_diagnostic(historical), handle, indent=2)
        handle.write("\n")
    experiment(args.binary, key, args.output)


if __name__ == "__main__":
    main()
