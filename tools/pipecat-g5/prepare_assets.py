"""Explicit prefetch, separate from live microphone access."""
import argparse
import hashlib
import json
from pathlib import Path
import urllib.request
from huggingface_hub import snapshot_download

def sha(p):
    h=hashlib.sha256()
    with p.open('rb') as f:
        for block in iter(lambda:f.read(1024*1024),b''): h.update(block)
    return h.hexdigest()
def main():
    p=argparse.ArgumentParser();p.add_argument('assets',type=Path);p.add_argument('manifest',type=Path);a=p.parse_args()
    a.assets.mkdir(parents=True,exist_ok=False)
    # Record the precise resolved Hugging Face snapshot before any inference.
    snapshot=Path(snapshot_download(repo_id='Systran/faster-whisper-base.en',
        allow_patterns=['model.bin','config.json','tokenizer.json','vocabulary.*','preprocessor_config.json']))
    import shutil
    shutil.copytree(snapshot,a.assets/'whisper',symlinks=False)
    root='https://github.com/thewh1teagle/kokoro-onnx/releases/download/model-files-v1.0/'
    for name in ('kokoro-v1.0.onnx','voices-v1.0.bin'):
        with urllib.request.urlopen(root+name,timeout=180) as response,(a.assets/name).open('xb') as out:
            shutil.copyfileobj(response,out)
    files={str(f.relative_to(a.assets)):dict(bytes=f.stat().st_size,sha256=sha(f)) for f in sorted(a.assets.rglob('*')) if f.is_file()}
    a.manifest.write_text(json.dumps(dict(whisper_repo='Systran/faster-whisper-base.en',whisper_snapshot=snapshot.name,kokoro_release='model-files-v1.0',files=files),indent=2))
if __name__=='__main__':main()
