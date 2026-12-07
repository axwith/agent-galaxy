"""Probe a local OpenAI-compatible Venus server: python3 scripts/probe_venus_server.py <png> "<instruction>" [url]"""
import base64
import json
import sys
import time
import urllib.request

png, instruction = sys.argv[1], sys.argv[2]
url = sys.argv[3] if len(sys.argv) > 3 else "http://127.0.0.1:8391/v1/chat/completions"
img = base64.b64encode(open(png, "rb").read()).decode()
prompt = ("Output the center point of the position corresponding to the following instruction: \n"
          f"{instruction}. \n\nThe output should just be the coordinates of a point, in the format [x,y].")
body = {"model": "mlx-community/UI-Venus-1.5-2B-6bit", "max_tokens": 48, "temperature": 0,
        "messages": [{"role": "user", "content": [
            {"type": "image_url", "image_url": {"url": "data:image/png;base64," + img}},
            {"type": "text", "text": prompt}]}]}
for _ in range(2):
    t = time.time()
    req = urllib.request.Request(url, json.dumps(body).encode(), {"Content-Type": "application/json"})
    d = json.load(urllib.request.urlopen(req, timeout=120))
    print(round(time.time() - t, 2), "s", d["choices"][0]["message"]["content"][:80])
