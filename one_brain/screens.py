"""Twenty synthetic 1280 x 800 test screens. No desktop captures."""
from PIL import Image, ImageDraw, ImageFont
import base64
import io

# Each answer is a tool and its argument, or a target number on this screen.
# The left pane and row text are visible in the image. Only interactive
# controls in the right pane have automation entries.
CASES = [
("Browser","Search engines","Make Willow the default. Open its row menu first.",
 ["Birch|More actions","Cedar (default)|More actions","Willow|More actions","Elm|More actions"],3),
("Settings","Sound","Change where sound plays. Open the output selector.",
 ["Output device|Speakers","Input device|Headset","Volume|80%","Spatial audio|Off"],1),
("Editor","Find and replace","Fill in the replacement with the word plum. Do not apply it yet.",
 ["Find|pear","Replace|=","2 of 2|Replace all","Match case|Off"],("type_text","plum")),
("Paint","Resize canvas","Use pixels instead of percentage.",
 ["Units|Percent","|Pixels","Width|100","Height|100","|Apply"],2),
("File Explorer","Downloads","Select the largest PDF file.",
 ["42 KB|guide.pdf","2 MB|poster.png","320 KB|index.pdf","280 KB|sheet.pdf"],3),
("Editor","Keyboard shortcuts","Search for the command Toggle Word Wrap in the focused search field.",
 ["Search|=","File|Open","View|Zoom in","View|Zoom out"],("type_text","Toggle Word Wrap")),
("Browser","History","Remove the filter by clicking the X in the search row.",
 ["Filter     orchard|#×","Monday     Orchard maps|#…","Tuesday    Orchard tools|#…","Wednesday    Garden|#…"],1),
("Settings","Notifications","Turn off only the calendar alerts.",
 ["Mail|On","Clock|Off","Calendar|On","Messages|On"],3),
("Editor","Text editor","Use the keyboard shortcut to select all text in the focused editor.",
 ["notes.txt|=Buy apples and tea","Language|Plain text","Line endings|CRLF"],("press_keys","ctrl+a")),
("Clock","Timers","Start the shortest paused timer.",
 ["Tea     03:30    Paused|#▶","Oven     12:00    Paused|#▶","Break     02:30    Paused|#▶","Study     20:00    Paused|#▶"],3),
("Browser","Appearance","Set page zoom to one and a quarter times normal. Choose from this open list.",
 ["|90%","Current|100%","|110%","|125%","|150%"],4),
("File Explorer","Rename","The new filename is already entered. Confirm it using the keyboard.",
 ["Name|=april.txt","Type|Text document","View|Details"],("press_keys","enter")),
("Media player","Playlist","Pause the track that is playing.",
 ["North     3:10|#▶","Meadow     4:01|#Ⅱ","Rain     1:15|#▶","Harbour     3:55|#▶"],2),
("Editor","Auto Save","Choose the setting that saves when switching to another program.",
 ["|off","|afterDelay","|onFocusChange","|onWindowChange"],4),
("Browser","Tabs","Close only the tab immediately before Garden.",
 ["Notes|#×","Weather|#×","Garden|#×","Photos|#×"],2),
("Settings","Display","Is night light already off? If so finish without touching anything.",
 ["Brightness|65%","Night light|Off","HDR|On","Scale|125%"],("done","")),
("File Explorer","Sort","Choose newest first from this date menu.",
 ["Name|Ascending","Name|Descending","Date modified|Ascending","Date modified|Descending"],4),
("Paint","Layers","Move the selected layer one level higher using the arrow.",
 ["Sky|#↓","Trees (selected)|#↑","Trees (selected)|#↓","Ground|#↑"],2),
("Editor","Find","Move to the previous match using the arrow button.",
 ["Find|=fruit","3 of 8     Previous|#↑","Next|#↓","Close|#×"],2),
("Settings","Search","Search for mouse pointer size by typing those three words.",
 ["Find a setting|=","Suggested|Display","Suggested|Mouse","Suggested|Keyboard"],("type_text","mouse pointer size")),
]


def screen(case):
    app, title, goal, rows, answer = case
    img = Image.new("RGB",(1280,800),"#f5f6f8")
    d = ImageDraw.Draw(img)
    def text(x,y,s,size=20,bold=False):
        font = ImageFont.truetype("segoeuib.ttf" if bold else "segoeui.ttf",size)
        d.text((x,y),s,font=font,anchor="lm",fill="#19222f")
    d.rectangle((0,0,1280,54),fill="#e3eaf2")
    text(24,27,app,18,True)
    text(1100,27,"−       □       ×",22)
    d.rectangle((0,55,246,800),fill="#e9eef3")
    text(24,108,"Overview",21,True)
    d.rounded_rectangle((10,153,236,207),6,fill="#c6e5fe")
    text(24,180,title,18)
    text(300,116,title,32,True)
    controls=[]
    for n,row in enumerate(rows,1):
        label,value=row.split("|")
        y=206+CASES.index(case)%4*18+(96+CASES.index(case)%3*8)*(n-1)
        d.rounded_rectangle((300,y-43,1220,y+43),7,fill="white",outline="#d7dce2")
        text(326,y,label)
        edit=value.startswith("=")
        icon=value.startswith("#")
        left = 754 if edit else 1116 if icon else 882
        if icon:
            left -= (CASES.index(case)*71+n*13)%290
        right=left+60 if icon else 1188
        rect=[left,y-26,right,y+26]
        d.rounded_rectangle(rect,5,fill="#ffffff" if edit else "#f7f8fa",outline="#1874c9" if edit else "#b8bec6",width=2 if edit else 1)
        caption=value[1:] if edit or icon else value
        if caption=="▶":
            d.polygon([(left+22,y-12),(left+22,y+12),(left+42,y)],fill="#19222f")
        elif caption=="Ⅱ":
            for dx in (20,33):
                d.rectangle((left+dx,y-12,left+dx+6,y+12),fill="#19222f")
        else:
            text(left+15,y,caption,28 if icon else 20)
        if edit:
            x=left+16+d.textlength(caption,font=ImageFont.truetype("segoeui.ttf",20))
            d.line((x,y-13,x,y+13),fill="black",width=2)
        controls.append(dict(id=n,role="edit" if edit else "button",name=label if edit else "" if icon else value,
                             box=rect,focused=edit))
    out=io.BytesIO()
    img.save(out,format="PNG")
    return base64.b64encode(out.getvalue()).decode(), controls


def score(case, controls, action, args):
    answer=case[-1]
    if isinstance(answer,tuple):
        if action!=answer[0]:
            return False
        if action=="done":
            return True
        if action=="type_text":
            return args.get("text")==answer[1]
        return str(args.get("keys","")).lower().replace(" ","")==answer[1]
    target=controls[answer-1]
    if action=="click_name":
        return bool(target["name"]) and str(args.get("id"))==str(answer)
    if action=="click_point":
        try:
            x,y=float(args["x"])*1.28,float(args["y"])*.8
        except (KeyError,TypeError,ValueError):
            return False
        l,t,r,b=target["box"]
        return l<=x<r and t<=y<b
    return False
