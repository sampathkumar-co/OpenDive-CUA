"""Generate a full-frame-only Kaggle task with the previous development inputs."""
import json
import argparse
from pathlib import Path
import sys

if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination",type=Path)
    parser.add_argument("captures",nargs="+",type=Path)
    modes=parser.add_mutually_exclusive_group()
    modes.add_argument("--dense",action="store_true")
    modes.add_argument("--probe",action="store_true")
    modes.add_argument("--stream-reference",action="store_true")
    modes.add_argument("--fresh-connection",action="store_true")
    parser.add_argument("--legacy-image-metadata",action="store_true")
    parser.add_argument("--clarify-abstention",action="store_true")
    args=parser.parse_args()
    destination=args.destination
    source=Path(__file__).with_name("api_context.py").read_text()
    if args.clarify_abstention:
        source=source.replace(
            "identity is a short description of that specific control. For any other status, point must be null.",
            "identity must always be a string. Describe the control for target. For other statuses, give a short reason in identity and set point to null. Do not add prose before or after the JSON object."
        )
    if args.probe:
        assert len(args.captures)==1
        rows=json.loads(args.captures[0].read_text())
        encoded=rows[0]["png"]
        template=Path(__file__).with_name("haiku_probe.py").read_text()
        probe=f"IMAGE={encoded!r}\n"+template.replace(
            'name="opendive-g4-haiku-proxy-probe"',f'name="{destination.stem}"')
        compile(probe,destination.name,"exec")
        destination.write_bytes(probe.encode())
        sys.exit()
    if args.dense or args.stream_reference or args.fresh_connection:
        assert len(args.captures)==1
        rows=json.loads(args.captures[0].read_text())
        images={r.pop("png") for r in rows}
        assert len(images)==1 and len(rows)==12
        shared=source[:source.index("CASES =")]+source[source.index("PROMPT ="):source.index("@kbench.task")]
        template=Path(__file__).with_name("haiku_dense_task.py").read_text()
        template=template.replace('name="opendive-g4-haiku-dense"',f'name="{destination.stem}"')
        if args.legacy_image_metadata:
            template=template.replace('from_base64(IMAGE,format="png")','from_base64(IMAGE)')
        dense=shared+f"IMAGE={images.pop()!r}\nEXAMPLES={rows!r}\nSTREAM_REFERENCE={args.stream_reference!r}\nFRESH_CONNECTION={args.fresh_connection!r}\n"+template
        compile(dense,destination.name,"exec")
        destination.write_bytes(dense.encode())
        sys.exit()
    originals=args.captures
    start=source.index("    for call in range")
    end=source.index("        try:",start)
    native=[]
    images=[]
    for dataset,path in zip(("native_dialogs","native_panels","native_dense"),originals,strict=False):
        for entry in json.loads(path.read_text()):
            row=dict(entry)
            png=row.pop("png")
            if png not in images:
                images.append(png)
            row.update(dataset=dataset,image_index=images.index(png))
            native.append(row)
    embedded=f"NATIVE_IMAGES={images!r}\nNATIVE_CASES={native!r}\n\n"
    loop="""    generated=[]
    for layout,scale,query,expected,target in CASES:
        image,boxes=render(layout,scale)
        buf=io.BytesIO()
        image.save(buf,format="PNG")
        generated.append((dict(dataset="generated",layout=layout,scale=scale,query=query,expected=expected,
                               box=boxes[target] if target is not None else None,size=image.size),buf.getvalue()))
    for example in NATIVE_CASES:
        row=dict(example)
        i=row.pop("image_index")
        generated.append((row,base64.b64decode(NATIVE_IMAGES[i],validate=True)))
    for call,(example,encoded) in enumerate(generated):
        start=time.perf_counter()
        size=example["size"]
        expected=example["expected"]
        rect=example["box"]
        query=example["query"]
        row=dict(example,case=call,crop=False,crop_offset=[0,0],calls=1,
                 png_sha256=hashlib.sha256(encoded).hexdigest())
"""
    source=source[:start]+loop+source[end:]
    source=source.replace("expected,rect,image.size","expected,rect,size")
    if not args.legacy_image_metadata:
        source=source.replace('base64.b64encode(encoded).decode("ascii"))',
                              'base64.b64encode(encoded).decode("ascii"),format="png")')
    source=source.replace('row.update(error=type(error).__name__,correct=False)',
                          'row.update(error=type(error).__name__,detail=str(error)[:500],correct=False)')
    source=source.replace('@kbench.task(name="opendive-g4-context-dev")',
                          embedded+f'@kbench.task(name="{destination.stem}")')
    compile(source,destination.name,"exec")
    destination.write_bytes(source.encode())
