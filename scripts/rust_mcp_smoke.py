"""Spawn the Rust agent-galaxy-mcp over stdio: list tools, locate a target, and confirm the risk gate on act+find.

Usage: python scripts/rust_mcp_smoke.py <path to agent-galaxy-mcp> "<instruction>"
"""
import asyncio
import json
import os
import sys

from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client


async def main() -> None:
    params = StdioServerParameters(command=sys.argv[1], args=["--allow-control"], env={**os.environ})
    async with stdio_client(params) as (r, w):
        async with ClientSession(r, w) as s:
            await s.initialize()
            tools = [t.name for t in (await s.list_tools()).tools]
            print("tools:", len(tools), "locate" if "android_locate" in tools else "NO locate")
            res = await s.call_tool("android_locate", {"instruction": sys.argv[2]})
            d = json.loads(res.content[0].text)
            print("locate:", d.get("x"), d.get("y"), d.get("element"), d.get("ms"), "ms", d.get("error"))
            res = await s.call_tool("android_act", {"action": "tap", "find": "결제하기 버튼"})
            d = json.loads(res.content[0].text)
            print("act find risky:", d.get("error"), d.get("outcome"))


asyncio.run(main())
