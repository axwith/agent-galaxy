"""Warm-process latency: one long-lived agent-galaxy-mcp, repeated read/observe/act/locate calls.

Usage: python scripts/bench_mcp_warm.py <agent-galaxy-mcp>
"""
import asyncio
import os
import statistics
import sys
import time

from mcp import ClientSession, StdioServerParameters
from mcp.client.stdio import stdio_client

CALLS = [
    ("android_status", {}),
    ("android_read", {}),
    ("android_observe", {"include_image": False}),
    ("android_act", {"action": "press_key", "key": "home"}),
    ("android_act", {"action": "tap", "x": 540, "y": 1300}),
    ("android_locate", {"instruction": "Play 스토어 앱"}),
]


async def main() -> None:
    params = StdioServerParameters(command=sys.argv[1], args=["--allow-control"], env={**os.environ})
    async with stdio_client(params) as (r, w):
        async with ClientSession(r, w) as s:
            await s.initialize()
            for name, args in CALLS:
                ts = []
                for _ in range(4):
                    t = time.perf_counter()
                    res = await s.call_tool(name, args)
                    ts.append(time.perf_counter() - t)
                print(f"{name:<16} {str(args)[:30]:<30} first {ts[0]:.2f}s  warm median {statistics.median(ts[1:]):.2f}s  err={res.isError}", flush=True)


asyncio.run(main())
