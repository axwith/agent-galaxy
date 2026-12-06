"""Spawn agent-android-mcp over stdio, list tools, observe, and confirm read-only tap is refused."""
import asyncio, json, os, sys
from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client

async def main():
    params = StdioServerParameters(command=sys.argv[1], args=[], env={**os.environ})
    async with stdio_client(params) as (r, w):
        async with ClientSession(r, w) as s:
            await s.initialize()
            tools = [t.name for t in (await s.list_tools()).tools]
            print("tools:", tools)
            res = await s.call_tool("android_observe", {"mode": "tree", "som": True})
            kinds = [c.type for c in res.content]
            print("observe content:", kinds, res.content[0].text.splitlines()[:4])
            res = await s.call_tool("android_tap", {"target": "@e1"})
            print("tap (read-only):", res.content[0].text[:160])
asyncio.run(main())
