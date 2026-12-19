"""Generate the private full-frame and control-column benchmark."""
from pathlib import Path
import sys

sys.path.insert(0,str(Path(__file__).resolve().parents[1]/"g4_accuracy"))
from native_task import generate

if __name__=="__main__":
    source=generate(sys.argv[1],sys.argv[2])
    source=source.replace("opendive-g4-native-accuracy","opendive-g4-native-panels")
    source=source.replace("    for index,example in enumerate(EXAMPLES):",
                          "    for call in range(2*len(EXAMPLES)):\n        index,crop=divmod(call,2)\n        example=EXAMPLES[index]")
    crop='''
        offset=[0,0]
        if crop:
            image=Image.open(io.BytesIO(encoded))
            left=image.width*45//100
            offset=[left,0]
            image=image.crop((left,0,image.width,image.height))
            if rect is not None:
                assert rect[0]>=left
                rect=[rect[0]-left,rect[1],rect[2]-left,rect[3]]
            size=image.size
            buf=io.BytesIO()
            image.save(buf,format="PNG")
            encoded=buf.getvalue()
        row={"case":index,"crop":bool(crop),"crop_offset":offset,'''
    source=source.replace('        row={"case":index,',crop)
    source=source.replace('"native_color" if index<4 else "native_save_prompt"', 'example["layout"]')
    source=source.replace('str(index)) as chat','str(call)) as chat')
    compile(source,"native-panels","exec")
    Path(sys.argv[3]).write_text(source,encoding="utf8")
