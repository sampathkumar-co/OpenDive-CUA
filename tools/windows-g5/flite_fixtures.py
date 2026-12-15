"""Local deterministic alternative speech sources for echo experiments."""
import subprocess
from pathlib import Path
from kws_bench import PHRASES
out = Path("flite-fixtures")
out.mkdir(exist_ok=True)
for k, voice in enumerate(("slt", "rms", "awb")):
    for i, phrase in enumerate(PHRASES):
        subprocess.run(["ffmpeg", "-loglevel", "error", "-y", "-f", "lavfi",
                        "-i", f"flite=text='{phrase}':voice={voice}", "-ar", "16000",
                        "-ac", "1", str(out / f"v{k}-p{i}.wav")], check=True)
