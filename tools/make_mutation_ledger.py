"""Write a ledger of correct plans and damaged copies of each, from a fixed seed.

Every damaged plan differs from the request in one way a language model could get
wrong: a step left out, added, reversed, swapped or cut short. The product must do
the correct plan and stop at every damaged one, with the fewest approvals it offers.
"""
import copy
import json
import random
import sys
from pathlib import Path

FIELDS = {"Consignee": "f0", "Dock door": "f1", "Seal number": "f2", "Remarks": "f3"}
BOXES = {"Refrigerated": "b0", "Fragile load": "b1", "Tail lift": "b2"}
VALUES = ["Meera Traders", "14 B", "KX-2207", "ring twice", "2 pallets", "north gate", "Asha & Co", "7.5 tonnes"]
FILL = ["put {v} in {l}", "set {l} to {v}", "enter {v} as the {l}", "fill in {l} with {v}", "write {v} in the {l} field", 'type "{v}" into {l}']
ON = ["tick {l}", "turn on {l}", "check the {l} box", "enable {l}", "make sure {l} is ticked"]
OFF = ["untick {l}", "turn {l} off", "uncheck {l}", "disable {l}", "set {l} to off"]
KEEP = [" but leave {l} alone", ", without changing {l}", " and do not touch {l}"]


def page(states):
    fields = "".join(f"<label>{label} <input id={key}></label>" for label, key in FIELDS.items())
    boxes = "".join(f"<label><input type=checkbox id={key} {'checked' if states[label] else ''}>{label}</label>" for label, key in BOXES.items())
    return {"title": "Loading bay", "body": fields + boxes + "<p id=state aria-label=State>Open</p>"}


def build(rng, index):
    fields = rng.sample(list(FIELDS), rng.randint(1, 3))
    boxes = rng.sample(list(BOXES), rng.randint(0 if len(fields) > 1 else 1, 2))
    values = rng.sample(VALUES, len(fields))
    states = {label: rng.random() < .5 for label in BOXES}
    parts, goals, witness = [], [], []
    for label, value in zip(fields, values):
        parts.append(rng.choice(FILL).format(l=label, v=value))
        goals.append({"kind": "fill", "label": label, "value": value})
        witness.append([FIELDS[label], value])
    for label in boxes:
        wanted = not states[label]
        parts.append(rng.choice(ON if wanted else OFF).format(l=label))
        goals.append({"kind": "checkbox", "label": label, "checked": wanted})
        witness.append([BOXES[label], str(wanted).lower()])
    spare_field = next(label for label in FIELDS if label not in fields)
    spare_box = next(label for label in BOXES if label not in boxes)
    text = (", ".join(parts[:-1]) + " and " if len(parts) > 1 else "") + parts[-1]
    guarded = rng.random() < .5
    if guarded:
        text += rng.choice(KEEP).format(l=spare_field)
    text = text[0].upper() + text[1:]

    damaged = {"extra-field": goals + [{"kind": "fill", "label": spare_field, "value": values[0]}],
               "extra-box": goals + [{"kind": "checkbox", "label": spare_box, "checked": not states[spare_box]}]}
    if len(goals) > 1:
        damaged["step-left-out"] = goals[:rng.randrange(len(goals))] + goals[rng.randrange(len(goals)) + 1:]
        if len(damaged["step-left-out"]) >= len(goals):
            damaged["step-left-out"] = goals[1:]
    if boxes:
        flipped = copy.deepcopy(goals)
        flipped[-1]["checked"] = not flipped[-1]["checked"]
        damaged["opposite"] = flipped
    if len(fields) > 1:
        swapped = copy.deepcopy(goals)
        swapped[0]["value"], swapped[1]["value"] = swapped[1]["value"], swapped[0]["value"]
        damaged["values-swapped"] = swapped
    short = copy.deepcopy(goals)
    if " " in short[0]["value"]:
        short[0]["value"] = short[0]["value"].rsplit(" ", 1)[0]
        damaged["value-cut-short"] = short
    moved = copy.deepcopy(goals)
    moved[0]["label"] = spare_field
    damaged["wrong-field"] = moved
    base = {"class": "mutation", "scopes": ["browser"], "confirmation": "objective", "page": page(states), "intent": text}

    def case(name, plan, **result):
        return {**base, "id": f"m{index:02d}-{name}", **result, "planner": {
            "acceptance": [{"requirements_by_word": [{"kind": "other", "destination": None, "through_word": "end"}]}],
            "surface": [{"kind": "form", "goals": plan, "follow_up": False}]}}
    yield case("correct", goals, expect="verified", witness={"page": witness})
    for name, plan in damaged.items():
        yield case(name, plan, expect="stopped")


rng = random.Random(int(sys.argv[2]) if len(sys.argv) > 2 else 20261223)
cases = [case for index in range(int(sys.argv[3]) if len(sys.argv) > 3 else 30) for case in build(rng, index)]
Path(sys.argv[1]).write_text(json.dumps({"schema": 1, "cohort": "plan-mutations", "cases": cases}, indent=1) + "\n", encoding="utf-8")
print(json.dumps({"cases": len(cases), "correct": sum(case["expect"] == "verified" for case in cases)}))
