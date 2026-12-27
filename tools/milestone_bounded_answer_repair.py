"""Check a bounded answer repair against public development passages on Kaggle."""
import json
from time import perf_counter

import kaggle_benchmarks as kbench


CASES = [
    {
        "id": "dew-point",
        "instruction": "Define dew point and describe what can happen when air reaches it.",
        "previous": "The dew point is the saturation temperature. Below it water vapor can condense.",
        "passage": "Dew point is the temperature at which air is saturated at its current pressure. "
                   "At that threshold condensation can begin on a suitable surface.",
    },
    {
        "id": "weekday-returns",
        "instruction": "State when weekday returns switch to the overnight slot and anything it excludes.",
        "previous": "The return slot opens at 18:00 on weekdays.",
        "passage": "On weekdays the overnight slot opens at 18:00. Return borrowed equipment at the counter. "
                   "The slot is for books only.",
    },
    {
        "id": "missing-inlet-rule",
        "instruction": "State how an inlet-sensor reading of exactly 40 units is classified.",
        "previous": "A reading above 40 units sends an alert.",
        "passage": "The outlet sensor sounds an alert above 40 units. No inlet rules are specified in this excerpt.",
    },
]
PROMPT = (
    "The independent review did not verify the prior answer against the complete instruction. "
    "Use only the approved source passage. Correct omissions without inventing an unsupported condition. "
    'Return one JSON object {"decision":"revised","answer":"your answer"} or '
    '{"decision":"insufficient","answer":null} if the passage cannot meet the full request.'
)


@kbench.task(name="opendive-bounded-answer-repair")
def evaluate(llm):
    accepted=0
    for case in CASES:
        began=perf_counter()
        row={"case":case["id"]}
        try:
            with kbench.chats.new(case["id"]) as chat:
                raw=llm.prompt(PROMPT+"\n\n"+json.dumps(case,ensure_ascii=True))
                row["raw"]=raw
                for message in chat.messages:
                    if message.sender.role=="assistant" and message.usage:
                        for name in ("input_tokens","output_tokens","input_tokens_cost_nanodollars",
                                     "output_tokens_cost_nanodollars"):
                            row[name]=getattr(message.usage,name,None)
            proposal=json.loads(raw)
            row["strict"]=set(proposal)=={"decision","answer"} and (
                (proposal["decision"]=="revised" and isinstance(proposal["answer"],str)) or
                (proposal["decision"]=="insufficient" and proposal["answer"] is None))
            accepted+=int(row["strict"])
        except Exception as error:
            row.update(strict=False,error=type(error).__name__)
        row["elapsed_ms"]=(perf_counter()-began)*1000
        print("OPENDIVE_REPAIR "+json.dumps(row,ensure_ascii=True),flush=True)
    # This return measures format only. An independent human reviews answer content.
    return accepted/len(CASES)


evaluate.run(kbench.llm)
