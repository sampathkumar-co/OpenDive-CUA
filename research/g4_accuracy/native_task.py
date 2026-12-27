"""Generate a private benchmark task from owned-dialog captures."""
import json
import sys
from pathlib import Path


def generate(captures, source):
    rows = json.loads(Path(captures).read_text(encoding="utf8"))
    images = list(dict.fromkeys(row["png"] for row in rows))
    examples = [dict({k:v for k,v in row.items() if k!="png"},image_index=images.index(row["png"])) for row in rows]
    source=Path(source).read_text(encoding="utf8")
    a=source.index("CASES =")
    b=source.index("PROMPT =",a)
    source=source[:a]+f"IMAGES={images!r}\nEXAMPLES={examples!r}\n\n"+source[b:]
    a=source.index("    for index,")
    b=source.index("        try:",a)
    source=source[:a]+"""    for index,example in enumerate(EXAMPLES):
        start=time.perf_counter()
        query=example["query"]
        expected=example["expected"]
        rect=example["box"]
        size=example["size"]
        encoded=base64.b64decode(IMAGES[example["image_index"]],validate=True)
        row={"case":index,"layout":"native_color" if index<4 else "native_save_prompt",
             "size":size,"expected":expected,"box":rect,"query":query,
             "png_sha256":hashlib.sha256(encoded).hexdigest(),"calls":1}
"""+source[b:]
    source=source.replace("opendive-g4-accuracy","opendive-g4-native-accuracy").replace("expected,rect,image.size","expected,rect,size")
    compile(source,"native-accuracy","exec")
    return source


if __name__=="__main__":
    Path(sys.argv[3]).write_text(generate(sys.argv[1],sys.argv[2]),encoding="utf8")
