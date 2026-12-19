"""Join two pulse traces with DXGI display-update metadata on the QPC clock."""
import argparse
import json
from pathlib import Path


def correlate(wgc, producer, header, samples):
    edges = producer["edge_times_ns"]
    pulses = producer["pulses"]
    trials = wgc["pulse_trials"]
    if not (len(edges) == producer["expected_edges"] == 2 * len(pulses) == 2 * len(trials)
            and all(a < b for a, b in zip(edges, edges[1:]))):
        raise ValueError("incomplete or unordered producer trace")
    if not (header["qpc_hz"] > 0 and len(samples) == header["samples"] and samples
            and all(a["acquired_qpc"] <= b["acquired_qpc"] for a, b in zip(samples, samples[1:]))
            and all(0 <= sample["last_present_qpc"] <= sample["acquired_qpc"] for sample in samples)):
        raise ValueError("incomplete DXGI acquisition trace")
    # Use multiplication to compare integer values without floating-point rounding.
    frequency = header["qpc_hz"]
    displays = [
        (sample["last_present_qpc"] * 1_000_000_000, sample)
        for sample in samples if sample["last_present_qpc"] > 0
    ]
    if header.get("pixel_oracle_enabled", False):
        if any((mask := sample.get("mask")) is not None and
               (type(mask) is not int or mask < 0 or mask >= 1 << len(pulses) or
                mask.bit_count() > 1 or sample["last_present_qpc"] <= 0)
               for sample in samples):
            raise ValueError("invalid Desktop Duplication pixel mask")
    else:
        if any(sample.get("mask") is not None for sample in samples):
            raise ValueError("unexpected Desktop Duplication pixel mask")
    first = samples[0]["acquired_qpc"] * 1_000_000_000
    last = samples[-1]["acquired_qpc"] * 1_000_000_000
    pixel_updates = [(when, sample) for when, sample in displays
                     if sample.get("mask") is not None]
    results = []
    for index, (pulse, trial) in enumerate(zip(pulses, trials, strict=True)):
        if pulse["tile"] != trial["tile"]:
            raise ValueError("fixture tile sequence differs")
        start, stop = (value * frequency for value in edges[2 * index:2 * index + 2])
        updates = [sample for when, sample in displays if start <= when < stop]
        dark = [when for when, sample in pixel_updates if sample["mask"] & (1 << index)]
        wgc_edges = trial["observed_edges"]
        if dark:
            finding = ("desktop_output_contained_pulse_and_wgc_observed_tile_transition" if wgc_edges
                       else "desktop_output_contained_pulse_without_wgc_tile_edge")
        elif any(start <= when < stop for when, _ in pixel_updates):
            finding = "no_dark_pulse_in_sampled_output_frames"
        else:
            finding = "no_classifiable_pixel_sample_during_edge_interval"
        results.append({
            "tile": trial["tile"],
            "producer_periods": pulse["producer_periods"],
            "acquisitions_bracket_producer_interval": first <= start and stop <= last,
            "dxgi_output_updates_during_producer_interval": len(updates),
            "dxgi_coalesced_or_accumulated_updates": sum(
                sample["rectangles_coalesced"] or sample["accumulated_frames"] > 1
                for sample in updates
            ),
            "wgc_timestamps_in_original_producer_interval": trial.get("wgc_timestamps_in_producer_interval"),
            "wgc_observed_tile_edges": wgc_edges,
            "wgc_captured_tile_edge_offsets_us": trial.get("edge_offsets_from_start_us"),
            "dxgi_valid_pixel_samples_during_producer_interval": sum(
                start <= when < stop for when, _ in pixel_updates
            ),
            "dxgi_dark_samples_from_producer_edge_us": [
                (when - start) // (frequency * 1000) for when in dark
            ],
            "finding": finding,
        })
    return {"dxgi_metadata_proves_pulse_pixels_were_presented": False,
            "missing_in_both_paths_proves_no_presentation": False,
            "qualification": False, "pulse_trials": results}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("wgc_log", type=Path)
    parser.add_argument("dxgi_log", type=Path)
    args = parser.parse_args()
    rows = args.wgc_log.read_text(encoding="utf-8").splitlines()
    wgc = [json.loads(line.removeprefix("G4_FULLHD_DEVELOPMENT ")) for line in rows
           if line.startswith("G4_FULLHD_DEVELOPMENT ")]
    if len(wgc) != 1:
        parser.error("expected exactly one completed WGC trace")
    producer = json.loads(args.dxgi_log.with_suffix(".producer.json").read_text(encoding="utf-8"))
    header, *samples = map(json.loads, args.dxgi_log.read_text(encoding="utf-8").splitlines())
    print(json.dumps(correlate(wgc[0], producer, header, samples), indent=2))


if __name__ == "__main__":
    main()
