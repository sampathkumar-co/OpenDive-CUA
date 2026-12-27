"""RGB Sub scanline encoding shared by local visual review experiments."""
from PIL import Image, ImageChops


def rgb_sub_rows(image):
    rgb=image.convert("RGB")
    width,height=rgb.size
    previous=Image.new("RGB",rgb.size)
    if width>1:
        previous.paste(rgb.crop((0,0,width-1,height)),(1,0))
    residual=ImageChops.subtract_modulo(rgb,previous).tobytes()
    stride=3*width
    return b"".join(b"\x01"+residual[pos:pos+stride] for pos in range(0,len(residual),stride))
