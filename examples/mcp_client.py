#!/usr/bin/env python3
"""
Bary Zero-Dependency Python MCP Client
Supports both:
  1. BaryStdioClient: headless GPU MCP over stdin/stdout (`bary mcp --stdio`)
  2. BaryLiveClient:  drives a running headless Bary HTTP MCP server (`http://127.0.0.1:3721/mcp`)
"""

import base64
import json
import os
import subprocess
import urllib.request
from pathlib import Path
from typing import Any, Dict, List, Optional, Tuple


class BaryMcpError(RuntimeError):
    pass


class BaryStdioClient:
    """Connect to a headless Bary GPU MCP server over JSON-RPC 2.0 stdio."""

    def __init__(self, binary_path: Optional[str] = None, project: Optional[str] = None):
        if binary_path is None:
            root = Path(__file__).resolve().parent.parent
            for candidate in (
                root / "target" / "release" / "bary",
                root / "target" / "release-lite" / "bary",
                root / "target" / "debug" / "bary",
            ):
                if candidate.exists():
                    binary_path = str(candidate)
                    break
            else:
                binary_path = str(root / "target" / "release" / "bary")

        cmd = [binary_path, "mcp", "--stdio"]
        if project:
            cmd.extend(["--project", project])

        self._proc = subprocess.Popen(
            cmd,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            bufsize=1,
        )
        self._id = 0
        self.server_info = self._rpc("initialize", {})["serverInfo"]

    def _rpc(self, method: str, params: Optional[Dict[str, Any]] = None) -> Dict[str, Any]:
        self._id += 1
        req: Dict[str, Any] = {"jsonrpc": "2.0", "id": self._id, "method": method}
        if params is not None:
            req["params"] = params
        assert self._proc.stdin and self._proc.stdout
        self._proc.stdin.write(json.dumps(req) + "\n")
        self._proc.stdin.flush()
        line = self._proc.stdout.readline()
        if not line:
            err = self._proc.stderr.read() if self._proc.stderr else ""
            raise BaryMcpError(f"Bary Studio MCP server closed unexpectedly: {err}")
        resp = json.loads(line)
        if "error" in resp and resp["error"] is not None:
            raise BaryMcpError(f"JSON-RPC error: {resp['error']}")
        return resp["result"]

    def list_tools(self) -> List[Dict[str, Any]]:
        return self._rpc("tools/list")["tools"]

    def call(self, tool_name: str, **arguments: Any) -> Tuple[Dict[str, Any], Optional[bytes]]:
        res = self._rpc("tools/call", {"name": tool_name, "arguments": arguments})
        if res.get("isError"):
            raise BaryMcpError(f"Tool '{tool_name}' failed: {res['content'][0]['text']}")
        payload = json.loads(res["content"][0]["text"])
        image_bytes = None
        if len(res["content"]) > 1 and res["content"][1].get("type") == "image":
            image_bytes = base64.b64decode(res["content"][1]["data"])
        return payload, image_bytes

    def close(self) -> None:
        if self._proc.stdin:
            self._proc.stdin.close()
        self._proc.wait(timeout=10)

    def __enter__(self) -> "BaryStdioClient":
        return self

    def __exit__(self, *_: Any) -> None:
        self.close()


class BaryLiveClient:
    """Drive a live running Bary Studio Desktop Workbench over Streamable HTTP JSON-RPC."""

    def __init__(self, endpoint: str = "http://127.0.0.1:3721/mcp"):
        self.endpoint = endpoint
        self._id = 0
        self.server_info = self._rpc("initialize", {})["serverInfo"]

    def _rpc(self, method: str, params: Optional[Dict[str, Any]] = None) -> Dict[str, Any]:
        self._id += 1
        req: Dict[str, Any] = {"jsonrpc": "2.0", "id": self._id, "method": method}
        if params is not None:
            req["params"] = params
        body = json.dumps(req).encode("utf-8")
        http_req = urllib.request.Request(
            self.endpoint,
            data=body,
            headers={"Content-Type": "application/json"},
            method="POST",
        )
        with urllib.request.urlopen(http_req, timeout=60) as resp:
            data = json.loads(resp.read().decode("utf-8"))
        if "error" in data and data["error"] is not None:
            raise BaryMcpError(f"JSON-RPC error: {data['error']}")
        return data["result"]

    def list_tools(self) -> List[Dict[str, Any]]:
        return self._rpc("tools/list")["tools"]

    def call(self, tool_name: str, **arguments: Any) -> Tuple[Dict[str, Any], Optional[bytes]]:
        res = self._rpc("tools/call", {"name": tool_name, "arguments": arguments})
        if res.get("isError"):
            raise BaryMcpError(f"Tool '{tool_name}' failed: {res['content'][0]['text']}")
        payload = json.loads(res["content"][0]["text"])
        image_bytes = None
        if len(res["content"]) > 1 and res["content"][1].get("type") == "image":
            image_bytes = base64.b64decode(res["content"][1]["data"])
        return payload, image_bytes
