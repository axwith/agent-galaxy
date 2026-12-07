"""request_id idempotency over MCP against the mock backend: second call with the same id must be skipped.

Usage: python scripts/mcp_request_id_check.py <agent-galaxy-mcp>
"""
import asyncio
import json
import os
import sys
import tempfile

from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client


async def main() -> None:
    rt = tempfile.mkdtemp(prefix="ag-mock-")
    env = {**os.environ, "AGENT_GALAXY_RUNTIME_DIR": rt}
    params = StdioServerParameters(command=sys.argv[1], args=["--allow-control", "--mock"], env=env)
    async with stdio_client(params) as (r, w):
        async with ClientSession(r, w) as s:
            await s.initialize()
            outs = []
            for rid in ("req-1", "req-1", "req-2"):
                res = await s.call_tool("android_act", {"action": "press_key", "key": "home", "request_id": rid})
                d = json.loads(res.content[0].text)
                outs.append((rid, d.get("ok"), d.get("skipped", False), d.get("error")))
                await asyncio.sleep(0.1)
            print(outs)
            mode = oct(os.stat(os.path.join(rt, "requests.json")).st_mode & 0o777)
            print("requests.json mode", mode, open(os.path.join(rt, "requests.json")).read())


asyncio.run(main())
